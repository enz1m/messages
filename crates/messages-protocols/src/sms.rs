//! SMS: texts from the phone's own number, through enzim phone services (`dev.enzim.Phone1`,
//! enzimos-phoned on the session bus, which asks the user once before an app may read texts).
//!
//! One conversation per number; contact names come from the phone's contacts. Sending uses the
//! phone's default SIM for texts. SMS has no edits, reactions, typing or read receipts to send: a
//! conversation being read marks its texts read on the phone.

use crate::adapter::{
    Adapter, AdapterError, ConnectionConfig, HistoryPage, MessageAction, SyncBatch,
};
use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use enzimos_phone::{ContactsProxy, DEFAULT_SIM, MessagesProxy, TextMessage};
use messages_core::{
    Capabilities, Capability, ChatMessage, Conversation, Delivery, Encryption, RoomKey, RoomKind,
    SendRequest,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// Texts kept per conversation on each sync (older ones load as history)
const RECENT: usize = 60;

pub struct Sms {
    config: ConnectionConfig,
    conn: tokio::sync::OnceCell<zbus::Connection>,
    /// number → contact name ("" when unknown)
    names: Mutex<HashMap<String, String>>,
    /// The user said no (or "not now") to reading texts: don't ask again on every sync
    refused_until: Mutex<Option<std::time::Instant>>,
    /// Set by the `Changed` signal: texts arrived or were sent since the last read
    dirty: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// When the texts were last read, and the listener for `Changed` is running
    last_read: Mutex<Option<std::time::Instant>>,
    listening: std::sync::atomic::AtomicBool,
}

/// How long a refusal holds before Messages may ask again
const ASK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(600);

/// Messages syncs every account every 2 s; texts are only re-read when the phone says something
/// changed (`Changed` signal), or this long after the last read as a fallback
const REFRESH_FALLBACK: std::time::Duration = std::time::Duration::from_secs(60);

impl Sms {
    pub fn new(config: ConnectionConfig, _token: Option<String>) -> Result<Self, AdapterError> {
        Ok(Self {
            config,
            conn: tokio::sync::OnceCell::new(),
            names: Mutex::new(HashMap::new()),
            refused_until: Mutex::new(None),
            dirty: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            last_read: Mutex::new(None),
            listening: std::sync::atomic::AtomicBool::new(false),
        })
    }

    async fn conn(&self) -> Result<zbus::Connection, AdapterError> {
        self.conn
            .get_or_try_init(|| async { zbus::Connection::session().await })
            .await
            .cloned()
            .map_err(|e| AdapterError::Configuration(format!("Phone services are not available: {e}")))
    }

    fn refused_error() -> AdapterError {
        AdapterError::Configuration(
            "Messages may not read texts yet: allow it in Settings → Security & Lockscreen.".into(),
        )
    }

    fn phone_error(&self, e: zbus::Error) -> AdapterError {
        let text = e.to_string();
        if text.contains("AccessDenied") || text.contains("denied") || text.contains("not allowed") {
            if let Ok(mut r) = self.refused_until.lock() {
                *r = Some(std::time::Instant::now() + ASK_AGAIN_AFTER);
            }
            Self::refused_error()
        } else {
            AdapterError::Configuration(format!("Phone services: {text}"))
        }
    }

    fn refused(&self) -> bool {
        self.refused_until
            .lock()
            .ok()
            .and_then(|r| *r)
            .is_some_and(|t| std::time::Instant::now() < t)
    }

    /// Every text on the phone, oldest first
    async fn all(&self) -> Result<Vec<TextMessage>, AdapterError> {
        if self.refused() {
            return Err(Self::refused_error());
        }
        let c = self.conn().await?;
        let p = MessagesProxy::new(&c).await.map_err(|e| self.phone_error(e))?;
        let mut list = p.list().await.map_err(|e| self.phone_error(e))?;
        list.sort_by_key(|m| m.timestamp_ms);
        Ok(list)
    }

    async fn name_of(&self, number: &str) -> String {
        if let Some(n) = self.names.lock().ok().and_then(|m| m.get(number).cloned()) {
            return n;
        }
        let mut name = String::new();
        if let Ok(c) = self.conn().await
            && let Ok(p) = ContactsProxy::new(&c).await
            && let Ok(n) = p.lookup(number).await
        {
            name = n;
        }
        if let Ok(mut m) = self.names.lock() {
            m.insert(number.to_owned(), name.clone());
        }
        name
    }

    /// One conversation per person: the same number written nationally ("089…") and
    /// internationally ("+35389…") compares equal on its last 9 digits, as phones do
    fn number_key(address: &str) -> String {
        number_key(address)
    }

    fn timestamp(ms: i64) -> DateTime<Utc> {
        Utc.timestamp_millis_opt(ms).single().unwrap_or_else(Utc::now)
    }

    /// A stable id for a text (the phone's list has none): time, direction and content
    fn message_id(m: &TextMessage) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        m.body.hash(&mut h);
        format!("sms-{}-{}-{:x}", m.timestamp_ms, if m.incoming { "in" } else { "out" }, h.finish())
    }

    fn to_chat(&self, m: &TextMessage, name: &str) -> ChatMessage {
        ChatMessage {
            id: Self::message_id(m),
            transaction: None,
            sender: if m.incoming { m.address.clone() } else { self.config.user_id.clone() },
            sender_name: if m.incoming {
                if name.is_empty() { m.address.clone() } else { name.to_owned() }
            } else {
                "You".into()
            },
            own: !m.incoming,
            body: m.body.clone(),
            content_state: None,
            timestamp: Self::timestamp(m.timestamp_ms),
            delivery: if m.incoming { Delivery::Received } else { Delivery::Sent },
            edited: false,
            deleted: false,
            reply_to: None,
            reactions: Vec::new(),
            attachments: Vec::new(),
        }
    }

    fn conversation(&self, number: &str, name: &str, messages: Vec<ChatMessage>, has_older: bool) -> Conversation {
        Conversation {
            key: RoomKey::new(self.config.account, number),
            title: if name.is_empty() { number.to_owned() } else { name.to_owned() },
            subtitle: if name.is_empty() { "Text message".into() } else { number.to_owned() },
            avatar_revision: 0,
            group_name: None,
            parent_room: None,
            kind: RoomKind::Direct,
            members: vec![number.to_owned()],
            unread: 0,
            pinned: false,
            muted: false,
            muted_until: None,
            archived: false,
            encryption: Encryption::Unavailable,
            capabilities: self.capabilities(),
            messages,
            draft: String::new(),
            draft_attachments: Vec::new(),
            reply_to: None,
            has_older,
            pagination: None,
            invited: false,
            invited_by: None,
        }
    }
}

#[async_trait]
impl Adapter for Sms {
    fn config(&self) -> &ConnectionConfig {
        &self.config
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::new([Capability::StartConversation, Capability::SendText, Capability::ReadReceipts])
    }

    async fn sync(&self, cursor: Option<&str>) -> Result<SyncBatch, AdapterError> {
        use std::sync::atomic::Ordering;
        // listen for the phone's `Changed` once (a background task sets `dirty`)
        // (only once connected: a session bus that wasn't up yet is tried again next sync)
        if !self.listening.load(Ordering::Relaxed)
            && let Ok(c) = self.conn().await
            && !self.listening.swap(true, Ordering::Relaxed)
        {
            let dirty = self.dirty.clone();
            tokio::spawn(async move {
                use futures_util::StreamExt;
                let Ok(p) = MessagesProxy::new(&c).await else { return };
                let Ok(mut changes) = p.receive_changed().await else { return };
                while changes.next().await.is_some() {
                    dirty.store(true, Ordering::Relaxed);
                }
            });
        }
        let stale = self.last_read.lock().ok().and_then(|t| *t).is_none_or(|t| t.elapsed() > REFRESH_FALLBACK);
        if cursor.is_some() && !self.dirty.load(Ordering::Relaxed) && !stale {
            // nothing new: the same cursor, no reads (Messages ticks every 2 s)
            return Ok(SyncBatch { cursor: cursor.map(str::to_owned), user_id: Some(self.config.user_id.clone()), ..Default::default() });
        }
        self.dirty.store(false, Ordering::Relaxed);
        let all = self.all().await?;
        if let Ok(mut t) = self.last_read.lock() {
            *t = Some(std::time::Instant::now());
        }
        let newest = all.last().map(|m| m.timestamp_ms).unwrap_or(0);
        let since: i64 = cursor.and_then(|c| c.parse().ok()).unwrap_or(-1);
        let mut batch = SyncBatch { cursor: Some(newest.to_string()), user_id: Some(self.config.user_id.clone()), ..Default::default() };
        if newest <= since {
            return Ok(batch);
        }
        let mut by_key: BTreeMap<String, Vec<&TextMessage>> = BTreeMap::new();
        for m in &all {
            by_key.entry(Self::number_key(&m.address)).or_default().push(m);
        }
        for (_, texts) in by_key {
            // the conversation's number: its international form when the phone has one
            let number = texts
                .iter()
                .rev()
                .map(|m| m.address.clone())
                .find(|a| a.starts_with('+'))
                .or_else(|| texts.last().map(|m| m.address.clone()))
                .unwrap_or_default();
            // after the first sync: only conversations with something new
            if since >= 0 && texts.last().map(|m| m.timestamp_ms).unwrap_or(0) <= since {
                continue;
            }
            let name = self.name_of(&number).await;
            let start = texts.len().saturating_sub(RECENT);
            let recent: Vec<ChatMessage> = texts[start..].iter().map(|m| self.to_chat(m, &name)).collect();
            let key = RoomKey::new(self.config.account, number.clone());
            batch.conversations.push(self.conversation(&number, &name, Vec::new(), start > 0));
            batch.messages.push((key, recent));
        }
        Ok(batch)
    }

    async fn history(&self, room: &RoomKey, before: Option<&str>) -> Result<Vec<ChatMessage>, AdapterError> {
        self.validate_room(room)?;
        let all = self.all().await?;
        let name = self.name_of(&room.room).await;
        let key = Self::number_key(&room.room);
        let mut texts: Vec<&TextMessage> = all.iter().filter(|m| Self::number_key(&m.address) == key).collect();
        if let Some(b) = before
            && let Some(pos) = texts.iter().position(|m| Self::message_id(m) == b)
        {
            texts.truncate(pos);
        }
        let start = texts.len().saturating_sub(50);
        Ok(texts[start..].iter().map(|m| self.to_chat(m, &name)).collect())
    }

    async fn history_page(&self, room: &RoomKey, before: Option<&str>) -> Result<HistoryPage, AdapterError> {
        let messages = self.history(room, before).await?;
        let next = (messages.len() >= 50).then(|| messages.first().map(|m| m.id.clone())).flatten();
        Ok(HistoryPage { messages, next })
    }

    async fn send(&self, request: &SendRequest) -> Result<String, AdapterError> {
        self.validate_send(request)?;
        let c = self.conn().await?;
        let p = MessagesProxy::new(&c).await.map_err(|e| self.phone_error(e))?;
        p.send(&request.room.room, &request.body, sim_for(&request.room.room)).await.map_err(|e| self.phone_error(e))?;
        Ok(format!("sms-sent-{}", request.transaction))
    }

    async fn action(&self, room: &RoomKey, action: MessageAction) -> Result<(), AdapterError> {
        match action {
            MessageAction::Read { .. } => {
                // every form the number was written in (one conversation, see `number_key`)
                let key = Self::number_key(&room.room);
                let mut addresses: Vec<String> = self
                    .all()
                    .await?
                    .into_iter()
                    .map(|m| m.address)
                    .filter(|a| Self::number_key(a) == key)
                    .collect();
                addresses.sort();
                addresses.dedup();
                if addresses.is_empty() {
                    addresses.push(room.room.clone());
                }
                let c = self.conn().await?;
                let p = MessagesProxy::new(&c).await.map_err(|e| self.phone_error(e))?;
                for address in addresses {
                    p.mark_read(&address).await.map_err(|e| self.phone_error(e))?;
                }
                Ok(())
            }
            MessageAction::Typing { .. } => Ok(()),
            other => Err(AdapterError::Unsupported(format!("Text messages can't do that ({:?}).", other.capability()))),
        }
    }

    async fn start_conversation(&self, recipient: &str) -> Result<Conversation, AdapterError> {
        let number: String = recipient.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
        if number.len() < 3 {
            return Err(AdapterError::Configuration("Enter a phone number.".into()));
        }
        let name = self.name_of(&number).await;
        Ok(self.conversation(&number, &name, Vec::new(), false))
    }
}

// ── The phone's texts beyond the adapter: the SIM a conversation sends from, texts sent later,
// blocking, scam warnings (enzim phone services; the app calls these for SMS conversations) ──

/// One conversation per person: the same number written nationally ("089…") and
/// internationally ("+35389…") compares equal on its last 9 digits, as phones do
pub fn number_key(address: &str) -> String {
    let digits: String = address.chars().filter(char::is_ascii_digit).collect();
    if digits.len() >= 9 { digits[digits.len() - 9..].to_owned() } else { address.trim().to_owned() }
}

/// The same number in different spellings
pub fn same_number(a: &str, b: &str) -> bool {
    number_key(a) == number_key(b)
}

/// The protocol id of the phone's own texts
pub const PROTOCOL: &str = "sms";

/// The SIM each conversation (by number) sends from, while the app runs; the phone's default for
/// texts otherwise
static SIM_CHOICE: std::sync::LazyLock<Mutex<HashMap<String, i32>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn set_sim(room: &str, sim: i32) {
    if let Ok(mut m) = SIM_CHOICE.lock() {
        m.insert(number_key(room), sim);
    }
}

pub fn sim_for(room: &str) -> i32 {
    SIM_CHOICE.lock().ok().and_then(|m| m.get(&number_key(room)).copied()).unwrap_or(DEFAULT_SIM)
}

/// A SIM that can send texts: (id to send with, name, the default for texts)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimCard {
    pub id: i32,
    /// Its slot, 0-based
    pub slot: i32,
    pub name: String,
    pub default_for_messages: bool,
}

/// A text waiting to be sent (phone services 1.9)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaterText {
    pub id: i64,
    pub address: String,
    pub body: String,
    pub at_ms: i64,
}

const DEST: &str = "dev.enzim.Phone1";
const PATH: &str = "/dev/enzim/Phone1";

async fn bus() -> Result<zbus::Connection, String> {
    zbus::Connection::session().await.map_err(|e| format!("Phone services are not available: {e}"))
}

/// The SIMs in the phone
pub async fn sims() -> Result<Vec<SimCard>, String> {
    let c = bus().await?;
    let p = enzimos_phone::SimsProxy::new(&c).await.map_err(|e| e.to_string())?;
    Ok(p.list()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|s| SimCard { id: s.id, slot: s.slot, name: s.name, default_for_messages: s.default_for_messages })
        .collect())
}

/// Send `body` to `address` at `at_ms` (ms since 1970) from the conversation's SIM: the phone
/// sends it then, whether or not this app runs
pub async fn schedule(address: String, body: String, at_ms: i64) -> Result<i64, String> {
    let c = bus().await?;
    let sim = sim_for(&address);
    let r = c
        .call_method(Some(DEST), PATH, Some("dev.enzim.Phone1.TextsLater"), "Schedule", &(address.as_str(), body.as_str(), sim, at_ms))
        .await
        .map_err(later_error)?;
    r.body().deserialize::<i64>().map_err(|e| e.to_string())
}

/// The texts still waiting, soonest first
pub async fn scheduled() -> Result<Vec<LaterText>, String> {
    let c = bus().await?;
    let r = c.call_method(Some(DEST), PATH, Some("dev.enzim.Phone1.TextsLater"), "List", &()).await.map_err(later_error)?;
    let list: Vec<(i64, String, String, i64)> = r.body().deserialize().map_err(|e| e.to_string())?;
    Ok(list.into_iter().map(|(id, address, body, at_ms)| LaterText { id, address, body, at_ms }).collect())
}

pub async fn cancel_scheduled(id: i64) -> Result<(), String> {
    let c = bus().await?;
    c.call_method(Some(DEST), PATH, Some("dev.enzim.Phone1.TextsLater"), "Cancel", &(id,)).await.map_err(later_error)?;
    Ok(())
}

/// No more calls or texts from `number` (Android's blocked numbers)
pub async fn block(number: String) -> Result<(), String> {
    let c = bus().await?;
    c.call_method(Some(DEST), PATH, Some("dev.enzim.Phone1.Blocking"), "Block", &(number.as_str(),))
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn later_error(e: zbus::Error) -> String {
    let t = e.to_string();
    if t.contains("UnknownInterface") || t.contains("UnknownMethod") {
        "This phone can't send texts later yet (update enzimOS).".into()
    } else if t.contains("InvalidArgs") && t.contains("passed") {
        "That time has passed.".into()
    } else {
        t
    }
}

/// A text that looks like a scam: a link (or a number to call back) and the wording scams use (a
/// parcel fee, a locked account, a prize, "verify"). One-time codes from a bank or a service aren't
/// flagged: they carry no link. Only worth a warning from someone who isn't a contact and whom
/// you haven't written to.
pub fn likely_scam(body: &str) -> bool {
    let b = body.to_lowercase();
    let link = b.contains("http")
        || b.contains("www.")
        || [".ly/", ".co/", ".info", ".top/", ".xyz", ".click", ".link/", "bit.ly", "tinyurl"].iter().any(|t| b.contains(t));
    const WORDS: [&str; 26] = [
        "parcel", "package", "delivery", "redeliver", "customs fee", "shipping fee", "suspended", "locked", "unusual activity",
        "verify your", "confirm your", "update your", "account has been", "won", "winner", "prize", "claim", "gift card",
        "refund", "tax", "crypto", "bitcoin", "urgent", "final notice", "pay now", "click",
    ];
    let words = WORDS.iter().filter(|w| b.contains(*w)).count();
    (link && words >= 1) || words >= 3
}

#[cfg(test)]
mod phone_text_tests {
    use super::*;

    #[test]
    fn scams_not_codes() {
        assert!(likely_scam("Your parcel is held: pay the customs fee at https://dhl-fee.top/x"));
        assert!(!likely_scam("Your verification code is 123456"));
        assert!(!likely_scam("See you at 8?"));
    }

    #[test]
    fn spellings() {
        assert!(same_number("0899529202", "+353899529202"));
        assert!(same_number("089 952 9202", "+353 89 952 9202"));
        assert!(!same_number("0899529202", "0899529203"));
    }

    #[test]
    fn sim_choice_by_number() {
        set_sim("+353861234567", 3);
        assert_eq!(sim_for("0861234567"), 3);
        assert_eq!(sim_for("0870000000"), DEFAULT_SIM);
    }
}

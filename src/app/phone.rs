// Phone-only reducer code: the system Back and the SMS account.

use iced::Task;

use super::{App, Dialog, Message};

impl App {
    /// Phone: the system Back key
    pub(super) fn phone_back(&mut self) -> Task<Message> {
        // phone Back: the in-app file chooser, a dialog / menu closes, then the open
        // conversation goes back to the list; at the list nothing happens and the system
        // leaves the app
        if self.chooser.is_fallback_open() {
            return self.update(Message::ChooserEvent(
                enzui_iced_widgets::file_chooser::FallbackEvent::Cancel,
            ));
        }
        // menus first (a context menu, a popup, the overflow menus)
        if self.context_menu.is_open() {
            self.context_menu.close();
            return Task::none();
        }
        if self.popup.is_some() || self.overflow_open || self.sidebar_overflow_open {
            self.popup = None;
            self.overflow_open = false;
            self.sidebar_overflow_open = false;
            return Task::none();
        }
        if self.dialog.is_some() {
            // a Settings page goes back to the page list first
            if self.dialog == Some(Dialog::Settings) && self.settings_drilled_in {
                return self.reduce(Message::SettingsOverview);
            }
            return self.close_dialog();
        }
        // editing a message is cancelled, then a message selection cleared
        if self.editing.is_some() {
            return self.reduce(Message::CancelReply);
        }
        if !self.selected_messages.is_empty() {
            return self.reduce(Message::ClearMessageSelection);
        }
        if self.nav.overlay_open {
            self.nav.overlay_open = false;
            return Task::none();
        }
        if self.show_detail {
            return self.reduce(Message::Back);
        }
        // at the list, a search is cleared before the system leaves the app
        if !self.search.is_empty() {
            return self.reduce(Message::Search(String::new()));
        }
        Task::none()
    }

    /// On the phone, the phone's own texts are an account from the start (SMS)
    pub(super) fn phone_sms_account(&mut self) -> Task<Message> {
        if enzui_iced_widgets::phone::is_phone()
            && !self.persistence_blocked
            && !self
                .connections
                .iter()
                .any(|c| c.protocol.as_str() == "sms")
        {
            self.install_connection(
                messages_protocols::adapter::ConnectionConfig {
                    account: uuid::Uuid::new_v4(),
                    protocol: messages_core::ProtocolId::new("sms"),
                    label: "SMS".into(),
                    endpoint: String::new(),
                    user_id: "me".into(),
                    rooms: Vec::new(),
                    bot: false,
                    native_bridge: false,
                    managed: None,
                },
                None,
                false,
            )
        } else {
            Task::none()
        }
    }
}

// ── The phone's texts (SMS) beyond the adapter: the SIM a conversation sends from, texts sent
// later, blocking a scam's sender, the Unknown filter, and opening a number from elsewhere
// (`sms:` links: the shell's Phone and notifications) ──

use messages_core::{Conversation, RoomKey};
use messages_protocols::sms::{self, LaterText, SimCard};

#[derive(Default)]
pub struct PhoneTexts {
    pub sims: Vec<SimCard>,
    /// The texts waiting to be sent (all numbers; each conversation shows its own)
    pub later: Vec<LaterText>,
    /// The times to send later, open over the composer
    pub picker: bool,
    /// `sms:` links not opened yet (the SMS account wasn't ready)
    pending: Vec<String>,
    /// numbers blocked this session (their warning goes)
    pub blocked: Vec<String>,
    /// SIMs and waiting texts were asked for (once the phone's texts are in)
    pub asked: bool,
}

#[derive(Debug, Clone)]
pub enum TextsEvent {
    Sims(Result<Vec<SimCard>, String>),
    /// The next SIM for this conversation
    CycleSim(RoomKey),
    Picker(bool),
    /// Send the composer's text at this time (ms since 1970)
    Schedule(i64),
    Later(Result<Vec<LaterText>, String>),
    Cancel(i64),
    Done(Result<(), String>),
    Block(String),
    Blocked(String, Result<(), String>),
    Started(Result<Conversation, String>),
    /// Read the waiting texts again (one may have gone)
    RefreshLater,
}

impl App {
    /// The phone's SMS account, connected
    fn sms_account(&self) -> Option<messages_core::AccountId> {
        self.connections
            .iter()
            .find(|c| c.protocol.as_str() == sms::PROTOCOL)
            .map(|c| c.account)
            .filter(|id| self.adapters.contains_key(id))
    }

    pub fn is_sms_room(&self, key: &RoomKey) -> bool {
        self.connections.iter().any(|c| c.account == key.account && c.protocol.as_str() == sms::PROTOCOL)
    }

    /// Texts from a number that isn't a contact (its title is the number) and that you haven't
    /// written to
    pub fn unknown_texter(&self, room: &Conversation) -> bool {
        self.is_sms_room(&room.key) && room.title == room.key.room && !room.messages.iter().any(|m| m.own)
    }

    /// An unknown number's texts that look like a scam (and it isn't blocked yet)
    pub fn scam_warning(&self, room: &Conversation) -> bool {
        self.unknown_texter(room)
            && !self.phone_texts.blocked.iter().any(|b| sms::same_number(b, &room.key.room))
            && room.messages.iter().any(|m| !m.own && sms::likely_scam(&m.body))
    }

    /// The texts this conversation has waiting
    pub fn later_for<'a>(&'a self, key: &RoomKey) -> Vec<&'a LaterText> {
        self.phone_texts.later.iter().filter(|t| sms::same_number(&t.address, &key.room)).collect()
    }

    /// The SIM this conversation sends from (with two or more)
    pub fn sim_label(&self, key: &RoomKey) -> Option<String> {
        let sim = self.chosen_sim(key)?;
        // two SIMs of one carrier: which slot
        if self.phone_texts.sims.iter().filter(|s| s.name == sim.name).count() > 1 || sim.name.trim().is_empty() {
            return Some(format!("SIM {}", sim.slot + 1));
        }
        Some(sim.name.chars().take(10).collect())
    }

    /// The slot (0, 1) of the SIM this conversation sends from, with two SIMs
    pub fn sim_slot(&self, key: &RoomKey) -> Option<u32> {
        self.chosen_sim(key).map(|s| s.slot.max(0) as u32)
    }

    fn chosen_sim(&self, key: &RoomKey) -> Option<&SimCard> {
        if self.phone_texts.sims.len() < 2 {
            return None;
        }
        let chosen = sms::sim_for(&key.room);
        self.phone_texts
            .sims
            .iter()
            .find(|s| s.id == chosen)
            .or_else(|| self.phone_texts.sims.iter().find(|s| s.default_for_messages))
            .or_else(|| self.phone_texts.sims.first())
    }

    /// While texts wait, the list is read again now and then (sent ones leave it)
    pub(super) fn phone_texts_subscription(&self) -> iced::Subscription<Message> {
        if self.phone_texts.later.is_empty() {
            return iced::Subscription::none();
        }
        iced::time::every(std::time::Duration::from_secs(30)).map(|_| Message::PhoneTexts(TextsEvent::RefreshLater))
    }

    /// SIMs and waiting texts, read when the SMS account connects and a conversation opens
    pub(super) fn refresh_phone_texts(&mut self) -> Task<Message> {
        if !enzui_iced_widgets::phone::is_phone() {
            return Task::none();
        }
        self.phone_texts.asked = true;
        Task::batch([
            Task::perform(sms::sims(), |r| Message::PhoneTexts(TextsEvent::Sims(r))),
            Task::perform(sms::scheduled(), |r| Message::PhoneTexts(TextsEvent::Later(r))),
        ])
    }

    /// What a launch asked to open: `sms:` links (others are ignored)
    pub(super) fn open_links(&mut self, links: Vec<String>) -> Task<Message> {
        self.phone_texts.pending.extend(links.into_iter().filter(|l| l.to_ascii_lowercase().starts_with("sms")));
        self.open_pending_texts()
    }

    /// The `sms:` links waiting for the SMS account
    pub(super) fn open_pending_texts(&mut self) -> Task<Message> {
        if self.phone_texts.pending.is_empty() || self.loading {
            return Task::none();
        }
        let Some(account) = self.sms_account() else { return Task::none() };
        let links = std::mem::take(&mut self.phone_texts.pending);
        let mut tasks = vec![self.refresh_phone_texts()];
        for link in links {
            // sms:+353…, smsto:…, sms://…?body=… (the number only)
            let rest = link.split_once(':').map(|(_, r)| r).unwrap_or("");
            let number: String = rest.trim_start_matches('/').split(['?', ';', ',']).next().unwrap_or("").chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
            if number.len() < 3 {
                // no number: the new-conversation sheet, on the phone's texts
                self.new_account = Some(account);
                tasks.push(self.update(Message::Open(Dialog::NewConversation)));
                continue;
            }
            // an existing conversation with that number (in any spelling)
            if let Some(key) = self
                .store
                .conversations
                .iter()
                .find(|c| c.key.account == account && sms::same_number(&c.key.room, &number))
                .map(|c| c.key.clone())
            {
                if self.dialog.is_some() {
                    tasks.push(self.close_dialog());
                }
                tasks.push(self.update(Message::Select(key)));
                continue;
            }
            let Some(adapter) = self.adapters.get(&account).cloned() else { continue };
            tasks.push(Task::perform(
                async move { adapter.start_conversation(&number).await.map_err(|e| e.to_string()) },
                |r| Message::PhoneTexts(TextsEvent::Started(r)),
            ));
        }
        Task::batch(tasks)
    }

    pub(super) fn phone_texts(&mut self, event: TextsEvent) -> Task<Message> {
        match event {
            TextsEvent::Sims(r) => {
                if let Ok(sims) = r {
                    self.phone_texts.sims = sims;
                }
            }
            TextsEvent::CycleSim(key) => {
                let sims = &self.phone_texts.sims;
                if sims.len() < 2 {
                    return Task::none();
                }
                let now = sms::sim_for(&key.room);
                let at = sims
                    .iter()
                    .position(|s| s.id == now)
                    .or_else(|| sims.iter().position(|s| s.default_for_messages))
                    .unwrap_or(0);
                sms::set_sim(&key.room, sims[(at + 1) % sims.len()].id);
            }
            TextsEvent::Picker(open) => self.phone_texts.picker = open,
            TextsEvent::Schedule(at_ms) => {
                self.phone_texts.picker = false;
                let Some(room) = self.selected.clone() else { return Task::none() };
                let body = self.editor.text().trim().to_owned();
                if body.is_empty() || !self.is_sms_room(&room) {
                    return Task::none();
                }
                self.editor = iced::widget::text_editor::Content::new();
                if let Some(r) = self.store.room_mut(&room) {
                    r.draft.clear();
                }
                self.changed();
                return Task::perform(sms::schedule(room.room.clone(), body, at_ms), |r| {
                    Message::PhoneTexts(TextsEvent::Done(r.map(|_| ())))
                });
            }
            TextsEvent::Later(r) => match r {
                Ok(list) => self.phone_texts.later = list,
                Err(e) => eprintln!("messages: texts sent later: {e}"),
            },
            TextsEvent::Cancel(id) => {
                self.phone_texts.later.retain(|t| t.id != id);
                return Task::perform(sms::cancel_scheduled(id), |r| Message::PhoneTexts(TextsEvent::Done(r)));
            }
            TextsEvent::Done(r) => {
                if let Err(e) = r {
                    self.notice = Some(e.into());
                }
                return Task::perform(sms::scheduled(), |r| Message::PhoneTexts(TextsEvent::Later(r)));
            }
            TextsEvent::RefreshLater => {
                return Task::perform(sms::scheduled(), |r| Message::PhoneTexts(TextsEvent::Later(r)));
            }
            TextsEvent::Block(number) => {
                return Task::perform(sms::block(number.clone()), move |r| Message::PhoneTexts(TextsEvent::Blocked(number.clone(), r)));
            }
            TextsEvent::Blocked(number, r) => match r {
                Ok(()) => {
                    self.phone_texts.blocked.push(number);
                    self.notice = Some("Blocked: no more calls or texts from them".to_owned().into());
                }
                Err(e) => self.notice = Some(format!("Couldn't block them: {e}").into()),
            },
            TextsEvent::Started(r) => match r {
                Ok(conversation) => {
                    let key = conversation.key.clone();
                    if self.store.room(&key).is_none() {
                        self.store.conversations.push(conversation);
                        self.changed();
                    }
                    let close = if self.dialog.is_some() { self.close_dialog() } else { Task::none() };
                    return Task::batch([close, self.update(Message::Select(key))]);
                }
                Err(e) => self.notice = Some(e.into()),
            },
        }
        Task::none()
    }
}

/// The links this process was started with (taken once the saved state is in)
static LAUNCH_LINKS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn launch_links(links: Vec<String>) {
    if let Ok(mut l) = LAUNCH_LINKS.lock() {
        l.extend(links);
    }
}

pub(super) fn take_launch_links() -> Vec<String> {
    LAUNCH_LINKS.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}

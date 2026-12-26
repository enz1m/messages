use std::{io::Write, sync::Arc};

use chrono::{TimeZone, Utc};
use messages_core::RoomKey;
use whatsapp_rust::{
    prelude::*,
    wacore::types::{
        events::{BatchOrigin, InboundMessage, LazyHistorySync, MessageBatch},
        message::{MessageInfo, MessageSource},
    },
};

use super::events;
use crate::cache::{Cache, SharedCache};

const OWN: &str = "15550100001@s.whatsapp.net";
const ALEX: &str = "15550100002@s.whatsapp.net";
const BOB: &str = "15550100003@s.whatsapp.net";
const GROUP: &str = "120363000000001@g.us";

fn own() -> Vec<String> {
    vec![OWN.into()]
}
fn key(chat: &str) -> RoomKey {
    RoomKey::new(uuid::Uuid::nil(), chat)
}

fn info(chat: &str, sender: &str, id: &str) -> MessageInfo {
    MessageInfo {
        source: MessageSource {
            chat: chat.parse().unwrap(),
            sender: sender.parse().unwrap(),
            is_from_me: sender == OWN,
            is_group: chat.ends_with("@g.us"),
            ..Default::default()
        },
        id: id.parse().unwrap(),
        push_name: if sender == OWN {
            "You"
        } else if sender == ALEX {
            "Alex"
        } else {
            "Bob"
        }
        .into(),
        timestamp: Utc.timestamp_opt(1000, 0).unwrap(),
        ..Default::default()
    }
}

async fn incoming(
    cache: &SharedCache,
    info: MessageInfo,
    message: wa::Message,
    expiry: Option<u32>,
) {
    let inbound = InboundMessage::builder()
        .message(Arc::new(message))
        .info(Arc::new(info))
        .maybe_ephemeral_expiration(expiry)
        .build();
    let event = Event::Messages(
        MessageBatch::builder()
            .messages(Arc::from([inbound]))
            .origin(BatchOrigin::Live)
            .build(),
    );
    events::dispatch(cache, Arc::new(event), own())
        .await
        .unwrap();
}

fn reference(chat: &str, id: &str, from_me: bool, participant: Option<&str>) -> wa::MessageKey {
    wa::MessageKey {
        remote_jid: Some(chat.into()),
        id: Some(id.into()),
        from_me: Some(from_me),
        participant: participant.map(str::to_owned),
    }
}

fn reaction(target: wa::MessageKey, text: &str, time: i64) -> wa::Message {
    wa::Message {
        reaction_message: wa::message::ReactionMessage {
            key: target.into(),
            text: Some(text.into()),
            sender_timestamp_ms: Some(time),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn protocol(target: wa::MessageKey, text: Option<&str>, time: i64) -> wa::Message {
    wa::Message {
        protocol_message: wa::message::ProtocolMessage {
            key: target.into(),
            r#type: Some(if text.is_some() {
                wa::message::protocol_message::Type::MESSAGE_EDIT
            } else {
                wa::message::protocol_message::Type::REVOKE
            }),
            edited_message: text
                .map(wa::Message::text)
                .map(Into::into)
                .unwrap_or_default(),
            timestamp_ms: Some(time),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn history_message(chat: &str, sender: &str, id: &str, text: &str) -> wa::HistorySyncMsg {
    wa::HistorySyncMsg {
        message: wa::WebMessageInfo {
            key: reference(chat, id, sender == OWN, Some(sender)).into(),
            message: wa::Message::text(text).into(),
            message_timestamp: Some(1000),
            push_name: Some("Fixture person".into()),
            status: Some(wa::web_message_info::Status::DELIVERY_ACK),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

fn history(conversations: Vec<wa::Conversation>) -> Arc<Event> {
    let bytes = whatsapp_rust::waproto::codec::history_sync_to_vec(&wa::HistorySync {
        conversations,
        ..Default::default()
    });
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&bytes).unwrap();
    Arc::new(Event::HistorySync(Box::new(LazyHistorySync::new(
        encoder.finish().unwrap().into(),
        bytes.len(),
        0,
        None,
        None,
    ))))
}

#[tokio::test]
async fn whatsapp_events_import_compressed_history_and_preserve_sender_scoped_actions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("messages.json");
    let cache = Cache::open(path.clone()).await.unwrap();
    let original = history(vec![wa::Conversation {
        id: GROUP.into(),
        name: Some("Family".into()),
        unread_count: Some(2),
        messages: vec![
            history_message(GROUP, ALEX, "same-id", "Alex original"),
            history_message(GROUP, BOB, "same-id", "Bob original"),
        ],
        ..Default::default()
    }]);
    events::dispatch(&cache, original.clone(), own())
        .await
        .unwrap();
    assert_eq!(
        cache
            .lock()
            .await
            .store
            .room(&key(GROUP))
            .unwrap()
            .messages
            .len(),
        2
    );
    incoming(
        &cache,
        info(GROUP, ALEX, "edit"),
        protocol(
            reference(GROUP, "same-id", true, None),
            Some("Alex corrected"),
            2000,
        ),
        None,
    )
    .await;
    incoming(
        &cache,
        info(GROUP, BOB, "forged"),
        protocol(
            reference(GROUP, "same-id", false, Some(ALEX)),
            Some("Forged body"),
            3000,
        ),
        None,
    )
    .await;
    incoming(
        &cache,
        info(GROUP, BOB, "reaction"),
        reaction(reference(GROUP, "same-id", false, Some(ALEX)), "👍", 2000),
        None,
    )
    .await;
    events::dispatch(&cache, original.clone(), own())
        .await
        .unwrap();
    {
        let cache = cache.lock().await;
        let room = cache.store.room(&key(GROUP)).unwrap();
        assert_eq!(room.title, "Family");
        let alex = room
            .messages
            .iter()
            .find(|message| message.sender == ALEX)
            .unwrap();
        assert_eq!(alex.body, "Alex corrected");
        assert!(alex.edited);
        assert_eq!(alex.reactions[0].count, 1);
        assert_eq!(
            room.messages
                .iter()
                .find(|message| message.sender == BOB)
                .unwrap()
                .body,
            "Bob original"
        );
    }
    incoming(
        &cache,
        info(GROUP, ALEX, "revoke"),
        protocol(reference(GROUP, "same-id", true, None), None, 4000),
        None,
    )
    .await;
    let restored = Cache::open(path.clone()).await.unwrap();
    events::dispatch(&restored, original, own()).await.unwrap();
    let cache = restored.lock().await;
    let room = cache.store.room(&key(GROUP)).unwrap();
    let alex = room
        .messages
        .iter()
        .find(|message| message.sender == ALEX)
        .unwrap();
    assert!(alex.deleted);
    assert!(alex.body.is_empty());
    assert!(alex.reactions.is_empty());
    assert!(
        !room
            .messages
            .iter()
            .find(|message| message.sender == BOB)
            .unwrap()
            .deleted
    );
    let saved = std::fs::read_to_string(path).unwrap();
    assert!(!saved.contains("Alex original") && !saved.contains("Alex corrected"));
}

#[tokio::test]
async fn whatsapp_events_reply_identity_and_disappearing_content_are_not_flattened_to_plaintext() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("messages.json");
    let cache = Cache::open(path.clone()).await.unwrap();
    incoming(
        &cache,
        info(ALEX, ALEX, "reply"),
        wa::Message::text_with_context(
            "A reply",
            wa::ContextInfo {
                stanza_id: Some("base".into()),
                participant: Some(OWN.into()),
                ..Default::default()
            },
        ),
        None,
    )
    .await;
    incoming(
        &cache,
        info(ALEX, ALEX, "ephemeral"),
        wa::Message::text("Do not retain this expiring plaintext"),
        Some(86400),
    )
    .await;
    incoming(
        &cache,
        info(ALEX, ALEX, "ephemeral-edit"),
        protocol(
            reference(OWN, "ephemeral", true, None),
            Some("Do not retain the edit either"),
            4000,
        ),
        None,
    )
    .await;
    incoming(
        &cache,
        info(ALEX, ALEX, "ephemeral"),
        wa::Message::text("Do not retain unflagged stale copies"),
        None,
    )
    .await;
    let cache = cache.lock().await;
    let room = cache.store.room(&key(ALEX)).unwrap();
    assert_eq!(room.messages[0].reply_to.as_deref(), Some("own|base"));
    assert!(room.messages[1].body.contains("Disappearing message"));
    assert!(
        !std::fs::read_to_string(path)
            .unwrap()
            .contains("Do not retain")
    );
}

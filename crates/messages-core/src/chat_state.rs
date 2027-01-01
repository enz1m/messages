use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{AccountId, ChatMessage, MessageStore, RoomKey, StoreError};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatState {
    pub key: RoomKey,
    pub read_through: i64,
    pub deleted_through: i64,
    /// Last event observed in timeline order, never from a send acknowledgement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_head: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gaps: Vec<HistoryGap>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct HistoryGap {
    boundary: String,
    resume: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeviceRead {
    pub account: AccountId,
    pub sender: String,
    pub timestamp: i64,
}

impl MessageStore {
    pub fn message_is_read(&self, key: &RoomKey, message: &ChatMessage) -> bool {
        self.chat_states.iter().any(|state| {
            &state.key == key && message.timestamp.timestamp_millis() <= state.read_through
        }) || self.device_reads.iter().any(|read| {
            read.account == key.account
                && read.sender == message.sender
                && read.timestamp == message.timestamp.timestamp_millis()
        })
    }

    pub fn admits_message(&self, key: &RoomKey, message: &ChatMessage) -> bool {
        self.chat_states.iter().all(|state| {
            &state.key != key || message.timestamp.timestamp_millis() > state.deleted_through
        })
    }

    pub fn chat_was_deleted(&self, key: &RoomKey) -> bool {
        self.chat_states
            .iter()
            .any(|state| &state.key == key && state.deleted_through > 0)
    }

    fn state_mut(&mut self, key: &RoomKey) -> &mut ChatState {
        let index = self
            .chat_states
            .iter()
            .position(|state| &state.key == key)
            .unwrap_or_else(|| {
                self.chat_states.push(ChatState {
                    key: key.clone(),
                    read_through: 0,
                    deleted_through: 0,
                    sync_head: None,
                    gaps: Vec::new(),
                });
                self.chat_states.len() - 1
            });
        &mut self.chat_states[index]
    }

    /// Records a timeline in server order and returns whether a new gap needs its first page.
    pub fn follow_timeline(
        &mut self,
        key: &RoomKey,
        events: &[String],
        limited_before: Option<String>,
    ) -> bool {
        let state = self.state_mut(key);
        let boundary = state.sync_head.clone();
        if let Some(last) = events.last() {
            state.sync_head = Some(last.clone());
        }
        let Some(cursor) = limited_before else {
            return false;
        };
        if boundary.as_ref().is_some_and(|id| events.contains(id)) {
            return false;
        }
        let Some(room) = self.room_mut(key) else {
            return false;
        };
        if room.messages.is_empty() || (room.has_older && room.pagination.as_ref() == Some(&cursor))
        {
            return false;
        }
        let resume = room.pagination.replace(cursor).filter(|_| room.has_older);
        room.has_older = true;
        // Without a saved boundary only the start of history proves coverage.
        if let Some(boundary) = boundary {
            self.state_mut(key)
                .gaps
                .push(HistoryGap { boundary, resume });
        }
        true
    }

    /// Adds a page of older history. `events` names the messages the page itself holds, unlike
    /// older ones it only changes.
    pub fn merge_history(
        &mut self,
        key: &RoomKey,
        messages: Vec<ChatMessage>,
        events: &[String],
        next: Option<String>,
    ) -> Result<(), StoreError> {
        self.merge_messages(key, messages)?;
        let gaps = self
            .chat_states
            .iter_mut()
            .find(|state| &state.key == key)
            .map(|state| &mut state.gaps);
        let next = match gaps {
            Some(gaps) if next.is_none() => {
                gaps.clear();
                None
            }
            Some(gaps)
                if gaps
                    .last()
                    .is_some_and(|gap| events.contains(&gap.boundary)) =>
            {
                gaps.pop().and_then(|gap| gap.resume)
            }
            _ => next,
        };
        let room = self.room_mut(key).ok_or(StoreError::MissingRoom)?;
        room.has_older = next.is_some();
        room.pagination = next;
        Ok(())
    }

    pub fn mark_chat_read(&mut self, key: &RoomKey, through: i64) {
        let Some(room) = self.room(key) else {
            return;
        };
        let cleared = room
            .messages
            .iter()
            .rev()
            .filter(|message| {
                !message.own && !message.deleted && !self.message_is_read(key, message)
            })
            .take(room.unread as usize)
            .filter(|message| message.timestamp.timestamp_millis() <= through)
            .count();
        if let Some(room) = self.room_mut(key) {
            room.unread = room
                .unread
                .saturating_sub(u32::try_from(cleared).unwrap_or(u32::MAX));
            if room
                .messages
                .last()
                .is_none_or(|message| message.timestamp.timestamp_millis() <= through)
            {
                room.unread = 0;
            }
        }
        let state = self.state_mut(key);
        state.read_through = state.read_through.max(through);
    }

    pub fn apply_device_read(&mut self, read: DeviceRead) {
        if read.timestamp <= 0
            || !self
                .accounts
                .iter()
                .any(|account| account.id == read.account)
            || self.device_reads.contains(&read)
        {
            return;
        }
        let keys: Vec<_> = self
            .conversations
            .iter()
            .filter(|room| {
                room.key.account == read.account
                    && room
                        .messages
                        .iter()
                        .rev()
                        .filter(|message| {
                            !message.own
                                && !message.deleted
                                && !self.message_is_read(&room.key, message)
                        })
                        .take(room.unread as usize)
                        .any(|message| {
                            message.sender == read.sender
                                && message.timestamp.timestamp_millis() == read.timestamp
                        })
            })
            .map(|room| room.key.clone())
            .collect();
        for key in keys {
            if let Some(room) = self.room_mut(&key) {
                room.unread = room.unread.saturating_sub(1);
            }
        }
        self.device_reads.push(read);
    }

    pub fn delete_chat(&mut self, key: &RoomKey, now: DateTime<Utc>) -> Result<(), StoreError> {
        let room = self.room(key).ok_or(StoreError::MissingRoom)?;
        if self.outbox.iter().any(|item| &item.request.room == key) {
            return Err(StoreError::AlreadySending);
        }
        let through = room
            .messages
            .last()
            .map(|message| message.timestamp.timestamp_millis())
            .unwrap_or(0)
            .max(now.timestamp_millis());
        self.conversations.retain(|room| &room.key != key);
        self.revisions.retain(|revision| !revision.belongs_to(key));
        let state = self.state_mut(key);
        state.gaps.clear();
        state.sync_head = None;
        state.deleted_through = state.deleted_through.max(through);
        state.read_through = state.read_through.max(through);
        Ok(())
    }
}

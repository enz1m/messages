//! Chats in the desktop's Search, by name. Message text stays in Messages.

use enzui_iced_core::activation::dbus::search::{
    SearchActivation, SearchProvider, SearchQuery, SearchRequest, SearchResult,
};
use enzui_iced_core::text_fold::fold;
use iced::Task;
use messages_core::{Conversation, MessageStore, RoomKey};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::app::{App, Message};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    id: String,
    title: String,
    folded: String,
    within: String,
}

#[derive(Debug, Default)]
pub(crate) struct DesktopSearch {
    entries: Arc<Mutex<Vec<Entry>>>,
    read_at: Option<(u64, u64, usize)>,
    /// Chosen in Search and not opened yet.
    pub(crate) chosen: Vec<SearchActivation>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn room_id(key: &RoomKey) -> String {
    format!("{}::{}", key.account, key.room)
}

/// Archived chats are out of sight in Messages too, and an invitation cannot
/// be written to.
fn offered(room: &Conversation) -> bool {
    !room.archived && !room.invited
}

/// The offered chats, the most recent first.
fn entries(store: &MessageStore) -> Vec<Entry> {
    let mut rooms: Vec<_> = store
        .conversations
        .iter()
        .filter(|room| offered(room))
        .collect();
    rooms.sort_by_key(|room| std::cmp::Reverse(room.updated_at()));
    rooms
        .into_iter()
        .map(|room| Entry {
            id: room_id(&room.key),
            title: room.title.clone(),
            folded: fold(&room.title),
            within: room.group_name.clone().unwrap_or_else(|| {
                store
                    .accounts
                    .iter()
                    .find(|account| account.id == room.key.account)
                    .map_or_else(String::new, |account| account.label.clone())
            }),
        })
        .collect()
}

/// The chats with every typed word in their name; those whose words start
/// with them come first.
fn search(entries: &[Entry], query: &SearchQuery) -> Vec<SearchResult> {
    let typed = fold(query.text.trim());
    let typed: Vec<_> = typed.split_whitespace().collect();
    let mut found: Vec<_> = entries
        .iter()
        .filter(|entry| typed.iter().all(|word| entry.folded.contains(word)))
        .collect();
    found.sort_by_key(|entry| {
        !typed.iter().all(|word| {
            entry
                .folded
                .split(|c: char| !c.is_alphanumeric())
                .any(|part| part.starts_with(word))
        })
    });
    found
        .into_iter()
        .filter_map(|entry| {
            SearchResult::new(entry.id.clone(), entry.title.clone())
                .ok()
                .map(|result| result.subtitle(entry.within.clone()))
        })
        .take(query.limit)
        .collect()
}

impl App {
    /// Answers the desktop's Search on the app's own bus name.
    pub(crate) fn serve_search(&mut self) {
        let entries = Arc::clone(&self.desktop_search.entries);
        let provider = SearchProvider::blocking(move |query| search(&lock(&entries), query));
        if let Err(error) = self.instance.serve_search(provider.takes_text()) {
            eprintln!("Messages could not answer the desktop's Search: {error}");
        }
    }

    pub(crate) fn refresh_desktop_search(&mut self) {
        let now = (
            self.store_epoch,
            self.revision,
            self.store.conversations.len(),
        );
        if self.desktop_search.read_at == Some(now) {
            return;
        }
        self.desktop_search.read_at = Some(now);
        *lock(&self.desktop_search.entries) = if self.demo {
            Vec::new()
        } else {
            entries(&self.store)
        };
    }

    /// Opens what was chosen in the desktop's Search once the chats are read.
    pub(crate) fn open_searched(&mut self) -> Task<Message> {
        if self.loading || self.desktop_search.chosen.is_empty() {
            return Task::none();
        }
        let chosen = std::mem::take(&mut self.desktop_search.chosen);
        Task::batch(chosen.into_iter().map(|chosen| match chosen.request {
            SearchRequest::Open { id, .. } => self.open_searched_chat(&id, chosen.text),
            SearchRequest::Search { query } => self.reduce(Message::Search(query)),
        }))
    }

    /// The text joins what was already written there, for the person to send.
    fn open_searched_chat(&mut self, id: &str, text: Option<String>) -> Task<Message> {
        let Some(room) = self
            .store
            .conversations
            .iter_mut()
            .find(|room| offered(room) && room_id(&room.key) == id)
        else {
            return Task::none();
        };
        let key = room.key.clone();
        if let Some(text) = text {
            if !room.draft.trim().is_empty() {
                room.draft.push('\n');
            }
            room.draft.push_str(&text);
        }
        let open = self.reduce(Message::Select(key));
        self.editor.perform(iced::widget::text_editor::Action::Move(
            iced::widget::text_editor::Motion::DocumentEnd,
        ));
        Task::batch([open, self.focus_composer_after_dialog(), self.save()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_found_by_name_opens_with_the_typed_text_and_archived_ones_stay_out() {
        let (mut app, _) = App::sample();
        app.loading = false;
        let room = &mut app.store.conversations[0];
        room.title = "Inês Sousa".into();
        room.draft = "Hi".into();
        let key = room.key.clone();
        let query = |text: &str| SearchQuery {
            text: text.into(),
            limit: 5,
            locale: None,
        };
        let found = search(&entries(&app.store), &query("ines"));
        assert_eq!(found[0].id(), room_id(&key));
        app.desktop_search.chosen.push(SearchActivation {
            request: SearchRequest::Open {
                id: room_id(&key),
                query: "ines".into(),
            },
            text: Some("On my way".into()),
            context: None,
            context_error: None,
        });
        let sent = app.store.room(&key).unwrap().messages.len();
        drop(app.open_searched());
        assert_eq!(app.selected.as_ref(), Some(&key));
        assert_eq!(app.editor.text().trim_end(), "Hi\nOn my way");
        assert_eq!(app.store.room(&key).unwrap().messages.len(), sent);
        app.store.room_mut(&key).unwrap().archived = true;
        assert!(search(&entries(&app.store), &query("ines")).is_empty());
    }
}

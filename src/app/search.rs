use std::collections::{HashMap, HashSet};

use iced::Task;
use messages_core::{AccountId, ChatMessage, RoomKey, contains_lowercased_into};

use super::{App, Filter, Message};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectedRoom {
    pub conv_idx: usize,
    pub level: u8,
    pub has_children: bool,
    pub search_preview_msg_idx: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SidebarCacheKey {
    revision: u64,
    store_epoch: u64,
    conversations_len: usize,
    accounts_len: usize,
    filter: Filter,
    account_filter: Option<AccountId>,
    search: String,
}

#[derive(Clone, Debug)]
pub(crate) struct SidebarCache {
    key: SidebarCacheKey,
    rooms: Vec<ProjectedRoom>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchHitsCacheKey {
    revision: u64,
    store_epoch: u64,
    selected: Option<RoomKey>,
    messages_len: usize,
    search: String,
}

#[derive(Clone, Debug)]
pub(crate) struct SearchHitsCache {
    key: SearchHitsCacheKey,
    room_idx: Option<usize>,
    hits: Vec<usize>,
}

impl App {
    pub(crate) fn sidebar_rooms(&self) -> Vec<ProjectedRoom> {
        let key = SidebarCacheKey {
            revision: self.revision,
            store_epoch: self.store_epoch,
            conversations_len: self.store.conversations.len(),
            accounts_len: self.store.accounts.len(),
            filter: self.filter.clone(),
            account_filter: self.account_filter,
            search: self.search.clone(),
        };
        if let Some(cached) = self.sidebar_cache.borrow().as_ref()
            && cached.key == key
        {
            return cached.rooms.clone();
        }
        let rooms = self.compute_sidebar_rooms();
        *self.sidebar_cache.borrow_mut() = Some(SidebarCache {
            key,
            rooms: rooms.clone(),
        });
        rooms
    }

    fn compute_sidebar_rooms(&self) -> Vec<ProjectedRoom> {
        let query = self.search.trim().to_lowercase();
        let unread_only = self.filter == Filter::Unread;
        let archived = self.filter == Filter::Archived;
        let mut scratch = String::new();

        let mut visible: Vec<(usize, Option<usize>)> = self
            .store
            .conversations
            .iter()
            .enumerate()
            .filter_map(|(idx, room)| {
                if room.archived != archived
                    || (unread_only && room.unread == 0)
                    || self.account_filter.is_some_and(|id| room.key.account != id)
                {
                    return None;
                }
                if query.is_empty() {
                    return Some((idx, None));
                }
                let title_matches = contains_lowercased_into(&room.title, &query, &mut scratch);
                let matching_msg = room
                    .messages
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, message)| {
                        !message.deleted
                            && message.is_readable()
                            && contains_lowercased_into(&message.body, &query, &mut scratch)
                    })
                    .map(|(msg_idx, _)| msg_idx);
                if title_matches || matching_msg.is_some() {
                    Some((idx, matching_msg))
                } else {
                    None
                }
            })
            .collect();

        visible.sort_by(|&(a_idx, _), &(b_idx, _)| {
            let a = &self.store.conversations[a_idx];
            let b = &self.store.conversations[b_idx];
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at().cmp(&a.updated_at()))
        });

        let visible_keys: HashSet<(AccountId, &str)> = visible
            .iter()
            .map(|&(idx, _)| {
                let room = &self.store.conversations[idx];
                (room.key.account, room.key.room.as_str())
            })
            .collect();

        type ParentKey<'a> = (AccountId, &'a str);
        type RoomMatch = (usize, Option<usize>);

        let mut children_by_parent: HashMap<ParentKey<'_>, Vec<RoomMatch>> = HashMap::new();
        for &(idx, preview_idx) in &visible {
            let room = &self.store.conversations[idx];
            if let Some(parent) = room.parent_room.as_deref()
                && visible_keys.contains(&(room.key.account, parent))
            {
                children_by_parent
                    .entry((room.key.account, parent))
                    .or_default()
                    .push((idx, preview_idx));
            }
        }

        let mut ordered = Vec::with_capacity(visible.len());
        for &(idx, preview_idx) in &visible {
            let room = &self.store.conversations[idx];
            if room
                .parent_room
                .as_deref()
                .is_some_and(|parent| visible_keys.contains(&(room.key.account, parent)))
            {
                continue;
            }
            ordered.push((idx, preview_idx));
            if let Some(children) =
                children_by_parent.get(&(room.key.account, room.key.room.as_str()))
            {
                ordered.extend_from_slice(children);
            }
        }

        // Derive tree flags from the emitted rows, including snapshots with repeated room keys.
        let ordered_keys: HashSet<_> = ordered
            .iter()
            .map(|&(idx, _)| {
                let room = &self.store.conversations[idx];
                (room.key.account, room.key.room.as_str())
            })
            .collect();
        let ordered_parents: HashSet<_> = ordered
            .iter()
            .filter_map(|&(idx, _)| {
                let room = &self.store.conversations[idx];
                room.parent_room
                    .as_deref()
                    .map(|parent| (room.key.account, parent))
            })
            .collect();
        ordered
            .into_iter()
            .map(|(idx, preview_idx)| {
                let room = &self.store.conversations[idx];
                ProjectedRoom {
                    conv_idx: idx,
                    level: u8::from(
                        room.parent_room.as_deref().is_some_and(|parent| {
                            ordered_keys.contains(&(room.key.account, parent))
                        }),
                    ),
                    has_children: ordered_parents
                        .contains(&(room.key.account, room.key.room.as_str())),
                    search_preview_msg_idx: preview_idx,
                }
            })
            .collect()
    }

    pub fn search_hits(&self) -> Vec<&ChatMessage> {
        let Some(selected) = self.selected.as_ref() else {
            return Vec::new();
        };
        let room_idx = self
            .store
            .conversations
            .iter()
            .position(|room| &room.key == selected);
        let Some(room_idx) = room_idx else {
            return Vec::new();
        };
        let room = &self.store.conversations[room_idx];
        let key = SearchHitsCacheKey {
            revision: self.revision,
            store_epoch: self.store_epoch,
            selected: self.selected.clone(),
            messages_len: room.messages.len(),
            search: self.search.clone(),
        };
        if let Some(cached) = self.search_hits_cache.borrow().as_ref()
            && cached.key == key
            && cached.room_idx == Some(room_idx)
        {
            return cached
                .hits
                .iter()
                .filter_map(|&idx| room.messages.get(idx))
                .collect();
        }
        let query = self.search.trim().to_lowercase();
        let hit_indices: Vec<usize> = if query.is_empty() {
            Vec::new()
        } else {
            let mut scratch = String::new();
            room.messages
                .iter()
                .enumerate()
                .filter(|(_, message)| {
                    message.is_readable()
                        && !message.deleted
                        && contains_lowercased_into(&message.body, &query, &mut scratch)
                })
                .map(|(idx, _)| idx)
                .collect()
        };
        let hits: Vec<&ChatMessage> = hit_indices.iter().map(|&idx| &room.messages[idx]).collect();
        *self.search_hits_cache.borrow_mut() = Some(SearchHitsCache {
            key,
            room_idx: Some(room_idx),
            hits: hit_indices,
        });
        hits
    }

    pub(super) fn step_search(&mut self, direction: i8) -> Task<Message> {
        let hits = self.search_hits();
        if hits.is_empty() {
            self.search_hit = None;
            return Task::none();
        }
        let index = hits
            .iter()
            .position(|message| Some(&message.id) == self.search_hit.as_ref())
            .unwrap_or(0);
        let next = if direction < 0 {
            (index + hits.len() - 1) % hits.len()
        } else {
            (index + 1) % hits.len()
        };
        self.search_hit = Some(hits[next].id.clone());
        self.reveal_search_hit()
    }

    pub(super) fn reveal_search_hit(&mut self) -> Task<Message> {
        let Some(key) = self.selected.clone() else {
            return Task::none();
        };
        let Some(index) = self.store.room(&key).and_then(|r| {
            r.readable_messages()
                .position(|m| Some(&m.id) == self.search_hit.as_ref())
        }) else {
            return Task::none();
        };
        let _ = self.prepare_transcript(false);
        if let Some(p) = self.scroll_positions.get_mut(&key) {
            p.layout.follow = false;
            p.y = (p.layout.model.offset_of(index + 1) - p.layout.model.height_of(0)).max(0.0);
            return super::transcript::scroll_to(&key, p.y);
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_projection(app: &App) -> Vec<(RoomKey, u8, bool, Option<String>)> {
        let visible = app.visible_rooms();
        let mut ordered = Vec::with_capacity(visible.len());
        for room in &visible {
            if room.parent_room.as_ref().is_some_and(|parent| {
                visible
                    .iter()
                    .any(|other| other.key.account == room.key.account && other.key.room == *parent)
            }) {
                continue;
            }
            ordered.push(*room);
            ordered.extend(visible.iter().copied().filter(|child| {
                child.key.account == room.key.account
                    && child.parent_room.as_ref() == Some(&room.key.room)
            }));
        }
        let query = app.search.trim().to_lowercase();
        ordered
            .iter()
            .map(|room| {
                let level = u8::from(room.parent_room.as_ref().is_some_and(|parent| {
                    ordered.iter().any(|other| {
                        other.key.account == room.key.account && other.key.room == *parent
                    })
                }));
                let children = ordered.iter().any(|other| {
                    other.key.account == room.key.account
                        && other.parent_room.as_ref() == Some(&room.key.room)
                });
                let preview = if !query.is_empty() {
                    room.readable_messages()
                        .rev()
                        .find(|message| {
                            !message.deleted && message.body.to_lowercase().contains(&query)
                        })
                        .map(|message| message.body.clone())
                } else {
                    None
                };
                (room.key.clone(), level, children, preview)
            })
            .collect()
    }

    #[test]
    fn contains_lowercased_matches_to_lowercase_across_ascii_and_unicode() {
        let cases = [
            ("Hello World", "hello"),
            ("Hello World", "WORLD"),
            ("Hello World", ""),
            ("Short", "much longer needle"),
            ("ASCII only", "café"),
            ("Café Latte", "café"),
            ("Straße", "straße"),
            ("ΟΔΟΣ", "οδοσ"),
            ("İstanbul", "i̇stanbul"),
            ("Release 1.2.3", "release 1.2"),
        ];
        let mut scratch = String::new();
        for (haystack, raw_query) in cases {
            let query_lower = raw_query.to_lowercase();
            assert_eq!(
                contains_lowercased_into(haystack, &query_lower, &mut scratch),
                haystack.to_lowercase().contains(&query_lower),
                "haystack={haystack:?} query={raw_query:?}"
            );
        }
    }

    fn check(app: &App) {
        let projected: Vec<_> = app
            .sidebar_rooms()
            .into_iter()
            .map(|entry| {
                let room = &app.store.conversations[entry.conv_idx];
                let preview = entry
                    .search_preview_msg_idx
                    .and_then(|idx| room.messages.get(idx))
                    .map(|m| m.body.clone());
                (room.key.clone(), entry.level, entry.has_children, preview)
            })
            .collect();
        assert_eq!(projected, reference_projection(app));
        let query = app.search.trim().to_lowercase();
        let expected: Vec<_> = app
            .current_room()
            .into_iter()
            .flat_map(messages_core::Conversation::readable_messages)
            .filter(|message| {
                !query.is_empty()
                    && !message.deleted
                    && message.body.to_lowercase().contains(&query)
            })
            .map(|message| message.id.as_str())
            .collect();
        let actual: Vec<_> = app
            .search_hits()
            .into_iter()
            .map(|message| message.id.as_str())
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn sidebar_projection_and_search_hits_match_reference_and_refresh() {
        let (mut app, _) = App::sample();
        app.loading = false;

        for query in ["", "a", "Design", "meeting", "nonexistent-xyz"] {
            app.search = query.to_owned();
            check(&app);
            check(&app);
        }

        app.search.clear();
        if let Some(room) = app.store.conversations.last_mut() {
            room.pinned = !room.pinned;
        }
        app.changed();
        check(&app);

        app.filter = Filter::Unread;
        check(&app);
        app.filter = Filter::Archived;
        check(&app);
        app.filter = Filter::All;
        app.search = "a".to_owned();
        check(&app);
    }

    #[test]
    fn warm_search_caches_follow_messages_rooms_and_account_switches() {
        use messages_core::{ChangeKind, MessageChange};
        use messages_protocols::SyncBatch;

        let (mut app, _) = App::sample();
        app.loading = false;
        app.window_focused = false;
        let key = app.selected.clone().expect("sample selection");
        let account = key.account;
        let other = app
            .store
            .accounts
            .iter()
            .find(|row| row.id != account)
            .expect("other account")
            .id;
        let mut room = app.store.room(&key).expect("sample room").clone();
        let mut incoming = room.messages.last().expect("sample message").clone();
        incoming.id = "new-message".into();
        incoming.body = "Café quarterly".into();
        incoming.timestamp += chrono::Duration::seconds(1);
        incoming.own = false;
        drop(app.update(Message::Search("quarterly".into())));
        check(&app);
        app.apply_sync(
            account,
            SyncBatch {
                messages: vec![(key.clone(), vec![incoming.clone()])],
                ..SyncBatch::default()
            },
        );
        check(&app);
        assert!(
            app.search_hits()
                .iter()
                .any(|message| message.id == incoming.id)
        );
        for kind in [
            ChangeKind::Edit {
                timestamp: incoming.timestamp.timestamp_millis(),
                body: "edited away".into(),
            },
            ChangeKind::Edit {
                timestamp: incoming.timestamp.timestamp_millis() + 1,
                body: incoming.body.clone(),
            },
            ChangeKind::Delete,
        ] {
            app.apply_sync(
                account,
                SyncBatch {
                    changes: vec![MessageChange {
                        account,
                        room: Some(key.room.clone()),
                        message: incoming.id.clone(),
                        kind,
                    }],
                    ..SyncBatch::default()
                },
            );
            check(&app);
        }
        assert!(app.search_hits().is_empty());

        room.messages.clear();
        room.title = "Quarterly · parent".into();
        app.apply_sync(
            account,
            SyncBatch {
                conversations: vec![room.clone()],
                ..SyncBatch::default()
            },
        );
        check(&app);
        room.key.room = "new-room".into();
        room.title = "Quarterly · thread".into();
        room.parent_room = Some(key.room.clone());
        app.apply_sync(
            account,
            SyncBatch {
                conversations: vec![room.clone()],
                ..SyncBatch::default()
            },
        );
        check(&app);
        drop(app.update(Message::AccountFilter(Some(other))));
        check(&app);
        drop(app.update(Message::AccountFilter(Some(account))));
        check(&app);
        drop(app.update(Message::DeleteConversation(room.key)));
        check(&app);

        app.filter = Filter::Unread;
        check(&app);
        app.apply_sync(
            account,
            SyncBatch {
                read_through: vec![(key.clone(), incoming.timestamp.timestamp_millis())],
                ..SyncBatch::default()
            },
        );
        check(&app);

        app.filter = Filter::All;
        check(&app);
        let mut store = app.store.clone();
        let replacement = store
            .room_mut(&key)
            .expect("same room in replacement snapshot");
        replacement.title = "Renamed after restore".into();
        replacement
            .messages
            .iter_mut()
            .find(|message| !message.deleted)
            .expect("same transcript length")
            .body = "quarterly restored".into();
        drop(
            app.update(Message::Loaded(Ok(Some(crate::persistence::Snapshot {
                version: 1,
                preferences: app.preferences.clone(),
                store,
                demo: true,
                selected: Some(key),
                dark: None,
                connections: Vec::new(),
                credential_keys: Default::default(),
                credential_cleanup: Vec::new(),
                account_purges: Vec::new(),
            })))),
        );
        check(&app);
    }
}

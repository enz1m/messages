use iced::{Task, widget::text_editor};
use messages_core::RoomKey;

use super::{App, Message};

impl App {
    pub(super) fn delete_conversation(&mut self, key: RoomKey) -> Task<Message> {
        if self.loading
            || self.persistence_blocked
            || self.file_busy.contains(&key)
            || self.attachment_operations_pending(&key)
        {
            return Task::none();
        }
        let draft = self
            .store
            .room(&key)
            .map(|room| room.draft_attachments.clone())
            .unwrap_or_default();
        if let Err(error) = self.store.delete_chat(&key, chrono::Utc::now()) {
            self.notice = Some(error.to_string().into());
            return Task::none();
        }
        self.withdraw_room_notification(&key);
        let stop = self.stop_typing(&key);
        self.typing.retain(|(room, _), _| room != &key);
        self.scroll_positions.remove(&key);
        self.history_busy.remove(&key);
        self.history_errors.remove(&key);
        self.previews.retain(|preview, _| preview.room != key);
        self.preview_tasks.retain(|preview, _| preview.room != key);
        self.visible_previews.retain(|preview| preview.room != key);
        if self.selected.as_ref() == Some(&key) {
            self.selected = self
                .store
                .conversations
                .first()
                .map(|room| room.key.clone());
            self.editor = text_editor::Content::with_text(
                self.current_room()
                    .map(|room| room.draft.as_str())
                    .unwrap_or(""),
            );
            self.editing = None;
            self.show_detail = false;
        }
        self.changed();
        self.file_reclaims.extend(
            draft
                .into_iter()
                .map(|file| (self.revision, key.clone(), file)),
        );
        Task::batch([stop, self.close_dialog(), self.save()])
    }

    pub(super) fn respond_invite(&mut self, key: RoomKey, accept: bool) -> Task<Message> {
        if self.loading
            || self.invite_busy.contains(&key)
            || !self.store.room(&key).is_some_and(|room| room.invited)
        {
            return Task::none();
        }
        let Some(adapter) = self.adapters.get(&key.account).cloned() else {
            self.notice = Some(
                crate::platform::localization::text("messages-notice-reconnect-account").into(),
            );
            return Task::none();
        };
        self.invite_busy.insert(key.clone());
        let session = self.session(key.account);
        let target = key.clone();
        Task::perform(
            async move {
                adapter
                    .respond_invite(&target, accept)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |result| Message::InviteResponded(session, key, accept, result),
        )
    }

    pub(super) fn finish_invite_response(
        &mut self,
        session: super::lifecycle::Session,
        key: RoomKey,
        accept: bool,
        result: Result<(), String>,
    ) -> Task<Message> {
        self.invite_busy.remove(&key);
        if self.session(key.account) != session {
            return Task::none();
        }
        match result {
            Ok(()) => {
                if accept {
                    let capabilities = self
                        .adapters
                        .get(&key.account)
                        .map(|adapter| adapter.capabilities())
                        .unwrap_or_default();
                    if let Some(room) = self.store.room_mut(&key) {
                        room.invited = false;
                        room.invited_by = None;
                        room.capabilities = capabilities;
                    }
                    self.changed();
                    Task::batch([self.save(), self.sync_account(key.account)])
                } else {
                    self.store.conversations.retain(|room| room.key != key);
                    if self.selected.as_ref() == Some(&key) {
                        self.selected = self
                            .store
                            .conversations
                            .first()
                            .map(|room| room.key.clone());
                        self.show_detail = false;
                    }
                    self.changed();
                    self.save()
                }
            }
            Err(error) => {
                self.notice = Some(error.into());
                Task::none()
            }
        }
    }

    fn attachment_operations_pending(&self, key: &RoomKey) -> bool {
        self.file_operations
            .iter()
            .any(|operation| match operation {
                super::files::Purpose::Attach(_, room)
                | super::files::Purpose::Save(_, room, ..)
                | super::files::Purpose::Open(_, room, ..) => room == key,
            })
    }
}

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

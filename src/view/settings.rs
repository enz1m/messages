use super::*;
use crate::app::customization::{BubbleSide, Preference};
use enzui_iced_widgets::combo_box::enz_combo_box;
use enzui_iced_widgets::preferences_row::enz_preferences_row;
use iced::widget::column;
use messages_core::AccountId;

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let mut accounts =
        column![enz_text(text("messages-accounts")).size(TextSize::Headline)].spacing(12);
    for account in &app.store.accounts {
        accounts = accounts.push(
            enzui_iced_widgets::list_row_surface::enz_list_row_surface(
                row![
                    avatar(app, &account.label, 32.0),
                    column![
                        enz_text(&account.label).size(TextSize::Body),
                        hint(&account.user_id)
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    hint(l10n::connection_label(&account.connection)),
                    enzui_iced_widgets::icon::enz_icon("navigation.forward")
                        .size(16.0)
                        .into_element()
                ]
                .spacing(10)
                .align_y(iced::Alignment::Center),
                Message::Open(Dialog::AccountSettings(account.id)),
            )
            .row_height(52.0)
            .content_padding(8.0)
            .label(&account.label)
            .id_prefix(format!("messages-settings-account-{}", account.id)),
        );
    }
    accounts = accounts.push(
        enz_button(
            text("messages-add-account"),
            Message::Open(Dialog::ConnectAccount),
        )
        .id(WidgetId::new("messages-settings-add"))
        .kind(ButtonKind::Secondary)
        .icon("plus")
        .size(ButtonSize::Sm),
    );
    if let Some(notice) = &app.credential_notice {
        accounts = accounts.push(hint(notice));
    }
    if !app.credential_failed.is_empty() {
        accounts = accounts.push(
            enz_button(
                text("messages-retry-keyring-cleanup"),
                Message::RetryCredentials,
            )
            .id(WidgetId::new("messages-settings-keyring-retry"))
            .kind(ButtonKind::Secondary),
        );
    }
    let theme_options = [
        ("messages-theme-system", None),
        ("messages-theme-light", Some(false)),
        ("messages-theme-dark", Some(true)),
    ];
    let theme = text(match app.dark_override {
        Some(true) => "messages-theme-dark",
        Some(false) => "messages-theme-light",
        None => "messages-theme-system",
    });
    let format_px = |n: u8| {
        let mut args = enzui_iced_core::localization::Arguments::new();
        args.set("size", l10n::format_number(n));
        l10n::text_with("messages-px", &args)
    };
    let size = format_px(app.preferences.text_size);
    let corner_options = [
        ("messages-corners-subtle", 6.0_f32),
        ("messages-corners-rounded", 10.0_f32),
        ("messages-corners-soft", 18.0_f32),
    ];
    let rounding = text(if app.preferences.bubble_radius <= 6.0 {
        "messages-corners-subtle"
    } else if app.preferences.bubble_radius >= 16.0 {
        "messages-corners-soft"
    } else {
        "messages-corners-rounded"
    });
    let appearance = column![
        enz_text(text("messages-appearance")).size(TextSize::Headline),
        enz_combo_box(
            text("messages-theme"),
            theme_options.iter().map(|(key, _)| text(key)).collect(),
            Some(theme),
            |_| Message::SetTheme(None),
        )
        .on_select_index(move |index| {
            Message::SetTheme(theme_options.get(index).and_then(|(_, value)| *value))
        }),
        enz_combo_box(
            text("messages-text-size"),
            (11u8..=22).map(format_px).collect(),
            Some(size),
            |_| Message::Preference(Preference::TextSize(13)),
        )
        .on_select_index(|index| Message::Preference(Preference::TextSize(11 + index as u8))),
        bubble_colors(app, BubbleSide::Sent),
        bubble_colors(app, BubbleSide::Received),
        enz_combo_box(
            text("messages-corners"),
            corner_options.iter().map(|(key, _)| text(key)).collect(),
            Some(rounding),
            |_| Message::Preference(Preference::BubbleRadius(10.0)),
        )
        .on_select_index(move |index| {
            Message::Preference(Preference::BubbleRadius(
                corner_options
                    .get(index)
                    .map(|(_, radius)| *radius)
                    .unwrap_or(10.0),
            ))
        }),
        switch_row(
            app.preferences.group_messages,
            text("messages-group-times"),
            |value| Message::Preference(Preference::GroupMessages(value))
        ),
        bubble_preview(app),
    ]
    .spacing(14);
    let privacy = column![
        enz_text(text("messages-privacy")).size(TextSize::Headline),
        hint(text("messages-privacy-hint")),
    ]
    .spacing(16);
    let connected = app
        .notifications
        .as_ref()
        .is_some_and(|client| client.ready());
    let mut notifications = column![
        enz_text(text("messages-notification-page")).size(TextSize::Headline),
        switch_row(
            app.preferences.notifications,
            text("messages-notifications"),
            |enabled| Message::Preference(Preference::Notifications(enabled))
        ),
        switch_row(
            app.preferences.notification_preview,
            text("messages-previews"),
            |enabled| Message::Preference(Preference::NotificationPreview(enabled))
        ),
        hint(text("messages-notification-help")),
        hint(text(if connected {
            "messages-notification-service-connected"
        } else {
            "messages-notification-service-unavailable"
        })),
        enz_button(
            text("messages-notification-test-button"),
            Message::TestNotification,
        )
        .id(WidgetId::new("messages-test-notification"))
        .enabled(app.preferences.notifications && connected),
    ]
    .spacing(14);
    if app.notifications.is_none() {
        notifications = notifications.push(
            enz_button(
                text("messages-notification-retry"),
                Message::RetryNotifications,
            )
            .id(WidgetId::new("messages-retry-notifications"))
            .enabled(!app.notification_connecting),
        );
    }
    if !app.store.accounts.is_empty() {
        notifications =
            notifications.push(enz_text(text("messages-accounts")).size(TextSize::Caption));
    }
    for account in &app.store.accounts {
        let id = account.id;
        notifications = notifications.push(
            enz_preferences_row(account.label.clone())
                .switch(app.preferences.account(id).notifications, move |v| {
                    Message::Preference(Preference::AccountNotifications(id, v))
                })
                .label_min_width(100.0)
                .id_prefix(format!("messages-notifications-account-{id}"))
                .into_element(),
        );
    }
    let settings = enzui_iced_widgets::settings_dialog::enz_settings_dialog(true, app.window_size)
        .title(text("messages-settings"))
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "accounts",
                text("messages-accounts"),
            )
            .icon("users"),
            accounts,
        )
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "appearance",
                text("messages-appearance"),
            )
            .icon("palette"),
            appearance,
        )
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "notifications",
                text("messages-notification-page"),
            )
            .icon("bell"),
            notifications,
        )
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "privacy",
                text("messages-privacy-page"),
            )
            .icon("shield"),
            privacy,
        )
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "shortcuts",
                text("messages-shortcuts"),
            )
            .icon("keyboard"),
            enzui_iced_widgets::editable_shortcuts::enz_editable_shortcuts(
                &app.shortcuts,
                app.shortcut_armed.as_deref(),
                Message::ShortcutSettings,
            )
            .feedback(
                app.shortcut_feedback
                    .as_ref()
                    .map(|(id, text)| (id.as_str(), text.as_str())),
            )
            .into_element(),
        )
        .page(
            enzui_iced_widgets::settings_dialog::SettingsPage::new(
                "devices",
                text("messages-devices"),
            )
            .icon("camera"),
            super::devices::view(app),
        )
        .page_lazy(
            enzui_iced_widgets::about_dialog::about_page().icon("info"),
            || crate::about::INFO.page(Message::AboutLink),
        )
        .selected(&app.settings_page)
        .stacked_navigation(app.settings_drilled_in, Message::SettingsOverview)
        .on_select(Message::SettingsPage)
        .on_done(Message::CloseDialog);
    let shortcuts_shown = app.settings_page == "shortcuts"
        && (app.settings_drilled_in
            || settings.resolved_nav()
                != enzui_iced_widgets::settings_dialog::SettingsNav::Stacked);
    let settings = settings.actions(shortcuts_shown.then(|| {
        enzui_iced_widgets::editable_shortcuts::editable_shortcuts_reset_all_action(|| {
            Message::ShortcutSettings(
                enzui_iced_widgets::editable_shortcuts::EditableShortcutsEvent::ResetAll,
            )
        })
    }));
    settings.into_presented_surface(Some(Box::new(|| Message::CloseDialog)))
}

fn switch_row<'a>(
    value: bool,
    label: impl Into<std::borrow::Cow<'a, str>>,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    enz_preferences_row(label)
        .switch(value, on_toggle)
        .label_min_width(100.0)
        .id_prefix("messages-preference")
        .into_element()
}

fn bubble_preview(app: &App) -> Element<'_, Message> {
    use enzui_iced_widgets::chat_bubble::{ChatRole, enz_chat_bubble};
    column![
        enz_text(text("messages-preview")).size(TextSize::Body),
        enz_chat_bubble(text("messages-preview-received"), ChatRole::Assistant)
            .tokens(super::conversation::bubble_tokens(app))
            .into_element(),
        enz_chat_bubble(text("messages-preview-sent"), ChatRole::User)
            .tokens(super::conversation::bubble_tokens(app))
            .into_element(),
    ]
    .spacing(8)
    .into()
}

pub(super) fn account(app: &App, id: AccountId) -> Element<'_, Message> {
    let Some(account) = app.store.accounts.iter().find(|a| a.id == id) else {
        return hint(text("messages-account-removed"));
    };
    let prefs = app.preferences.account(id);
    let mut body = column![
        row![
            avatar(app, &account.label, 40.0),
            column![
                enz_text(&account.label).size(TextSize::Headline),
                hint(&account.user_id),
                hint(l10n::connection_label(&account.connection))
            ]
            .spacing(3)
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center),
        switch_row(
            prefs.notifications,
            text("messages-account-notifications"),
            move |value| Message::Preference(Preference::AccountNotifications(id, value))
        ),
    ]
    .spacing(16);
    if account
        .capabilities
        .supports(messages_core::Capability::ReadReceipts)
    {
        body = body.push(switch_row(
            prefs.read_receipts,
            text("messages-send-read-receipts"),
            move |value| Message::Preference(Preference::AccountRead(id, value)),
        ));
    }
    if account
        .capabilities
        .supports(messages_core::Capability::Typing)
    {
        body = body.push(switch_row(
            prefs.typing_indicators,
            text("messages-share-typing"),
            move |value| Message::Preference(Preference::AccountTyping(id, value)),
        ));
    }
    if app
        .adapters
        .get(&id)
        .is_some_and(|adapter| adapter.supports_encryption_recovery())
    {
        body = body.push(
            enz_button(
                text("messages-restore-encryption-keys"),
                Message::MatrixRecovery(id),
            )
            .id(WidgetId::from(format!("messages-account-{id}-keys")))
            .kind(ButtonKind::Secondary)
            .icon("shield"),
        );
    }
    body.push(
        row![
            enz_button(text("messages-reconnect"), Message::Reconnect(id))
                .id(WidgetId::from(format!("messages-account-{id}-reconnect")))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Sm),
            enz_button(text("messages-sign-in"), Message::LoginLoad(id))
                .id(WidgetId::from(format!("messages-account-{id}-login")))
                .kind(ButtonKind::Quiet)
                .size(ButtonSize::Sm)
                .enabled(app.adapters.contains_key(&id)),
            Space::new().width(Length::Fill),
            enz_toolbar_icon("trash-2", Message::Open(Dialog::RemoveAccount(id)))
                .id(WidgetId::from(format!("messages-account-{id}-remove")))
                .aria_label(text("messages-remove-account"))
                .tooltip(text("messages-remove-account"))
        ]
        .spacing(8),
    )
    .push(
        enz_button(
            text("messages-back-to-settings"),
            Message::Open(Dialog::Settings),
        )
        .id(WidgetId::from(format!("messages-account-{id}-back")))
        .kind(ButtonKind::Quiet)
        .icon("navigation.back")
        .size(ButtonSize::Sm),
    )
    .into()
}

fn bubble_colors(app: &App, side: BubbleSide) -> Element<'_, Message> {
    use enzui_iced_widgets::color_picker::{Hsva, enz_color_picker};
    let (label_key, custom_key, id, selected, default_id, default_key) = match side {
        BubbleSide::Sent => (
            "messages-sent-bubble-color",
            "messages-custom-sent-bubble-color",
            "sent",
            &app.preferences.bubble_color,
            "System accent",
            "messages-color-system-accent",
        ),
        BubbleSide::Received => (
            "messages-received-bubble-color",
            "messages-custom-received-bubble-color",
            "received",
            &app.preferences.received_bubble_color,
            "System surface",
            "messages-color-system-surface",
        ),
    };
    let label = text(label_key);
    let custom_label = text(custom_key);
    let preference = move |color| {
        Message::Preference(match side {
            BubbleSide::Sent => Preference::BubbleColor(color),
            BubbleSide::Received => Preference::ReceivedBubbleColor(color),
        })
    };
    let mut colors = row![].spacing(10).align_y(iced::Alignment::Center);
    for (name, color_key) in [
        (default_id, default_key),
        ("Ocean", "messages-color-ocean"),
        ("Forest", "messages-color-forest"),
        ("Plum", "messages-color-plum"),
        ("Neutral", "messages-color-neutral"),
    ] {
        colors = colors.push(
            enzui_iced_widgets::color_swatch::enz_color_swatch(
                super::conversation::bubble_fill(app, name),
                preference(name.into()),
            )
            .size(30.0)
            .radius(15.0)
            .aria_label(format!("{label}: {}", text(color_key)))
            .id_prefix(format!("messages-bubble-{id}-{name}"))
            .selected(selected == name)
            .into_element(),
        );
    }
    let mut spectrum = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_4));
    for (position, color) in [
        (0.0, iced::Color::from_rgb8(216, 79, 108)),
        (0.25, iced::Color::from_rgb8(229, 165, 61)),
        (0.5, iced::Color::from_rgb8(64, 165, 137)),
        (0.75, iced::Color::from_rgb8(74, 123, 205)),
        (1.0, iced::Color::from_rgb8(151, 79, 177)),
    ] {
        spectrum = spectrum.add_stop(position, color);
    }
    colors = colors.push(
        enzui_iced_widgets::focus_button::focus_button(
            container(
                enzui_iced_widgets::icon::enz_icon("pipette")
                    .size(15.0)
                    .tint(iced::Color::WHITE)
                    .into_element(),
            )
            .center(30.0),
            Message::ToggleBubblePicker(side),
        )
        .id(WidgetId::from(format!("messages-custom-bubble-{id}")))
        .width(30.0)
        .height(30.0)
        .padding(0)
        .content_align_x(iced::Alignment::Center)
        .content_align_y(iced::Alignment::Center)
        .semantics(
            enzui_iced_core::semantics::Semantics::new(enzui_iced_core::semantics::Role::Button)
                .label(custom_label.clone()),
        )
        .style_focus(move |theme: &iced::Theme, status| {
            let focus = matches!(
                status,
                enzui_iced_widgets::focus_button::FocusStatus::Focused
            );
            iced::widget::button::Style {
                background: Some(iced::Background::Gradient(spectrum.into())),
                border: iced::Border {
                    radius: 15.0.into(),
                    width: if focus
                        || matches!(
                            status,
                            enzui_iced_widgets::focus_button::FocusStatus::Hovered
                                | enzui_iced_widgets::focus_button::FocusStatus::Pressed
                        ) {
                        2.0
                    } else {
                        1.0
                    },
                    color: if focus {
                        theme.palette().primary.base.color
                    } else {
                        theme.palette().background.strong.color
                    },
                },
                ..Default::default()
            }
        }),
    );
    let mut section = column![enz_text(label).size(TextSize::Body), colors.wrap()].spacing(10);
    if app.bubble_picker_open == Some(side) {
        section = section.push(
            enz_color_picker(
                Hsva::from_color(super::conversation::bubble_fill(app, selected)),
                move |value| preference(value.to_hex()),
            )
            .label(custom_label)
            .id_prefix(format!("messages-bubble-picker-{id}"))
            .plane_height(130.0)
            .into_element(),
        );
    }
    section.into()
}

use super::*;
use crate::app::customization::{BubbleSide, Preference};
use enzui_iced_widgets::combo_box::enz_combo_box;
use enzui_iced_widgets::preferences_row::{EnzPreferencesRow, enz_preferences_row};
use enzui_iced_widgets::row_card::{enz_row_card, enz_row_page, enz_row_section};
use enzui_iced_widgets::settings_dialog::{SettingsPage, enz_settings_dialog};
use enzui_iced_widgets::surface::{SurfaceTone, enz_surface};
use iced::widget::column;
use messages_core::AccountId;

/// Below this window width a row's label and a wide control don't share a line.
const WIDE_ROW_WINDOW: f32 = 560.0;

/// Settings, with one account's own page open over Accounts.
pub(super) fn view(app: &App, account: Option<AccountId>) -> Element<'_, Message> {
    let shortcuts_shown = account.is_none() && app.settings_page == "shortcuts";
    let mut dialog = enz_settings_dialog(true, app.window_size);
    if account.is_some() {
        dialog = dialog
            .drilled_in(true)
            .on_back(Message::Open(Dialog::Settings));
    }
    dialog
        .title(text("messages-settings"))
        .page_sidebar()
        .page(
            SettingsPage::new("accounts", text("messages-accounts")).icon("users"),
            match account {
                Some(id) => account_page(app, id),
                None => accounts(app),
            },
        )
        .page(
            SettingsPage::new("appearance", text("messages-appearance")).icon("palette"),
            appearance(app),
        )
        .page(
            SettingsPage::new("notifications", text("messages-notification-page")).icon("bell"),
            notifications(app),
        )
        .page(
            SettingsPage::new("privacy", text("messages-privacy-page")).icon("shield"),
            enz_text(text("messages-privacy-hint"))
                .size(TextSize::Body)
                .tone(TextTone::Muted),
        )
        .page(
            SettingsPage::new("shortcuts", text("messages-shortcuts")).icon("keyboard"),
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
            .card()
            .into_element(),
        )
        .page(
            SettingsPage::new("devices", text("messages-devices")).icon("camera"),
            super::devices::view(app),
        )
        .page_lazy(enzui_iced_widgets::about_dialog::about_page(), || {
            crate::about::INFO.page(Message::AboutLink)
        })
        .selected(if account.is_some() {
            "accounts"
        } else {
            &app.settings_page
        })
        .on_select(Message::SettingsPage)
        .on_done(Message::CloseDialog)
        .actions(shortcuts_shown.then(|| {
            enzui_iced_widgets::editable_shortcuts::editable_shortcuts_reset_all_action(|| {
                Message::ShortcutSettings(
                    enzui_iced_widgets::editable_shortcuts::EditableShortcutsEvent::ResetAll,
                )
            })
        }))
        .into_presented_surface(Some(Box::new(|| Message::CloseDialog)))
}

fn section<'a>(title: &str, card: Element<'a, Message>) -> Element<'a, Message> {
    enz_row_section(card).title(text(title)).into_element()
}

/// A row that picks one of a few values.
pub(super) fn choice_row<'a>(
    title: &str,
    icon: &'a str,
    options: Vec<String>,
    selected: Option<String>,
    on_select: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    let on_select = std::rc::Rc::new(on_select);
    let first = std::rc::Rc::clone(&on_select);
    enz_preferences_row(text(title))
        .icon(icon)
        .control(
            enz_combo_box("", options, selected, move |_| first(0))
                .on_select_index(move |index| on_select(index))
                .aria_label(text(title))
                .id_prefix(format!("messages-choice-{title}"))
                .size(enzui_iced_widgets::text_field::TextFieldSize::Sm),
        )
        .label_min_width(100.0)
        .into_element()
}

fn accounts(app: &App) -> Element<'_, Message> {
    let mut page = column![].spacing(12);
    if !app.store.accounts.is_empty() {
        page = page.push(enz_row_card(app.store.accounts.iter().map(|account| {
            let row = enzui_iced_widgets::list_row_surface::enz_list_row_surface(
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
            .row_height(52.0 + super::two_line_growth())
            .content_padding(8.0)
            .label(&account.label)
            .id_prefix(format!("messages-settings-account-{}", account.id));
            (account.id, row.into())
        })));
    }
    page = page.push(
        enz_button(
            text("messages-add-account"),
            Message::Open(Dialog::ConnectAccount),
        )
        .id(WidgetId::new("messages-settings-add"))
        .kind(ButtonKind::Secondary)
        .icon("plus"),
    );
    if let Some(notice) = &app.credential_notice {
        page = page.push(hint(notice));
    }
    if !app.credential_failed.is_empty() {
        page = page.push(
            enz_button(
                text("messages-retry-keyring-cleanup"),
                Message::RetryCredentials,
            )
            .id(WidgetId::new("messages-settings-keyring-retry"))
            .kind(ButtonKind::Secondary),
        );
    }
    page.into()
}

fn appearance(app: &App) -> Element<'_, Message> {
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
    let general = enz_row_card([
        (
            0,
            choice_row(
                "messages-theme",
                "sun-moon",
                theme_options.iter().map(|(key, _)| text(key)).collect(),
                Some(theme),
                move |index| {
                    Message::SetTheme(theme_options.get(index).and_then(|(_, value)| *value))
                },
            ),
        ),
        (
            1,
            choice_row(
                "messages-text-size",
                "a-large-small",
                (11u8..=22).map(format_px).collect(),
                Some(format_px(app.preferences.text_size)),
                |index| Message::Preference(Preference::TextSize(11 + index as u8)),
            ),
        ),
        (
            2,
            switch_row(
                app.preferences.group_messages,
                text("messages-group-times"),
                |value| Message::Preference(Preference::GroupMessages(value)),
            )
            .icon("clock")
            .into_element(),
        ),
    ]);
    let bubbles = enz_row_card([
        (0, bubble_preview(app)),
        (1, bubble_colors(app, BubbleSide::Sent)),
        (2, bubble_colors(app, BubbleSide::Received)),
        (
            3,
            choice_row(
                "messages-corners",
                "",
                corner_options.iter().map(|(key, _)| text(key)).collect(),
                Some(rounding),
                move |index| {
                    Message::Preference(Preference::BubbleRadius(
                        corner_options
                            .get(index)
                            .map_or(10.0, |(_, radius)| *radius),
                    ))
                },
            ),
        ),
    ]);
    enz_row_page([general, section("messages-preview", bubbles)])
}

fn notifications(app: &App) -> Element<'_, Message> {
    let connected = app
        .notifications
        .as_ref()
        .is_some_and(|client| client.ready());
    let switches = enz_row_card([
        (
            0,
            switch_row(
                app.preferences.notifications,
                text("messages-notifications"),
                |enabled| Message::Preference(Preference::Notifications(enabled)),
            )
            .icon("bell")
            .into_element(),
        ),
        (
            1,
            switch_row(
                app.preferences.notification_preview,
                text("messages-previews"),
                |enabled| Message::Preference(Preference::NotificationPreview(enabled)),
            )
            .icon("message-square")
            .into_element(),
        ),
    ]);
    let mut page = vec![
        enz_row_section(switches)
            .note(text("messages-notification-help"))
            .into_element(),
    ];
    if !app.store.accounts.is_empty() {
        let rows = app.store.accounts.iter().map(|account| {
            let id = account.id;
            let row = enz_preferences_row(account.label.clone())
                .switch(app.preferences.account(id).notifications, move |v| {
                    Message::Preference(Preference::AccountNotifications(id, v))
                })
                .label_min_width(100.0)
                .id_prefix(format!("messages-notifications-account-{id}"))
                .into_element();
            (id, row)
        });
        page.push(section("messages-accounts", enz_row_card(rows)));
    }
    let mut buttons = row![
        enz_button(
            text("messages-notification-test-button"),
            Message::TestNotification,
        )
        .id(WidgetId::new("messages-test-notification"))
        .kind(ButtonKind::Secondary)
        .enabled(app.preferences.notifications && connected)
    ]
    .spacing(8);
    if app.notifications.is_none() {
        buttons = buttons.push(
            enz_button(
                text("messages-notification-retry"),
                Message::RetryNotifications,
            )
            .id(WidgetId::new("messages-retry-notifications"))
            .kind(ButtonKind::Secondary)
            .enabled(!app.notification_connecting),
        );
    }
    page.push(
        column![
            buttons.wrap(),
            hint(text(if connected {
                "messages-notification-service-connected"
            } else {
                "messages-notification-service-unavailable"
            })),
        ]
        .spacing(8)
        .into(),
    );
    enz_row_page(page)
}

fn switch_row<'a>(
    value: bool,
    label: impl Into<std::borrow::Cow<'a, str>>,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> EnzPreferencesRow<'a, Message> {
    enz_preferences_row(label)
        .switch(value, on_toggle)
        .label_min_width(100.0)
        .id_prefix("messages-preference")
}

fn bubble_preview(app: &App) -> Element<'_, Message> {
    use enzui_iced_widgets::chat_bubble::{ChatRole, enz_chat_bubble};
    let bubbles = column![
        enz_chat_bubble(text("messages-preview-received"), ChatRole::Assistant)
            .tokens(super::conversation::bubble_tokens(app))
            .into_element(),
        enz_chat_bubble(text("messages-preview-sent"), ChatRole::User)
            .tokens(super::conversation::bubble_tokens(app))
            .into_element(),
    ]
    .spacing(8);
    container(
        enz_surface(bubbles)
            .tone(SurfaceTone::Background)
            .fill_width()
            .padding(12.0)
            .radius(10.0),
    )
    .padding([4, 10])
    .into()
}

fn account_page(app: &App, id: AccountId) -> Element<'_, Message> {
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
        )
        .into_element(),
    ]
    .spacing(16);
    if account
        .capabilities
        .supports(messages_core::Capability::ReadReceipts)
    {
        body = body.push(
            switch_row(
                prefs.read_receipts,
                text("messages-send-read-receipts"),
                move |value| Message::Preference(Preference::AccountRead(id, value)),
            )
            .into_element(),
        );
    }
    if account
        .capabilities
        .supports(messages_core::Capability::Typing)
    {
        body = body.push(
            switch_row(
                prefs.typing_indicators,
                text("messages-share-typing"),
                move |value| Message::Preference(Preference::AccountTyping(id, value)),
            )
            .into_element(),
        );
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
    let mut colors = row![].spacing(8).align_y(iced::Alignment::Center);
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
            .size(24.0)
            .radius(12.0)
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
                    .size(13.0)
                    .tint(iced::Color::WHITE)
                    .into_element(),
            )
            .center(24.0),
            Message::ToggleBubblePicker(side),
        )
        .id(WidgetId::from(format!("messages-custom-bubble-{id}")))
        .width(24.0)
        .height(24.0)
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
                    radius: 12.0.into(),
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
    let swatches = colors.wrap();
    let mut row: Element<'_, Message> = if app.window_size.width >= WIDE_ROW_WINDOW {
        row![
            enz_text(label).size(TextSize::Body).width(Length::Fill),
            swatches
        ]
        .spacing(12)
        .align_y(iced::Alignment::Center)
        .into()
    } else {
        column![enz_text(label).size(TextSize::Body), swatches]
            .spacing(8)
            .into()
    };
    if app.bubble_picker_open == Some(side) {
        row = column![
            row,
            enz_color_picker(
                Hsva::from_color(super::conversation::bubble_fill(app, selected)),
                move |value| preference(value.to_hex()),
            )
            .label(custom_label)
            .id_prefix(format!("messages-bubble-picker-{id}"))
            .plane_height(130.0)
            .into_element(),
        ]
        .spacing(12)
        .into();
    }
    container(row).padding([8, 10]).width(Length::Fill).into()
}

//! Phone-only parts of the conversation list: the filter bottom bar, the account chips and the
//! "add an account" page that stands in for an empty list.

use super::*;
use crate::app::Filter;

/// Phone: the conversation filters as a labelled bottom bar (the desktop's icon dock reads as a
/// row of unlabeled circles)
pub(super) fn filter_items(app: &App) -> Vec<enzui_iced_widgets::phone::NavItem<Message>> {
    use enzui_iced_widgets::phone::NavItem;
    vec![
        NavItem::new(
            "message-circle",
            "All",
            app.filter == Filter::All,
            Message::Filter(Filter::All),
        ),
        NavItem::new(
            "mail",
            "Unread",
            app.filter == Filter::Unread,
            Message::Filter(Filter::Unread),
        ),
    ]
    .into_iter()
    // texts from numbers that aren't contacts, when the phone's texts are here
    .chain(app.connections.iter().any(|c| c.protocol.as_str() == messages_protocols::sms::PROTOCOL).then(|| {
        NavItem::new(
            "user-round-x",
            "Unknown",
            app.filter == Filter::Unknown,
            Message::Filter(Filter::Unknown),
        )
    }))
    .chain([
        NavItem::new(
            "archive",
            "Archived",
            app.filter == Filter::Archived,
            Message::Filter(Filter::Archived),
        ),
    ])
    .collect()
}

/// Phone: with more than one account, the accounts as one line of filter chips over the list
pub(super) fn account_chips(app: &App) -> Option<Element<'_, Message>> {
    if !enzui_iced_widgets::phone::is_phone() || app.store.accounts.len() < 2 {
        return None;
    }
    let mut chips = vec![(
        "All accounts".to_owned(),
        app.account_filter.is_none(),
        Message::AccountFilter(None),
    )];
    for account in &app.store.accounts {
        chips.push((
            account.label.clone(),
            app.account_filter == Some(account.id),
            Message::AccountFilter(Some(account.id)),
        ));
    }
    Some(
        container(enzui_iced_widgets::phone::enz_chip_row(chips))
            .padding([0.0, app.themes.theme().spacing.space3])
            .into(),
    )
}

/// A phone with no account connected (and no sample workspace): nothing to list yet
pub(super) fn no_accounts_yet(app: &App) -> bool {
    enzui_iced_widgets::phone::is_phone()
        && !app.demo
        && app.store.accounts.is_empty()
        && app.search.is_empty()
}

/// Phone: the list is the whole screen, so the "add an account" page the desktop shows in
/// the conversation pane stands in for the empty list
pub(super) fn no_accounts_page<'a>() -> Element<'a, Message> {
    container(
        enzui_iced_widgets::status_page::enz_status_page("Your conversations, together")
            .icon("messages-square")
            .description("Connect Signal, Matrix or WhatsApp to get started.")
            .primary_action(
                enzui_iced_core::Action::new(
                    "messages-connect-list",
                    Message::Open(Dialog::ConnectAccount),
                )
                .with_label("Add account"),
            )
            .into_element(),
    )
    .center(Length::Fill)
    .padding([0, 16])
    .into()
}

// ── The phone's texts in a conversation (SMS): the SIM it sends from, sending later, a scam
// warning ──

use crate::app::phone::TextsEvent;
use messages_core::Conversation;

/// Two SIMs: the one this conversation sends from (a tap switches)
pub(super) fn sim_chip<'a>(app: &'a App, room: &'a Conversation) -> Option<Element<'a, Message>> {
    if !app.is_sms_room(&room.key) {
        return None;
    }
    let label = app.sim_label(&room.key)?;
    Some(
        enz_button(label, Message::PhoneTexts(TextsEvent::CycleSim(room.key.clone())))
            .icon("smartphone")
            .kind(ButtonKind::Quiet)
            .size(ButtonSize::Sm)
            .id(WidgetId::new("messages-sms-sim"))
            .aria_label("SIM this conversation sends from")
            .into_element(),
    )
}

/// A phone's composer: the SIM as a small badge at the start of the text field (its slot
/// number; a tap switches), so the field keeps the row's width
pub(super) fn sim_badge<'a>(app: &'a App, room: &'a Conversation) -> Option<Element<'a, Message>> {
    if !app.is_sms_room(&room.key) {
        return None;
    }
    let label = app.sim_label(&room.key)?;
    let slot = app.sim_slot(&room.key)?;
    // a snug badge: the text beside it gets the width
    let mut tokens = ButtonSize::Xs.tokens();
    tokens.padding_x = 6.0;
    tokens.gap = 3.0;
    Some(
        enz_button(format!("{}", slot + 1), Message::PhoneTexts(TextsEvent::CycleSim(room.key.clone())))
            .icon("card-sim")
            .kind(ButtonKind::Quiet)
            .size_tokens(tokens)
            .id(WidgetId::new("messages-sms-sim"))
            .aria_label(format!("Sends from {label}. Switch SIM"))
            .into_element(),
    )
}

/// The clock beside Send: send the text later
pub(super) fn later_button<'a>(app: &'a App, room: &'a Conversation, enabled: bool) -> Option<Element<'a, Message>> {
    if !app.is_sms_room(&room.key) || app.editing.is_some() {
        return None;
    }
    Some(
        enz_toolbar_icon("clock", Message::PhoneTexts(TextsEvent::Picker(!app.phone_texts.picker)))
            .id(WidgetId::new("messages-sms-later"))
            .aria_label("Send later")
            .tooltip("Send later")
            .enabled(enabled)
            .into(),
    )
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// "today 20:00", "tomorrow 9:00", "Sat 9:00"
fn when(at_ms: i64) -> String {
    use chrono::{Datelike, TimeZone};
    let Some(at) = chrono::Local.timestamp_millis_opt(at_ms).single() else { return String::new() };
    let today = chrono::Local::now().date_naive();
    let time = at.format("%H:%M").to_string();
    match (at.date_naive() - today).num_days() {
        0 => format!("today {time}"),
        1 => format!("tomorrow {time}"),
        _ => format!("{} {time}", at.weekday()),
    }
}

/// Over the composer: the times to send later (when open) and this conversation's waiting texts
pub(super) fn later_panel<'a>(app: &'a App, room: &'a Conversation) -> Option<Element<'a, Message>> {
    if !app.is_sms_room(&room.key) {
        return None;
    }
    let waiting = app.later_for(&room.key);
    if !app.phone_texts.picker && waiting.is_empty() {
        return None;
    }
    let mut col = iced::widget::column![].spacing(6);
    for t in waiting {
        col = col.push(
            row![
                iced::widget::column![
                    enz_text(t.body.clone()).size(TextSize::Body).single_line_elided(),
                    enz_text(format!("Sends {}", when(t.at_ms))).size(TextSize::Caption).tone(TextTone::Muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                enz_button("Cancel", Message::PhoneTexts(TextsEvent::Cancel(t.id)))
                    .kind(ButtonKind::Quiet)
                    .size(ButtonSize::Sm)
                    .id(WidgetId::from(format!("messages-sms-later-cancel-{}", t.id))),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );
    }
    if app.phone_texts.picker {
        use chrono::{Local, TimeZone, Timelike};
        let now = Local::now();
        let midnight = now.date_naive().and_hms_opt(0, 0, 0).and_then(|d| Local.from_local_datetime(&d).single());
        let at = |days: i64, hour: i64| midnight.map(|m| m.timestamp_millis() + (days * 24 + hour) * 3_600_000);
        let mut opts: Vec<(String, i64)> = vec![("In an hour".into(), now_ms() + 3_600_000)];
        if now.hour() < 20 && let Some(t) = at(0, 20) {
            opts.push(("Tonight 20:00".into(), t));
        }
        if let Some(t) = at(1, 9) {
            opts.push(("Tomorrow 9:00".into(), t));
        }
        if let Some(t) = at(1, 13) {
            opts.push(("Tomorrow 13:00".into(), t));
        }
        let mut times = row![enz_text("Send").size(TextSize::Caption).tone(TextTone::Muted)].spacing(6).align_y(iced::Alignment::Center);
        for (i, (label, at)) in opts.into_iter().enumerate() {
            times = times.push(
                enz_button(label, Message::PhoneTexts(TextsEvent::Schedule(at)))
                    .kind(ButtonKind::Secondary)
                    .size(ButtonSize::Sm)
                    .id(WidgetId::from(format!("messages-sms-later-at-{i}"))),
            );
        }
        col = col.push(
            iced::widget::scrollable(times).direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new().width(0).scroller_width(0),
            )),
        );
    }
    Some(container(col).padding(iced::Padding::ZERO.left(12).right(8).top(6)).into())
}

/// Someone unknown whose texts look like a scam: say so, offer to block them
pub(super) fn scam_banner<'a>(app: &'a App, room: &'a Conversation) -> Option<Element<'a, Message>> {
    if !app.scam_warning(room) {
        return None;
    }
    Some(
        enzui_iced_widgets::banner::enz_banner("This may be a scam")
            .body("Texts like this ask you to tap a link, pay a fee or share a code. Don't, unless you're sure who sent it.")
            .tone(enzui_iced_widgets::banner::BannerTone::Danger)
            .icon("shield-alert")
            .dismissible(false)
            .action_text("Block this sender")
            .on_action(Message::PhoneTexts(TextsEvent::Block(room.key.room.clone())))
            .id_prefix(format!("messages-sms-scam-{}", room.key.room))
            .into_element(),
    )
}

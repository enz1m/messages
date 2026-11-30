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
        NavItem::new(
            "archive",
            "Archived",
            app.filter == Filter::Archived,
            Message::Filter(Filter::Archived),
        ),
    ]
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

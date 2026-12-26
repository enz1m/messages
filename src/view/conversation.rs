use enzui_iced_widgets::chat_bubble::{ChatBubbleTokens, ChatRole, enz_chat_bubble};
use enzui_iced_widgets::status_page::enz_status_page;
use enzui_iced_widgets::text_area::enz_text_area;
use iced::widget::column;
use messages_core::{Capability, ChatMessage, Conversation, Delivery, RoomKind};
use messages_protocols::MessageAction;

use super::*;

pub(super) fn pane<'a>(
    app: &'a App,
    compact: bool,
    geometry: &enzui_iced_widgets::app_shell::ShellGeometry,
) -> Element<'a, Message> {
    let Some(room) = app.current_room() else {
        return container(
            enz_status_page(text("messages-empty-title"))
                .icon("messages-square")
                .description(text("messages-empty-description"))
                .primary_action(
                    enzui_iced_core::Action::new(
                        "messages-connect",
                        Message::Open(Dialog::ConnectAccount),
                    )
                    .with_label(text("messages-connect-account")),
                )
                .into_element(),
        )
        .center(Length::Fill)
        .padding(iced::Padding::ZERO.top(geometry.content_inset[0]))
        .into();
    };
    if room.invited {
        let busy = app.invite_busy.contains(&room.key);
        let description = match room.invited_by.as_deref().filter(|s| !s.is_empty()) {
            Some(sender) => {
                let mut args = enzui_iced_core::localization::Arguments::new();
                args.set("sender", sender);
                l10n::text_with("messages-invite-description-by", &args)
            }
            None => text("messages-invite-description"),
        };
        return container(
            enz_status_page(&room.title)
                .icon("messages-square")
                .description(description)
                .primary_action(
                    enzui_iced_core::Action::new(
                        "messages-invite-accept",
                        Message::RespondInvite(room.key.clone(), true),
                    )
                    .with_label(text("messages-invite-accept"))
                    .with_enabled(!busy),
                )
                .secondary_action(
                    enzui_iced_core::Action::new(
                        "messages-invite-decline",
                        Message::RespondInvite(room.key.clone(), false),
                    )
                    .with_label(text("messages-invite-decline"))
                    .with_enabled(!busy),
                )
                .id_prefix("messages-room-invite")
                .into_element(),
        )
        .center(Length::Fill)
        .padding(iced::Padding::ZERO.top(geometry.content_inset[0]))
        .into();
    }
    let transcript = super::transcript::view(app, room, compact, geometry);
    let mut body = column![].height(Length::Fill).width(Length::Fill);
    let mut top_banner_placed = false;
    let side_padding = if compact { 16.0 } else { 24.0 };
    if app.demo {
        body = body.push(
            container(sample_workspace_banner()).padding(
                iced::Padding::ZERO
                    .top(if app.search_hit.is_some() {
                        8.0
                    } else {
                        geometry.content_inset[0] + 8.0
                    })
                    .left(side_padding)
                    .right(side_padding)
                    .bottom(8.0),
            ),
        );
        top_banner_placed = true;
    }
    if let Some(warning) = super::phone::scam_banner(app, room) {
        body = body.push(
            container(warning).padding(
                iced::Padding::ZERO
                    .top(if top_banner_placed { 0.0 } else { geometry.content_inset[0] + 8.0 })
                    .left(side_padding)
                    .right(side_padding)
                    .bottom(8.0),
            ),
        );
        top_banner_placed = true;
    }
    if app.locked_history(room) {
        let mut notice =
            enzui_iced_widgets::banner::enz_banner(text("messages-locked-history-title"))
                .body(text("messages-locked-history-body"))
                .icon("shield")
                .dismissible(false)
                .id_prefix(format!(
                    "messages-key-recovery-{}-{}",
                    room.key.account, room.key.room
                ));
        if app
            .adapters
            .get(&room.key.account)
            .is_some_and(|adapter| adapter.supports_encryption_recovery())
        {
            notice = notice
                .action_text(text("messages-restore-encryption-keys"))
                .on_action(Message::MatrixRecovery(room.key.account));
        } else {
            notice = notice.body(text("messages-locked-history-reconnect"));
        }
        body = body.push(
            container(notice.into_element()).padding(
                iced::Padding::ZERO
                    .top(if top_banner_placed {
                        0.0
                    } else if app.search_hit.is_some() {
                        8.0
                    } else {
                        geometry.content_inset[0] + 8.0
                    })
                    .left(side_padding)
                    .right(side_padding)
                    .bottom(8.0),
            ),
        );
    }
    let body = body.push(transcript);
    let body = if app.search_hit.is_some() {
        let hits = app.search_hits();
        let position = hits
            .iter()
            .position(|message| Some(&message.id) == app.search_hit.as_ref())
            .unwrap_or(0)
            + 1;
        column![
            row![
                hint({
                    let mut args = enzui_iced_core::localization::Arguments::new();
                    args.set("position", l10n::format_number(position));
                    args.set("total", l10n::format_number(hits.len()));
                    args.set("count", hits.len() as u64);
                    l10n::text_with("messages-search-match-count", &args)
                }),
                Space::new().width(Length::Fill),
                enz_toolbar_icon("chevron-up", Message::SearchStep(-1))
                    .id(WidgetId::new("messages-search-previous"))
                    .aria_label(text("messages-previous-match"))
                    .tooltip(""),
                enz_toolbar_icon("chevron-down", Message::SearchStep(1))
                    .id(WidgetId::new("messages-search-next"))
                    .aria_label(text("messages-next-match"))
                    .tooltip(""),
                enz_toolbar_icon("x", Message::Search(String::new()))
                    .id(WidgetId::new("messages-search-clear"))
                    .aria_label(text("messages-clear-search"))
                    .tooltip("")
            ]
            .spacing(6)
            .padding(
                iced::Padding::ZERO
                    .top(geometry.content_inset[0])
                    .left(20.0)
                    .right(20.0)
            )
            .align_y(iced::Alignment::Center),
            body
        ]
        .height(Length::Fill)
    } else {
        body
    };
    let key = room.key.clone();
    let composer = iced::widget::sensor(composer_dock(app, room, side_padding))
        .key(key.clone())
        .on_resize(move |size| Message::ComposerMeasured(key.clone(), size.height));
    let jump: Element<'_, Message> = if app
        .scroll_positions
        .get(&room.key)
        .is_some_and(crate::app::history::Position::is_away_from_bottom)
    {
        iced::widget::float(
            container(
                enz_button("", Message::JumpToBottom(room.key.clone()))
                    .icon("arrow-down")
                    .icon_position(enzui_iced_widgets::button::ButtonIconPosition::Only)
                    .kind(ButtonKind::Secondary)
                    .size_tokens(enzui_iced_widgets::tokens::ButtonSizeTokens {
                        height: 40.0,
                        padding_x: 11.0,
                        icon_size: 18.0,
                        radius: 20.0,
                        ..ButtonSize::Sm.tokens()
                    })
                    .material(enzui_iced_theme::MaterialStyle::FlatFrosted)
                    .id(WidgetId::new("messages-jump-latest"))
                    .aria_label(text("messages-jump-latest"))
                    .tooltip("")
                    .into_element(),
            )
            .align_right(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(
                iced::Padding::ZERO
                    .right(24)
                    .bottom(app.composer_height + 8.0),
            ),
        )
        .into()
    } else {
        Space::new().into()
    };
    iced::widget::stack![
        body,
        jump,
        iced::widget::float(container(composer).align_bottom(Length::Fill)),
    ]
    .into()
}

/// The chosen message size, at the desktop text size.
fn message_text_size(app: &App) -> f32 {
    enzui_iced_theme::text_scale::effective().apply_px(f32::from(app.preferences.text_size))
}

pub(super) fn bubble<'a>(
    app: &'a App,
    room: &'a Conversation,
    message: &'a ChatMessage,
    show_stamp: bool,
) -> Element<'a, Message> {
    let role = if message.own {
        ChatRole::User
    } else {
        ChatRole::Assistant
    };
    let deleted_body;
    let body = if message.deleted {
        deleted_body = text("messages-message-deleted");
        deleted_body.as_str()
    } else {
        &message.body
    };
    let mut stamp = l10n::format_time(message.timestamp);
    if message.edited {
        stamp.push_str(" · ");
        stamp.push_str(&text("messages-edited"));
    }
    if message.own
        && let Some(delivery) =
            l10n::delivery_label(&message.delivery, room.kind == RoomKind::Group)
    {
        stamp.push_str(" · ");
        stamp.push_str(&delivery);
    }
    let mut footer = row![if app.search_hit.as_ref() == Some(&message.id) {
        enz_text(format!("{stamp} · {}", text("messages-search-match")))
            .size(TextSize::Caption)
            .tone(TextTone::Accent)
            .into_element()
    } else {
        hint(stamp)
    }]
    .spacing(6)
    .align_y(iced::Alignment::Center);
    let again = match message.delivery {
        Delivery::Failed(_) => Some("messages-retry"),
        Delivery::Uncertain => Some("messages-send-again"),
        _ => None,
    };
    if let (Some(transaction), Some(label)) = (message.transaction, again) {
        footer = footer.push(
            enz_button(text(label), Message::Retry(transaction))
                .id(WidgetId::from(format!(
                    "messages-retry-{}-{}-{transaction}",
                    room.key.account, room.key.room
                )))
                .size(ButtonSize::Sm)
                .kind(ButtonKind::Quiet),
        );
    }
    let text_scale = enzui_iced_theme::text_scale::effective();
    let reaction_height = text_scale.apply_px(22.0);
    let reaction_radius = enzui_iced_theme::text_defaults::shape_radius(|s| s.button);
    let reaction_backing = app.themes.theme().palette.background;
    let mut reactions = row![].spacing(4);
    for reaction in &message.reactions {
        let button = enz_button(
            format!("{} {}", reaction.emoji, l10n::format_number(reaction.count)),
            Message::Action(
                room.key.clone(),
                MessageAction::React {
                    message: message.clone(),
                    emoji: reaction.emoji.clone(),
                    remove: reaction.own,
                },
            ),
        )
        .id(WidgetId::from(format!(
            "messages-reaction-{}-{}-{}-{}",
            room.key.account, room.key.room, message.id, reaction.emoji
        )))
        .kind(ButtonKind::Secondary)
        .size_tokens(enzui_iced_widgets::tokens::ButtonSizeTokens {
            height: reaction_height,
            padding_x: text_scale.apply_px(7.0),
            text_size: text_scale.apply_px(12.0),
            radius: reaction_radius,
            ..ButtonSize::Sm.tokens()
        })
        .enabled(
            app.store
                .capabilities(&room.key)
                .supports(Capability::React),
        );
        // The button's fill is translucent, and it overlaps the bubble.
        reactions = reactions.push(container(button).style(move |_| container::Style {
            background: Some(reaction_backing.into()),
            border: iced::border::rounded(reaction_radius),
            ..Default::default()
        }));
    }
    let bubble = enz_chat_bubble(body, role)
        .tokens(ChatBubbleTokens {
            footnote_gap: 3.0,
            // Reactions cover the bubble's lower padding.
            reaction_overhang: reaction_height - 8.0,
            ..bubble_tokens(app)
        })
        .author(message.sender_name.as_str())
        .show_author(!message.own && room.kind != RoomKind::Direct)
        .message_id(format!(
            "{}:{}:{}",
            room.key.account, room.key.room, message.id
        ))
        .typography(app.themes.theme().typography)
        .max_width(
            if message
                .attachments
                .iter()
                .any(|file| file.mime.starts_with("image/"))
            {
                360.0
            } else {
                530.0
            },
        );
    let bubble = if show_stamp
        || message.edited
        || !message.reactions.is_empty()
        || matches!(
            message.delivery,
            Delivery::Failed(_) | Delivery::Queued | Delivery::Sending | Delivery::Uncertain
        ) {
        bubble.footnote(footer)
    } else {
        bubble
    };
    let body_ink = bubble.resolved_body_ink(&app.themes.theme().palette);
    let mut attachment_tokens = enzui_iced_widgets::toolbar_icon::ToolbarIconTokens::from_palette(
        &app.themes.theme().palette,
    );
    attachment_tokens.icon_color = body_ink;
    attachment_tokens.hover_color = body_ink;
    attachment_tokens.pressed_color = body_ink;
    attachment_tokens.disabled_color = body_ink;
    if message.own {
        attachment_tokens.hover_background = iced::Color {
            a: app.themes.theme().palette.overlay_hover().a,
            ..body_ink
        };
        attachment_tokens.pressed_background = iced::Color {
            a: app.themes.theme().palette.overlay_pressed().a,
            ..body_ink
        };
        attachment_tokens.focus_ring = body_ink;
    }
    let quote_radius = enzui_iced_theme::text_defaults::shape_radius(|s| s.row);
    let quote_overlay = iced::Color {
        a: app.themes.theme().palette.overlay_hover().a,
        ..body_ink
    };
    let content: Element<'_, Message> = if let Some(original) = message
        .reply_to
        .as_ref()
        .and_then(|id| room.messages.iter().find(|item| &item.id == id))
    {
        column![
            container(
                column![
                    enz_text(&original.sender_name)
                        .color(body_ink)
                        .size(TextSize::Caption)
                        .weight_rung(enzui_iced_theme::WeightRung::Semibold),
                    enz_text(if original.deleted {
                        text("messages-message-deleted")
                    } else {
                        original.body.clone()
                    })
                    .color(body_ink)
                    .size(TextSize::Caption)
                    .single_line_elided(),
                ]
                .spacing(3)
            )
            .padding(8)
            .style(move |_| container::Style {
                background: Some(quote_overlay.into()),
                border: iced::Border {
                    radius: quote_radius.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
            enz_text(body)
                .color(body_ink)
                .size_px(message_text_size(app)),
        ]
        .spacing(8)
        .into()
    } else {
        enz_text(body)
            .color(body_ink)
            .size_px(message_text_size(app))
            .into_element()
    };
    let content = if !app.selected_messages.is_empty() {
        content
    } else {
        enzui_iced_widgets::selection_scope::enz_selection_scope(content)
            .id(iced::advanced::widget::Id::from(format!(
                "message-text-{}-{}-{}",
                room.key.account, room.key.room, message.id
            )))
            .document_key((&room.key, &message.id, body))
            .label(text("messages-message-text"))
            .on_copy(Message::Copy)
            .into_element()
    };
    let content: Element<'_, Message> = if !message.deleted && !message.attachments.is_empty() {
        let mut body = if message.body.trim().is_empty() {
            column![]
        } else {
            column![content]
        }
        .spacing(8);
        for attachment in &message.attachments {
            if attachment.mime.starts_with("image/") {
                let preview: Element<'_, Message> =
                    if let Some(asset) = app.image_preview(&room.key, &attachment.id) {
                        enzui_iced_widgets::image::enz_image_handle(asset.handle.clone())
                            .fit(enzui_iced_widgets::image::EnzImageFit::Contain)
                            .hug_picture()
                            .radius(enzui_iced_theme::text_defaults::shape_radius(|s| s.media))
                            .alt_text(&attachment.name)
                            .width(Length::Fill)
                            .height(Length::Fixed(200.0))
                            .into_element()
                    } else {
                        container(
                            enzui_iced_widgets::icon::enz_icon("image")
                                .size(32.0)
                                .tint(body_ink)
                                .into_element(),
                        )
                        .center_x(Length::Fill)
                        .center_y(Length::Fixed(200.0))
                        .into()
                    };
                let preview_key = crate::app::previews::PreviewKey {
                    room: room.key.clone(),
                    id: attachment.id.clone(),
                };
                let shown = preview_key.clone();
                let preview = iced::widget::sensor(preview)
                    .key((
                        app.sessions.get(&room.key.account).copied(),
                        preview_key.clone(),
                    ))
                    .anticipate(160.0)
                    .on_show(move |_| Message::PreviewVisible(shown.clone()))
                    .on_hide(Message::PreviewHidden(preview_key));
                body = body.push(
                    enzui_iced_widgets::pressable::enz_pressable(
                        preview.into(),
                        Message::OpenAttachment(
                            room.key.clone(),
                            message.id.clone(),
                            attachment.id.clone(),
                        ),
                    )
                    .id(WidgetId::from(format!(
                        "messages-preview-{}-{}-{}-{}",
                        room.key.account, room.key.room, message.id, attachment.id
                    )))
                    .tokens(enzui_iced_widgets::pressable::PressableTokens {
                        card_bg: iced::Color::TRANSPARENT,
                        card_border: iced::Color::TRANSPARENT,
                        focus_ring: body_ink,
                        ..enzui_iced_widgets::pressable::PressableTokens::from_palette(
                            &app.themes.theme().palette,
                        )
                    })
                    .border_width(0.0)
                    .radius(enzui_iced_theme::text_defaults::shape_radius(|s| s.media))
                    .width(Length::Fill)
                    .aria_label({
                        let mut args = enzui_iced_core::localization::Arguments::new();
                        args.set("name", attachment.name.as_str());
                        l10n::text_with("messages-open-preview", &args)
                    })
                    .into_element(),
                );
            }
            body = body.push(
                row![
                    super::shared::themed_file_icon(&attachment.name, &attachment.mime)
                        .unwrap_or_else(|| {
                            enzui_iced_widgets::icon::enz_icon(
                                if attachment.mime.starts_with("image/") {
                                    "image"
                                } else if attachment.mime.starts_with("video/") {
                                    "film"
                                } else if attachment.mime.starts_with("audio/") {
                                    "music"
                                } else {
                                    "file"
                                },
                            )
                            .size(20.0)
                            .tint(body_ink)
                            .into_element()
                        }),
                    enz_text(&attachment.name)
                        .color(body_ink)
                        .size(TextSize::Body)
                        .single_line_elided()
                        .width(Length::Fill),
                    enz_text(
                        if app.attachment_busy(&room.key, &message.id, &attachment.id) {
                            text("messages-loading")
                        } else {
                            l10n::format_file_size(attachment.bytes)
                        }
                    )
                    .size(TextSize::Caption)
                    .color(body_ink),
                    enz_toolbar_icon(
                        "external-link",
                        Message::OpenAttachment(
                            room.key.clone(),
                            message.id.clone(),
                            attachment.id.clone()
                        )
                    )
                    .id(WidgetId::from(format!(
                        "messages-open-file-{}-{}-{}-{}",
                        room.key.account, room.key.room, message.id, attachment.id
                    )))
                    .tokens(attachment_tokens)
                    .aria_label({
                        let mut args = enzui_iced_core::localization::Arguments::new();
                        args.set("name", attachment.name.as_str());
                        l10n::text_with("messages-open-file-named", &args)
                    })
                    .tooltip(text("messages-open-file"))
                    .enabled(
                        (attachment.id.starts_with("local:")
                            || app.adapters.contains_key(&room.key.account))
                            && !app.attachment_busy(&room.key, &message.id, &attachment.id)
                    ),
                    enz_toolbar_icon(
                        "download",
                        Message::SaveAttachment(
                            room.key.clone(),
                            message.id.clone(),
                            attachment.id.clone()
                        )
                    )
                    .id(WidgetId::from(format!(
                        "messages-save-file-{}-{}-{}-{}",
                        room.key.account, room.key.room, message.id, attachment.id
                    )))
                    .tokens(attachment_tokens)
                    .aria_label({
                        let mut args = enzui_iced_core::localization::Arguments::new();
                        args.set("name", attachment.name.as_str());
                        l10n::text_with("messages-save-file-named", &args)
                    })
                    .tooltip(text("messages-save-file"))
                    .enabled(
                        (attachment.id.starts_with("local:")
                            || app.adapters.contains_key(&room.key.account))
                            && !app.attachment_busy(&room.key, &message.id, &attachment.id)
                    ),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center),
            );
        }
        body.into()
    } else {
        content
    };
    let content = super::picker::anchored(
        app,
        content,
        crate::app::Popup::Reaction(room.key.clone(), message.id.clone()),
        if message.own {
            enzui_iced_core::placement::Alignment::Start
        } else {
            enzui_iced_core::placement::Alignment::End
        },
    );
    let bubble = bubble.custom_body(content, body.to_owned());
    let bubble = if message.reactions.is_empty() {
        bubble
    } else {
        bubble.reactions(reactions)
    };
    let bubble: Element<'_, Message> = if app.selected_messages.is_empty() {
        bubble.into_element()
    } else {
        enzui_iced_widgets::pressable::enz_pressable(
            row![
                enzui_iced_widgets::icon::enz_icon(
                    if app.selected_messages.contains(&message.id) {
                        "circle-check"
                    } else {
                        "circle"
                    }
                )
                .size(18.0)
                .into_element(),
                bubble.into_element()
            ]
            .spacing(10)
            .align_y(iced::Alignment::Center)
            .into(),
            Message::SelectChatItem(room.key.clone(), message.id.clone()),
        )
        .id(WidgetId::from(format!(
            "messages-select-{}-{}-{}",
            room.key.account, room.key.room, message.id
        )))
        .tokens(enzui_iced_widgets::pressable::PressableTokens {
            card_bg: iced::Color::TRANSPARENT,
            card_border: iced::Color::TRANSPARENT,
            ..enzui_iced_widgets::pressable::PressableTokens::from_palette(
                &app.themes.theme().palette,
            )
        })
        .border_width(0.0)
        .width(Length::Fill)
        .aria_label(text("messages-select-message"))
        .into_element()
    };
    let key = room.key.clone();
    let id = message.id.clone();
    enzui_iced_widgets::context_target::enz_context_target(bubble, move |point| {
        Message::Context(
            crate::app::ContextTarget::Message(key.clone(), id.clone()),
            point,
        )
    })
    .height(Length::Shrink)
    .enabled(!message.deleted)
    .id(iced::advanced::widget::Id::from(format!(
        "messages-action-{}",
        message.id
    )))
    .into_element()
}

fn composer_dock<'a>(
    app: &'a App,
    room: &'a Conversation,
    side_padding: f32,
) -> Element<'a, Message> {
    let mut names: Vec<_> = app
        .typing
        .iter()
        .filter(|((key, _), (_, time))| key == &room.key && time.elapsed().as_secs() < 8)
        .map(|(_, (name, _))| name.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    let mut dock = column![].width(Length::Fill);
    if !names.is_empty() {
        let status =
            enzui_iced_widgets::progress_text::enz_progress_text(l10n::typing_label(&names))
                .size(TextSize::Headline)
                .backdrop(app.themes.theme().palette.surface_elevated)
                .into_element();
        let status = enzui_iced_widgets::surface::enz_surface(status)
            .fill(app.themes.theme().palette.surface_elevated)
            .border_width(0.0)
            .padding([4, 10])
            .radius(999.0)
            .into_element();
        dock = dock.push(container(status).padding(iced::Padding::ZERO.left(28).right(28).top(8)));
    }
    // Match the transcript's reading column to align messages and the composer.
    dock.push(
        container(enzui_iced_widgets::max_width::max_width(
            composer(app, room, side_padding),
            TRANSCRIPT_COLUMN + 2.0 * side_padding,
        ))
        .center_x(Length::Fill),
    )
    .into()
}

/// The transcript's reading width (see `transcript.rs`).
const TRANSCRIPT_COLUMN: f32 = 760.0;

fn composer<'a>(app: &'a App, room: &'a Conversation, side_padding: f32) -> Element<'a, Message> {
    if !app.selected_messages.is_empty() {
        return container(
            enzui_iced_widgets::glass::enz_glass(
                row![
                    enz_text(l10n::selected_count_label(app.selected_messages.len()))
                        .weight_rung(enzui_iced_theme::WeightRung::Semibold),
                    Space::new().width(Length::Fill),
                    enz_button(text("messages-copy"), Message::CopySelected)
                        .id(WidgetId::new("messages-copy-selection"))
                        .kind(ButtonKind::Quiet)
                        .icon("copy")
                        .size(ButtonSize::Sm),
                    enz_toolbar_icon("x", Message::ClearMessageSelection)
                        .id(WidgetId::new("messages-finish-selection"))
                        .aria_label(text("messages-finish-selection"))
                        .tooltip("")
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .padding(10),
            )
            .radius(enzui_iced_theme::text_defaults::shape_radius(|s| s.card))
            .into_element(),
        )
        .padding([12.0, side_padding])
        .width(Length::Fill)
        .into();
    }
    let capabilities = app.store.capabilities(&room.key);
    if !capabilities.supports(Capability::SendText) {
        return container(hint(
            capabilities
                .get(Capability::SendText)
                .reason()
                .map(str::to_owned)
                .unwrap_or_else(|| text("messages-cannot-send-here")),
        ))
        .padding([20.0, side_padding])
        .width(Length::Fill)
        .into();
    }
    let emoji = super::picker::anchored(
        app,
        enz_toolbar_icon("smile", Message::TogglePopup(crate::app::Popup::Emoji))
            .id(iced::advanced::widget::Id::new("messages-emoji"))
            .aria_label(text("messages-insert-emoji"))
            .tooltip(""),
        crate::app::Popup::Emoji,
        enzui_iced_core::placement::Alignment::Start,
    );
    let attachment_enabled = capabilities.get(Capability::AttachFiles).is_available()
        && app.editing.is_none()
        && !app.file_busy.contains(&room.key)
        && !app.loading
        && !app.persistence_blocked;
    let attachment = enz_toolbar_icon("paperclip", Message::AttachFiles)
        .id(WidgetId::new("messages-attach"))
        .aria_label(text("messages-attach-a-file"))
        .tooltip(
            capabilities
                .get(Capability::AttachFiles)
                .reason()
                .map(str::to_owned)
                .unwrap_or_default(),
        )
        .enabled(attachment_enabled);
    let attachment = iced::widget::mouse_area(attachment).interaction(if attachment_enabled {
        iced::mouse::Interaction::Pointer
    } else {
        iced::mouse::Interaction::Idle
    });
    let send_enabled = (!app.editor.text().trim().is_empty() || !room.draft_attachments.is_empty())
        && !app.loading
        && !app.persistence_blocked
        && !app.file_busy.contains(&room.key);
    let composer = enz_text_area(&app.editor, Message::Editor)
        .placeholder(text("messages-write-message"))
        .aria_label(text("messages-message-text"))
        .id(iced::advanced::widget::Id::new("messages-composer"))
        .auto_grow(1, 7)
        .read_only(app.loading || app.persistence_blocked || app.stopping())
        .radius(enzui_iced_theme::text_defaults::shape_radius(|s| s.field))
        .font_from_theme(app.themes.theme())
        .on_submit(Message::Send)
        .variant(enzui_iced_widgets::text_area::TextAreaVariant::Plain);
    let send = iced::widget::mouse_area(
        enz_toolbar_icon(
            if app.editing.is_some() {
                "check"
            } else {
                "send"
            },
            Message::Send,
        )
        .id(WidgetId::new("messages-send"))
        .aria_label(text(if app.editing.is_some() {
            "messages-save-edit"
        } else {
            "messages-send-message"
        }))
        .tooltip("")
        .variant(if send_enabled {
            enzui_iced_widgets::toolbar_icon::ToolbarIconVariant::Primary
        } else {
            enzui_iced_widgets::toolbar_icon::ToolbarIconVariant::Standard
        })
        .enabled(send_enabled),
    )
    .interaction(if send_enabled {
        iced::mouse::Interaction::Pointer
    } else {
        iced::mouse::Interaction::Idle
    });
    // A narrow window (a phone) gets one slim row - emoji, attach, the field,
    // send - like every phone messenger: the wide layout's tool row under the
    // field would double the bar's height and leave the send button floating apart
    // from the text it sends.
    let compact = app.window_size.width < 760.0;
    let attach = capabilities
        .supports(Capability::AttachFiles)
        .then_some(Element::from(attachment));
    let (composer, actions): (Element<'_, Message>, Option<Element<'_, Message>>) = if compact {
        // the SIM and "send later" sit inside the field, so the text gets the row's width
        let inner = row![]
            .extend(super::phone::sim_badge(app, room))
            .push(container(composer.into_element()).width(Length::Fill))
            .extend(super::phone::later_button(app, room, send_enabled))
            .spacing(2)
            .align_y(iced::Alignment::Center);
        let field = enzui_iced_widgets::surface::enz_surface(inner)
            .fill_resolved(|theme| theme.palette().background.weak.color)
            .border_width(0.0)
            .padding([2, 4])
            .radius(22.0)
            .width(Length::Fill)
            .into_element();
        (
            row![emoji]
                .extend(attach)
                .push(field)
                .push(send)
                .spacing(2)
                .align_y(iced::Alignment::Center)
                .into(),
            None,
        )
    } else {
        (
            composer.into_element(),
            Some(
                row![emoji]
                    .extend(attach)
                    .extend(super::phone::sim_chip(app, room))
                    .push(Space::new().width(Length::Fill))
                    .extend(super::phone::later_button(app, room, send_enabled))
                    .push(send)
                    .spacing(4)
                    .align_y(iced::Alignment::Center)
                    .into(),
            ),
        )
    };
    let mut draft = column![].spacing(4);
    for file in &room.draft_attachments {
        let attachment = row![
            if let Some(asset) = app.image_preview(&room.key, &format!("local:{}", file.id)) {
                enzui_iced_widgets::image::enz_image_handle(asset.handle.clone())
                    .fit(enzui_iced_widgets::image::EnzImageFit::Cover)
                    .radius(enzui_iced_theme::text_defaults::shape_radius(|s| s.media))
                    .alt_text(&file.name)
                    .width(Length::Fixed(48.0))
                    .height(Length::Fixed(48.0))
                    .into_element()
            } else if let Some(art) = super::shared::themed_file_icon(&file.name, &file.mime) {
                art
            } else {
                enzui_iced_widgets::icon::enz_icon(if file.mime.starts_with("image/") {
                    "image"
                } else {
                    "file"
                })
                .size(if file.mime.starts_with("image/") {
                    28.0
                } else {
                    16.0
                })
                .into_element()
            },
            enz_text(&file.name)
                .size(TextSize::Caption)
                .single_line_elided()
                .width(Length::Fill),
            enz_text(l10n::format_file_size(file.bytes))
                .size(TextSize::Caption)
                .tone(TextTone::Muted),
            enz_toolbar_icon("x", Message::RemoveAttachment(file.id))
                .id(WidgetId::from(format!("messages-remove-file-{}", file.id)))
                .aria_label({
                    let mut args = enzui_iced_core::localization::Arguments::new();
                    args.set("name", file.name.as_str());
                    l10n::text_with("messages-remove-file-named", &args)
                })
                .tooltip("")
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        draft = draft.push(
            enzui_iced_widgets::file_drag::enz_file_drag_source(attachment, [file.path.clone()])
                .temporary_files(true)
                .key((&room.key, file.id))
                .allows_captured_press(true),
        );
    }
    if app.file_busy.contains(&room.key) {
        draft = draft.push(hint(text("messages-preparing-attachments")));
    }
    let mut contents = column![].spacing(4);
    if !room.draft_attachments.is_empty() || app.file_busy.contains(&room.key) {
        contents =
            contents.push(container(draft).padding(iced::Padding::ZERO.left(12).right(8).top(8)));
    }
    let contents = match super::phone::later_panel(app, room) {
        Some(panel) => contents.push(panel),
        None => contents,
    };
    let contents = contents.push(composer);
    let contents = match actions {
        Some(actions) => contents
            .push(container(actions).padding(iced::Padding::ZERO.left(8).right(8).bottom(6))),
        None => contents,
    };
    let composer = container(contents).width(Length::Fill);
    let context = if let Some(editing) = &app.editing {
        let mut args = enzui_iced_core::localization::Arguments::new();
        args.set("body", editing.body.as_str());
        Some(l10n::text_with("messages-editing-preview", &args))
    } else {
        room.reply_to
            .as_ref()
            .and_then(|id| room.messages.iter().find(|message| &message.id == id))
            .map(|message| {
                let mut args = enzui_iced_core::localization::Arguments::new();
                args.set("sender", message.sender_name.as_str());
                args.set("body", message.body.as_str());
                l10n::text_with("messages-replying-preview", &args)
            })
    };
    let mut content = column![].spacing(8);
    if let Some(context) = context {
        content = content.push(
            row![
                enz_text(context)
                    .size(TextSize::Caption)
                    .single_line_elided()
                    .width(Length::Fill),
                enz_toolbar_icon("x", Message::CancelReply)
                    .id(WidgetId::new("messages-cancel-reply"))
                    .aria_label(text("messages-cancel-reply-or-edit"))
                    .tooltip("")
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center),
        );
    }
    content = content.push(
        iced::widget::mouse_area(if compact {
            Element::from(composer)
        } else {
            composer_surface(
                composer.into(),
                enzui_iced_theme::text_defaults::shape_radius(|s| s.card),
                Length::Fill,
            )
        })
        .on_press(Message::FocusComposer)
        .on_scroll(|_| Message::ComposerScrollBoundary)
        .interaction(iced::mouse::Interaction::Idle),
    );
    let session = app.session(room.key.account);
    let room = room.key.clone();
    let drop_key = (session, room.clone());
    enzui_iced_widgets::file_drop::enz_file_drop_target_with_receipt(
        container(content)
            .padding(if compact { [6.0, 8.0] } else { [12.0, side_padding] })
            .width(Length::Fill),
        move |drop| Message::FilesDropped(session, room.clone(), drop),
    )
    .copy_only(true)
    .enabled(attachment_enabled)
    .key(drop_key)
    .into()
}

pub(super) fn bubble_fill(app: &App, name: &str) -> iced::Color {
    match name {
        "System surface" => app.themes.theme().palette.surface_alt,
        "Ocean" => iced::Color::from_rgb8(21, 104, 163),
        "Forest" => iced::Color::from_rgb8(31, 112, 76),
        "Plum" => iced::Color::from_rgb8(115, 67, 149),
        "Neutral" => iced::Color::from_rgb8(78, 83, 93),
        custom if custom.starts_with('#') && custom.len() == 7 => {
            u32::from_str_radix(&custom[1..], 16)
                .ok()
                .map(|rgb| iced::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
                .unwrap_or(app.themes.theme().palette.accent)
        }
        _ => app.themes.theme().palette.accent,
    }
}

pub(super) fn bubble_tokens(app: &App) -> ChatBubbleTokens {
    let palette = &app.themes.theme().palette;
    let fill = super::bubble_contrast::selection_distinct(
        bubble_fill(app, &app.preferences.bubble_color),
        palette.accent,
    );
    let pair = palette.filled_color(fill);
    let received = if app.preferences.received_bubble_color == "System surface" {
        (palette.surface_alt, palette.text)
    } else {
        let pair = palette.filled_color(bubble_fill(app, &app.preferences.received_bubble_color));
        (pair.color, pair.text)
    };
    ChatBubbleTokens {
        user_background: pair.color,
        user_foreground: pair.text,
        assistant_background: received.0,
        assistant_foreground: received.1,
        bubble_padding_y: 7.0,
        bubble_min_height: 32.0,
        bubble_radius: app.preferences.bubble_radius,
        body_size: message_text_size(app),
        shadow_color: iced::Color::TRANSPARENT,
        shadow_blur: 0.0,
        shadow_offset_y: 0.0,
        ..ChatBubbleTokens::from_palette(palette)
    }
}

fn composer_surface(
    content: Element<'_, Message>,
    radius: f32,
    width: Length,
) -> Element<'_, Message> {
    enzui_iced_widgets::surface::enz_surface(content)
        .fill_resolved(|theme| theme.palette().background.weak.color)
        .material(enzui_iced_theme::MaterialStyle::FlatFrosted)
        .material_ink(enzui_iced_theme::MaterialInk::Protected)
        .material_tint_opacity(0.72)
        .padding(8)
        .width(width)
        .border_width(0.0)
        .radius(radius)
        .elevation(0)
        .into_element()
}

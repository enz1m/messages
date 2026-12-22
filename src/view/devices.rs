use super::*;
use crate::app::devices::{Event, Kind};
use enzui_iced_widgets::{preferences_row::enz_preferences_row, row_card::enz_row_card};
use iced::widget::column;

pub(super) fn view(app: &App) -> Element<'_, Message> {
    let state = &app.devices;
    let mut rows = Vec::new();
    for (label_key, icon, empty_key, kind, list, selected) in [
        (
            "messages-microphone",
            "mic",
            "messages-no-microphone",
            Kind::Microphone,
            &state.list.microphones,
            &state.selection.microphone,
        ),
        (
            "messages-speaker",
            "volume-2",
            "messages-no-speaker",
            Kind::Speaker,
            &state.list.speakers,
            &state.selection.speaker,
        ),
        (
            "messages-camera",
            "camera",
            "messages-no-camera",
            Kind::Camera,
            &state.list.cameras,
            &state.selection.camera,
        ),
    ] {
        if list.is_empty() {
            rows.push((
                label_key,
                enz_preferences_row(text(label_key))
                    .subtitle(text(empty_key))
                    .icon(icon)
                    .enabled(false)
                    .into_element(),
            ));
            continue;
        }
        let current = list
            .iter()
            .find(|d| &d.id == selected)
            .map(|d| d.name.clone());
        rows.push((
            label_key,
            super::settings::choice_row(
                label_key,
                icon,
                list.iter().map(|d| d.name.clone()).collect(),
                current,
                move |index| {
                    let id = list.get(index).map(|d| d.id.clone()).unwrap_or_default();
                    Message::Devices(Event::Select(kind, id))
                },
            ),
        ));
    }
    rows.push((
        "messages-camera-preview",
        enz_preferences_row(text("messages-camera-preview"))
            .icon("eye")
            .switch(state.camera_on, |on| Message::Devices(Event::Camera(on)))
            .enabled(
                !state.list.cameras.is_empty()
                    && state.list.capture_available
                    && (!state.busy || state.camera_on),
            )
            .id_prefix("messages-camera-preview")
            .into_element(),
    ));
    let mut body =
        column![column![enz_row_card(rows), hint(text("messages-devices-intro"))].spacing(8)]
            .spacing(16);
    if let Some(frame) = &state.frame {
        body = body.push(
            enzui_iced_widgets::image::enz_image_handle(frame.clone())
                .fit(enzui_iced_widgets::image::EnzImageFit::Contain)
                .alt_text(text("messages-live-camera-preview"))
                .width(Length::Fill)
                .height(Length::Fixed(180.0))
                .into_element(),
        );
    }
    let buttons = row![
        enz_button(
            text(if state.recording {
                "messages-recording"
            } else {
                "messages-record-5s"
            }),
            Message::Devices(Event::Record)
        )
        .id(WidgetId::new("messages-devices-record"))
        .icon("mic")
        .kind(ButtonKind::Secondary)
        .enabled(
            !state.busy
                && !state.camera_on
                && !state.list.microphones.is_empty()
                && state.list.capture_available
        ),
        enz_button(
            text("messages-play-recording"),
            Message::Devices(Event::Play)
        )
        .id(WidgetId::new("messages-devices-play"))
        .icon("play")
        .kind(ButtonKind::Secondary)
        .enabled(!state.busy && state.recording_bytes.is_some()),
        enz_toolbar_icon("refresh-cw", Message::Devices(Event::Refresh))
            .id(WidgetId::new("messages-devices-refresh"))
            .aria_label(text("messages-refresh-devices"))
            .tooltip(text("messages-refresh-devices"))
            .enabled(!state.busy && !state.camera_on),
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center)
    .wrap();
    body.push(column![buttons, hint(&state.status)].spacing(8))
        .into()
}

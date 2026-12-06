use std::sync::LazyLock;

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use enzui_iced_core::civil_date::Date;
use enzui_iced_core::localization::{
    Arguments, Catalog, CatalogBuilder, DateStyle, Decimal, LocaleCategory, Localizer,
    category_locale_from_env, preferred_locales,
};
use enzui_iced_core::time_of_day::TimeOfDay;
use messages_core::{ConnectionState, Conversation, Delivery, Encryption};
use messages_protocols::calls::CallPhase;

const BUNDLED: [(&str, &str); 11] = [
    ("en-US", include_str!("../../assets/locales/en-US.ftl")),
    ("ar", include_str!("../../assets/locales/ar.ftl")),
    ("de", include_str!("../../assets/locales/de.ftl")),
    ("es", include_str!("../../assets/locales/es.ftl")),
    ("fr", include_str!("../../assets/locales/fr.ftl")),
    ("hu", include_str!("../../assets/locales/hu.ftl")),
    ("it", include_str!("../../assets/locales/it.ftl")),
    ("nl", include_str!("../../assets/locales/nl.ftl")),
    ("pl", include_str!("../../assets/locales/pl.ftl")),
    ("pt-BR", include_str!("../../assets/locales/pt-BR.ftl")),
    ("sv", include_str!("../../assets/locales/sv.ftl")),
];

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut catalog = CatalogBuilder::new();
    for (locale, resource) in BUNDLED {
        catalog
            .add_resource(locale, resource)
            .expect("valid bundled Messages catalog");
    }
    catalog.build()
});

pub fn localizer() -> Localizer {
    let localizer = Localizer::new(
        CATALOG.clone(),
        preferred_locales(),
        "en-US".parse().expect("valid fallback locale"),
    );
    for category in LocaleCategory::ALL {
        let locale = category_locale_from_env(category, |key| std::env::var(key).ok());
        let _ = localizer.set_category_locale(category, locale);
    }
    localizer
}

#[cfg(test)]
pub fn for_locale(tag: &str) -> Localizer {
    Localizer::new(
        CATALOG.clone(),
        vec![tag.parse().expect("valid test locale")],
        "en-US".parse().expect("valid fallback locale"),
    )
}

pub fn current() -> Localizer {
    enzui_iced_core::localization::scoped().unwrap_or_else(localizer)
}

pub fn text(key: &str) -> String {
    current().text(key)
}

pub fn text_with(key: &str, arguments: &Arguments<'_>) -> String {
    current().text_with(key, arguments)
}

pub fn format_number(value: impl ToString) -> String {
    let raw = value.to_string();
    format_decimal_str(&raw)
}

pub fn format_decimal_str(raw: &str) -> String {
    raw.parse::<Decimal>()
        .ok()
        .and_then(|decimal| {
            current()
                .locale_for(LocaleCategory::Numeric)
                .format_decimal(&decimal)
                .ok()
        })
        .unwrap_or_else(|| raw.to_owned())
}

pub fn format_file_size(bytes: u64) -> String {
    let (key, raw) = if bytes >= 1024 * 1024 {
        (
            "messages-size-mb",
            format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)),
        )
    } else if bytes >= 1024 {
        ("messages-size-kb", format!("{:.0}", bytes as f64 / 1024.0))
    } else {
        ("messages-size-bytes", bytes.to_string())
    };
    let mut args = Arguments::new();
    args.set("size", format_decimal_str(&raw));
    text_with(key, &args)
}

/// Decimal units for shared-file listings, rounding kilobytes up as before localization.
pub fn format_shared_file_size(bytes: u64) -> String {
    let (key, raw) = if bytes >= 1_000_000 {
        (
            "messages-size-mb",
            format!("{:.1}", bytes as f64 / 1_000_000.0),
        )
    } else {
        ("messages-size-kb", bytes.div_ceil(1000).to_string())
    };
    let mut args = Arguments::new();
    args.set("size", format_decimal_str(&raw));
    text_with(key, &args)
}

pub fn format_time(timestamp: DateTime<Utc>) -> String {
    let local = timestamp.with_timezone(&Local);
    format_wall_time(local.hour(), local.minute())
}

pub fn format_wall_time(hour: u32, minute: u32) -> String {
    TimeOfDay::new(hour, minute, 0)
        .and_then(|time| {
            current()
                .locale_for(LocaleCategory::Time)
                .format_time(time, false)
                .ok()
        })
        .unwrap_or_else(|| format!("{hour:02}:{minute:02}"))
}

pub fn format_date_heading(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        return text("messages-today");
    }
    if Some(date) == today.pred_opt() {
        return text("messages-yesterday");
    }
    Date::new(date.year(), date.month(), date.day())
        .and_then(|civil| {
            current()
                .locale_for(LocaleCategory::Time)
                .format_date(civil, DateStyle::Full)
                .ok()
        })
        .unwrap_or_else(|| date.format("%Y-%m-%d").to_string())
}

pub fn delivery_label(delivery: &Delivery, group_room: bool) -> Option<String> {
    let key = match delivery {
        Delivery::Received => return None,
        Delivery::Queued => "messages-delivery-queued",
        Delivery::Sending => "messages-delivery-sending",
        Delivery::Sent => "messages-delivery-sent",
        Delivery::Delivered if group_room => "messages-delivery-delivered-member",
        Delivery::Delivered => "messages-delivery-delivered",
        Delivery::Read if group_room => "messages-delivery-read-member",
        Delivery::Read => "messages-delivery-read",
        Delivery::Failed(_) => "messages-delivery-failed",
        Delivery::Uncertain => "messages-delivery-uncertain",
    };
    Some(text(key))
}

pub fn connection_label(state: &ConnectionState) -> String {
    text(match state {
        ConnectionState::Demo => "messages-connection-demo",
        ConnectionState::Disconnected => "messages-connection-offline",
        ConnectionState::Connecting => "messages-connection-connecting",
        ConnectionState::Online => "messages-connection-online",
        ConnectionState::NeedsAuthentication(_) => "messages-connection-auth",
        ConnectionState::Failed(_) => "messages-connection-failed",
    })
}

pub fn encryption_label(encryption: Encryption) -> String {
    text(match encryption {
        Encryption::EndToEnd => "messages-encryption-e2e",
        Encryption::Transport => "messages-encryption-transport",
        Encryption::Unavailable => "messages-encryption-unavailable",
        Encryption::Sample => "messages-encryption-sample",
    })
}

pub fn call_phase_label(phase: CallPhase) -> String {
    text(match phase {
        CallPhase::Incoming => "messages-call-incoming",
        CallPhase::Calling => "messages-call-calling",
        CallPhase::Connecting => "messages-call-connecting",
        CallPhase::Connected => "messages-call-connected",
        CallPhase::Ended => "messages-call-ended",
        CallPhase::Failed => "messages-call-failed",
    })
}

pub fn room_preview(room: &Conversation) -> String {
    if let Some(message) = room.readable_messages().next_back() {
        if message.deleted {
            text("messages-message-deleted")
        } else if message.body.trim().is_empty() {
            message
                .attachments
                .first()
                .map(|file| file.name.clone())
                .unwrap_or_else(|| message.body.clone())
        } else {
            message.body.clone()
        }
    } else if room.has_locked_history() {
        text("messages-encrypted-history-preview")
    } else {
        text("messages-no-messages-yet")
    }
}

pub fn typing_label(names: &[&str]) -> String {
    let mut args = Arguments::new();
    args.set("count", names.len() as u64);
    args.set("names", names.join(", "));
    text_with("messages-typing", &args)
}

pub fn selected_count_label(count: usize) -> String {
    let mut args = Arguments::new();
    args.set("count", count as u64);
    args.set("formatted", format_number(count));
    text_with("messages-selected-count", &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german_ui_and_locale_formatting() {
        let german = for_locale("de-DE");
        german.scope(|| {
            assert_eq!(
                text("messages-empty-title"),
                "Ihre Unterhaltungen an einem Ort"
            );
            assert_eq!(text("messages-write-message"), "Nachricht schreiben…");
            assert_eq!(text("messages-send-message"), "Nachricht senden");
            assert_eq!(text("messages-start-conversation"), "Unterhaltung starten");
            assert_eq!(text("messages-call-end"), "Anruf beenden");
            assert_eq!(
                delivery_label(&Delivery::Delivered, false).as_deref(),
                Some("Zugestellt")
            );
            assert_eq!(
                delivery_label(&Delivery::Read, true).as_deref(),
                Some("Von einem Mitglied gelesen")
            );
            assert_eq!(
                connection_label(&ConnectionState::NeedsAuthentication(String::new())),
                "Anmeldung erforderlich"
            );
            assert_eq!(call_phase_label(CallPhase::Incoming), "Eingehender Anruf");
            assert_eq!(
                encryption_label(Encryption::EndToEnd),
                "Ende-zu-Ende-verschlüsselt"
            );

            let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
            assert_eq!(format_date_heading(today, today), "Heute");
            assert_eq!(
                format_date_heading(today.pred_opt().unwrap(), today),
                "Gestern"
            );
            let earlier = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
            let heading = format_date_heading(earlier, today);
            assert!(
                heading.contains("Dezember"),
                "expected German month in date heading, got: {heading}"
            );

            let strip = |value: String| value.replace(['\u{2068}', '\u{2069}'], "");
            assert_eq!(strip(format_file_size(1_572_864)), "1,5 MB");
            assert_eq!(strip(format_file_size(2048)), "2 KB");
            assert_eq!(strip(format_file_size(512)), "512 B");

            let single_typing = typing_label(&["Alex"]);
            assert!(
                single_typing.contains("schreibt"),
                "expected singular German typing, got: {single_typing}"
            );
            let multi_typing = typing_label(&["Alex", "Sam"]);
            assert!(
                multi_typing.contains("schreiben"),
                "expected plural German typing, got: {multi_typing}"
            );
            assert!(selected_count_label(1).contains("ausgewählt"));
            assert!(selected_count_label(3).contains("ausgewählt"));

            assert_eq!(strip(format_shared_file_size(999)), "1 KB");
            assert_eq!(strip(format_shared_file_size(1_572_864)), "1,6 MB");

            // Pin the desktop clock preference so the host's 12-hour setting can't leak in.
            let settings = enzui_iced_core::desktop_settings::DesktopSettings::default();
            let time = enzui_iced_core::desktop_settings::with_settings(settings, || {
                format_wall_time(14, 5)
            });
            assert_eq!(time, "14:05");
        });
    }

    #[test]
    fn arabic_ui_and_locale_formatting() {
        let arabic = for_locale("ar");
        arabic.scope(|| {
            assert_eq!(text("messages-empty-title"), "محادثاتك في مكان واحد");
            assert_eq!(text("messages-write-message"), "اكتب رسالة…");
            let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
            assert_eq!(format_date_heading(today, today), "اليوم");
            assert_eq!(format_date_heading(today.pred_opt().unwrap(), today), "أمس");
            let earlier = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
            let heading = format_date_heading(earlier, today);
            assert!(
                heading.contains("ديسمبر"),
                "expected Arabic month in date heading, got: {heading}"
            );
            let size = format_file_size(1_572_864);
            assert!(
                size.contains("م.ب"),
                "expected Arabic MB unit in file size, got: {size}"
            );
            assert!(typing_label(&["أحمد"]).contains("يكتب"));
            assert!(typing_label(&["أحمد", "سارة"]).contains("يكتبان"));
            assert!(selected_count_label(2).contains("تم تحديد"));
        });
    }
}

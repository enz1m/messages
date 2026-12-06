use enzui_iced_widgets::{qr::enz_qr, text_field::enz_text_field};
use iced::widget::column;
use messages_core::AccountId;
use messages_protocols::login::LoginState;

use super::*;

pub(super) fn view(app: &App, account: AccountId) -> Element<'_, Message> {
    let Some(login) = app.login.as_ref().filter(|login| login.account == account) else {
        return hint(text("messages-loading-signin"));
    };
    let platform = app
        .store
        .accounts
        .iter()
        .find(|entry| entry.id == account)
        .map(|entry| entry.label.clone())
        .unwrap_or_else(|| text("messages-account"));
    let mut submit = None;
    let mut content = column![enz_text(platform).size(TextSize::Headline)].spacing(16);
    match &login.state {
        LoginState::MatrixRecovery => {
            content = content
                .push(hint(text("messages-matrix-recovery-intro")))
                .push(
                    enz_text_field(
                        text("messages-recovery-key-label"),
                        text("messages-recovery-key-placeholder"),
                        &login.value,
                        |value| Message::LoginValue(value.into()),
                    )
                    .secure(true)
                    .enabled(!login.busy)
                    .on_submit(Message::LoginSubmit),
                )
                .push(
                    enz_button(
                        text(if login.busy {
                            "messages-restoring-keys"
                        } else {
                            "messages-restore-encryption-keys"
                        }),
                        Message::LoginSubmit,
                    )
                    .id(WidgetId::new("messages-matrix-recover-submit"))
                    .kind(ButtonKind::Primary)
                    .enabled(!login.busy && !login.value.trim().is_empty()),
                )
                .push(hint(text("messages-matrix-recovery-no-key")));
        }
        LoginState::Qr { .. } => {
            content = content.push(hint(text(
                if app
                    .connections
                    .iter()
                    .any(|config| config.account == account && config.protocol.as_str() == "signal")
                {
                    "messages-signal-qr-hint"
                } else {
                    "messages-whatsapp-qr-hint"
                },
            )));
            if login
                .qr_expires
                .is_some_and(|expiry| expiry > std::time::Instant::now())
            {
                if let Some(qr) = &login.qr {
                    content = content.push(
                        container(enz_qr(qr).total_size(220.0))
                            .width(Length::Fill)
                            .align_x(iced::alignment::Horizontal::Center),
                    );
                } else {
                    content = content.push(hint(text("messages-qr-display-failed")));
                }
            } else {
                content = content.push(hint(text("messages-qr-expired")));
            }
        }
        LoginState::Browser { .. } => {
            content = content
                .push(hint(text("messages-browser-signin-hint")))
                .push(
                    row![
                        enz_button(text("messages-open-browser"), Message::BrowserOpen)
                            .id(WidgetId::new("messages-browser-open"))
                            .kind(ButtonKind::Primary),
                        enz_button(
                            text("messages-cancel-browser-signin"),
                            Message::BrowserCancel
                        )
                        .id(WidgetId::new("messages-browser-cancel"))
                        .kind(ButtonKind::Quiet),
                    ]
                    .spacing(8),
                );
        }
        LoginState::Matrix {
            password: false, ..
        } => {}
        LoginState::Unsupported { reason } => content = content.push(hint(reason)),
        LoginState::Connecting => {
            content = content.push(hint(text("messages-waiting-connection")))
        }
        LoginState::Ready => content = content.push(hint(text("messages-connected-loading"))),
        LoginState::Phone
        | LoginState::Code
        | LoginState::Password
        | LoginState::Matrix { password: true, .. } => {
            let matrix = app
                .connections
                .iter()
                .any(|config| config.account == account && config.protocol.as_str() == "matrix");
            let (label, placeholder, secure) = match &login.state {
                LoginState::Phone => (text("messages-phone-number"), "+44…".to_owned(), false),
                LoginState::Code => (
                    text("messages-login-code"),
                    text("messages-verification-code"),
                    true,
                ),
                _ => (
                    text("messages-password"),
                    text(if matrix {
                        "messages-matrix-password-placeholder"
                    } else {
                        "messages-account-password-placeholder"
                    }),
                    true,
                ),
            };
            if matrix {
                content = content.push(
                    enz_text_field(
                        text("messages-matrix-user-id"),
                        "@you:server",
                        &login.user,
                        Message::LoginUser,
                    )
                    .enabled(!login.busy),
                );
            }
            content = content.push(
                enz_text_field(label, placeholder, &login.value, |value| {
                    Message::LoginValue(value.into())
                })
                .secure(secure)
                .enabled(!login.busy)
                .on_submit(Message::LoginSubmit),
            );
            submit = Some(
                enz_button(
                    text(if login.busy {
                        "messages-signing-in"
                    } else {
                        "messages-continue"
                    }),
                    Message::LoginSubmit,
                )
                .id(WidgetId::from(format!("messages-login-submit-{account}")))
                .kind(ButtonKind::Primary)
                .enabled(!login.busy && !login.value.is_empty())
                .into_element(),
            );
        }
    }
    if let LoginState::Matrix {
        browser, problem, ..
    } = &login.state
    {
        if *browser {
            content = content.push(
                enz_button(text("messages-signin-with-browser"), Message::BrowserBegin)
                    .id(WidgetId::new("messages-matrix-browser"))
                    .kind(ButtonKind::Primary)
                    .enabled(!login.busy && !login.loading),
            );
        }
        if let Some(problem) = problem {
            content = content.push(hint(problem));
        }
    }
    if let Some(error) = &login.error {
        content = content.push(hint(error));
    }
    let mut actions = row![
        enz_button(
            text(if matches!(login.state, LoginState::MatrixRecovery) {
                "messages-not-now"
            } else {
                "messages-refresh-connection"
            }),
            if matches!(login.state, LoginState::MatrixRecovery) {
                Message::CloseDialog
            } else {
                Message::LoginLoad(account)
            }
        )
        .id(WidgetId::from(format!("messages-login-refresh-{account}")))
        .kind(ButtonKind::Quiet)
        .size(ButtonSize::Sm)
        .enabled(!login.loading && !login.busy),
        Space::new().width(Length::Fill)
    ]
    .spacing(8)
    .align_y(iced::Alignment::Center);
    if let Some(submit) = submit {
        actions = actions.push(submit);
    }
    content.push(actions).into()
}

use iced::Task;
use messages_core::{AccountId, ConnectionState};
use messages_protocols::ConnectionConfig;
use std::time::{Duration, Instant};
use uuid::Uuid;

use super::{App, Dialog, Message, lifecycle::Session};
use crate::platform::services::Prepared;

/// The starts of one account's helper that did not last.
#[derive(Default)]
pub(super) struct Starts {
    failed: u32,
    started: Option<Instant>,
    pub(super) due: Option<Instant>,
}

/// A helper that ran this long starts over with short pauses.
const STEADY: Duration = Duration::from_secs(300);
/// Failed starts before the person is told. Trying goes on.
const QUIET_FAILURES: u32 = 3;
const KEEPS_ENDING: &str = "The service helper keeps stopping, so new messages may be missing. Messages goes on trying to start it.";

impl App {
    /// Starts helpers again that ended or did not start in time, with growing pauses.
    pub(super) fn restart_services(&mut self) -> Task<Message> {
        let ended: Vec<_> = self
            .managed_hosts
            .iter()
            .filter(|(_, host)| host.has_ended())
            .map(|(account, _)| *account)
            .collect();
        let mut tasks = Vec::new();
        for account in ended {
            self.managed_hosts.remove(&account);
            self.adapters.remove(&account);
            if self.start_service_later(account) >= QUIET_FAILURES {
                tasks.push(self.service_failed(account, KEEPS_ENDING.to_owned()));
            }
        }
        let now = Instant::now();
        let due: Vec<_> = self
            .service_starts
            .iter()
            .filter(|(_, starts)| starts.due.is_some_and(|due| due <= now))
            .map(|(account, _)| *account)
            .collect();
        for account in due {
            let config = self
                .connections
                .iter()
                .find(|config| config.account == account)
                .cloned();
            match config {
                Some(config) => tasks.push(self.restore_service(config)),
                None => {
                    self.service_starts.remove(&account);
                }
            }
        }
        Task::batch(tasks)
    }

    /// Returns how often the helper failed in a row.
    fn start_service_later(&mut self, account: AccountId) -> u32 {
        let starts = self.service_starts.entry(account).or_default();
        if starts
            .started
            .take()
            .is_some_and(|started| started.elapsed() >= STEADY)
        {
            starts.failed = 0;
        }
        starts.failed = starts.failed.saturating_add(1);
        let pause = Duration::from_secs(5 << (starts.failed - 1).min(6)).min(STEADY);
        starts.due = Some(Instant::now() + pause);
        let failed = starts.failed;
        if let Some(entry) = self
            .store
            .accounts
            .iter_mut()
            .find(|entry| entry.id == account)
        {
            entry.connection = ConnectionState::Connecting;
        }
        failed
    }

    pub(super) fn cancel_service(&mut self) {
        if self.pending_service.take().is_some()
            && let Some(account) = self.account_form.editing
            && let Some(entry) = self
                .store
                .accounts
                .iter_mut()
                .find(|entry| entry.id == account)
        {
            entry.connection = ConnectionState::NeedsAuthentication(
                "Reconnect this account to finish signing in.".into(),
            );
            self.changed();
        }
        self.service_task.take();
    }

    pub(super) fn prepare_service(&mut self, config: ConnectionConfig) -> Task<Message> {
        self.cancel_service();
        self.renew_session(config.account);
        self.adapters.remove(&config.account);
        self.service_starts.remove(&config.account);
        let generation = Uuid::new_v4();
        self.pending_service = Some(generation);
        let old = self.managed_hosts.remove(&config.account);
        let root = self
            .storage_path
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_owned();
        let credentials = self.credentials.clone();
        self.notice = None;
        let (task, handle) = self
            .track_job(
                super::jobs::Kind::AccountSetup,
                async move {
                    if let Some(old) = old {
                        old.stop().await;
                    }
                    crate::platform::services::prepare(config, root, credentials).await
                },
                move |result| Message::ServicePrepared(generation, result),
            )
            .abortable();
        self.service_task = Some(handle.abort_on_drop());
        task
    }

    pub(super) fn service_prepared(
        &mut self,
        generation: Uuid,
        result: Result<Prepared, String>,
    ) -> Task<Message> {
        if self.pending_service != Some(generation) || self.dialog != Some(Dialog::ConnectAccount) {
            return Task::none();
        }
        self.cancel_service();
        match result {
            Ok(prepared) => {
                self.managed_hosts
                    .insert(prepared.config.account, prepared.host);
                self.install_connection(
                    prepared.config,
                    prepared.token.map(|token| token.expose().to_owned()),
                    false,
                )
            }
            Err(error) => {
                self.notice = Some(error.into());
                Task::none()
            }
        }
    }

    pub(super) fn restore_service(&mut self, config: ConnectionConfig) -> Task<Message> {
        let account = config.account;
        if let Some(starts) = self.service_starts.get_mut(&account) {
            starts.due = None;
        }
        self.renew_session(account);
        self.credential_restoring.insert(account);
        let session = self.session(account);
        let root = self
            .storage_path
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_owned();
        self.track_job(
            super::jobs::Kind::AccountSetup,
            crate::platform::services::prepare(config, root, self.credentials.clone()),
            move |result| Message::ServiceRestored(session, result),
        )
    }

    pub(super) fn service_restored(
        &mut self,
        session: Session,
        result: Result<Prepared, String>,
    ) -> Task<Message> {
        if !self.session_is_current(session) || self.closing.is_some() {
            return Task::none();
        }
        match result {
            Ok(prepared) => {
                let account = prepared.config.account;
                let token = prepared.token.map(|token| token.expose().to_owned());
                match self.registry.connect(prepared.config.clone(), token) {
                    Ok(adapter) => {
                        self.managed_hosts.insert(account, prepared.host);
                        self.service_starts.entry(account).or_default().started =
                            Some(Instant::now());
                        self.adapters.insert(account, adapter);
                        if let Some(config) = self
                            .connections
                            .iter_mut()
                            .find(|config| config.account == account)
                        {
                            *config = prepared.config;
                        }
                        if let Some(entry) = self
                            .store
                            .accounts
                            .iter_mut()
                            .find(|entry| entry.id == account)
                        {
                            entry.connection = ConnectionState::Connecting;
                        }
                        self.changed();
                        self.credential_restoring.remove(&account);
                        self.managed_login_checks.insert(
                            account,
                            std::time::Instant::now() + std::time::Duration::from_secs(60),
                        );
                        self.restore_login(account)
                    }
                    Err(error) => self.service_failed(account, error.to_string()),
                }
            }
            Err(error) => {
                if crate::platform::services::may_start_later(&error)
                    && self.start_service_later(session.account) < QUIET_FAILURES
                {
                    return Task::none();
                }
                self.service_failed(session.account, error)
            }
        }
    }

    pub(super) fn restore_login(&mut self, account: AccountId) -> Task<Message> {
        if self.stopping() || !self.sync_due(account) {
            return Task::none();
        }
        if self.credential_restoring.contains(&account) {
            return Task::none();
        }
        let Some(adapter) = self.adapters.get(&account).cloned() else {
            return Task::none();
        };
        self.credential_restoring.insert(account);
        let session = self.session(account);
        self.track_job(
            super::jobs::Kind::Login,
            async move { adapter.login_state().await },
            move |result| Message::ServiceLogin(session, result),
        )
    }

    pub(super) fn restored_login(
        &mut self,
        session: Session,
        result: Result<messages_protocols::login::LoginState, messages_protocols::AdapterError>,
    ) -> Task<Message> {
        use messages_protocols::login::LoginState;
        if !self.session_is_current(session)
            || !self.managed_login_checks.contains_key(&session.account)
        {
            return Task::none();
        }
        let account = session.account;
        self.credential_restoring.remove(&account);
        match result {
            Ok(LoginState::Ready | LoginState::MatrixRecovery) => {
                self.managed_login_checks.remove(&account);
                self.sync_account(account)
            }
            Ok(LoginState::Connecting)
                if self.managed_login_checks[&account] > std::time::Instant::now() =>
            {
                Task::none()
            }
            Ok(LoginState::Connecting) => {
                self.defer_sync(session, &messages_protocols::AdapterError::Network);
                Task::none()
            }
            Ok(_) => {
                self.managed_login_checks.remove(&account);
                if let Some(entry) = self
                    .store
                    .accounts
                    .iter_mut()
                    .find(|entry| entry.id == account)
                {
                    entry.connection = ConnectionState::NeedsAuthentication(
                        "Sign in to finish connecting this account.".into(),
                    );
                }
                if self.dialog.is_none() {
                    self.load_login(account)
                } else {
                    Task::none()
                }
            }
            Err(error) if super::sync::temporary(&error) => {
                self.managed_login_checks.insert(
                    account,
                    std::time::Instant::now() + std::time::Duration::from_secs(60),
                );
                self.defer_sync(session, &error);
                Task::none()
            }
            Err(error) => {
                self.managed_login_checks.remove(&account);
                self.service_failed(account, error.to_string())
            }
        }
    }

    fn service_failed(&mut self, account: AccountId, error: String) -> Task<Message> {
        if let Some(entry) = self
            .store
            .accounts
            .iter_mut()
            .find(|entry| entry.id == account)
        {
            entry.connection = ConnectionState::NeedsAuthentication(error.clone());
            self.notice = Some(format!("{}: {error}", entry.label).into());
        }
        Task::none()
    }
}

use super::{App, lifecycle::Session, notice::Notice};
use messages_core::{AccountId, ConnectionState};
use messages_protocols::{AdapterError, SyncBatch};
use std::time::{Duration, Instant};

pub struct Retry {
    first: Instant,
    attempts: u32,
    pub(super) due: Instant,
}

pub fn temporary(error: &AdapterError) -> bool {
    matches!(
        error,
        AdapterError::Network | AdapterError::Http(408 | 500..=599) | AdapterError::RateLimited(_)
    )
}

/// Tells a batch that repeats the last one apart from a new one. `None` for a batch with events,
/// which count each time.
pub fn fingerprint(batch: &SyncBatch) -> Option<u64> {
    use std::{fmt::Write, hash::Hasher};
    struct Digest(std::hash::DefaultHasher);
    impl Write for Digest {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0.write(text.as_bytes());
            Ok(())
        }
    }
    let events = !batch.messages.is_empty()
        || !batch.changes.is_empty()
        || !batch.device_reads.is_empty()
        || !batch.removed_rooms.is_empty();
    if events {
        return None;
    }
    let mut digest = Digest(std::hash::DefaultHasher::new());
    write!(
        digest,
        "{:?}",
        (
            &batch.user_id,
            &batch.conversations,
            &batch.read_through,
            &batch.timelines
        )
    )
    .ok()?;
    Some(digest.0.finish())
}

impl App {
    pub(super) fn sync_due(&self, account: AccountId) -> bool {
        self.sync_retry
            .get(&account)
            .is_none_or(|r| r.due <= Instant::now())
    }
    pub(super) fn sync_finished(
        &mut self,
        account: AccountId,
        result: Result<SyncBatch, AdapterError>,
    ) -> Vec<messages_core::RoomKey> {
        self.syncing.remove(&account);
        let session = self.session(account);
        match result {
            Ok(batch) => {
                self.sync_retry.remove(&account);
                if self.notice.as_ref().is_some_and(|n| n.sync_owner(session)) {
                    self.notice = None;
                }
                return self.apply_sync(account, batch);
            }
            Err(error) if temporary(&error) => self.defer_sync(session, &error),
            Err(error) => {
                if matches!(error, AdapterError::InvalidData(_)) {
                    self.back_off(account, &error);
                } else {
                    self.sync_retry.remove(&account);
                }
                if let Some(entry) = self.store.accounts.iter_mut().find(|a| a.id == account) {
                    entry.connection = if matches!(error, AdapterError::Authentication) {
                        ConnectionState::NeedsAuthentication(error.to_string())
                    } else {
                        ConnectionState::Failed(error.to_string())
                    };
                    self.notice = Some(format!("{}: {error}", entry.label).into());
                }
            }
        }
        Vec::new()
    }
    /// Sets the time of the next try, and returns when the failures began.
    fn back_off(&mut self, account: AccountId, error: &AdapterError) -> Instant {
        let now = Instant::now();
        let retry = self.sync_retry.entry(account).or_insert(Retry {
            first: now,
            attempts: 0,
            due: now,
        });
        retry.attempts = retry.attempts.saturating_add(1);
        let delay = match error {
            AdapterError::RateLimited(delay) => {
                (*delay).clamp(Duration::from_secs(2), Duration::from_secs(3600))
            }
            _ => Duration::from_secs(2u64.pow(retry.attempts.min(6)).min(60)),
        };
        retry.due = now + delay;
        retry.first
    }

    pub(super) fn defer_sync(&mut self, session: Session, error: &AdapterError) {
        let first = self.back_off(session.account, error);
        if let Some(entry) = self
            .store
            .accounts
            .iter_mut()
            .find(|a| a.id == session.account)
        {
            entry.connection = ConnectionState::Connecting;
            if first.elapsed() >= Duration::from_secs(120)
                && self.notice.as_ref().is_none_or(|n| n.sync_owner(session))
            {
                self.notice = Some(Notice::sync(session, &entry.label));
            }
        }
    }
}

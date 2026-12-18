use std::sync::Arc;

use enzui_services::credential_store::{
    CredentialKey, CredentialOutcome, CredentialStore, Secret, UnavailableCredentialStore,
    mutation_owner::CredentialMutationOwner, secret_service::SecretServiceTransport,
};
use messages_protocols::login::Secret as Token;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct CredentialRef {
    pub account: Uuid,
    pub key: Uuid,
}

impl CredentialRef {
    pub fn store_key(self) -> CredentialKey {
        CredentialKey::new(
            "dev.enzim.Messages",
            self.account.to_string(),
            format!("access-token-{}", self.key),
        )
    }
}

#[derive(Clone, Debug)]
pub struct CredentialIssue {
    pub summary: &'static str,
    pub silent: bool,
    pub cause: KeyringCause,
}

/// Why the system keyring did not complete an operation, for choosing advice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyringCause {
    /// The keyring stayed locked or its unlock prompt was dismissed.
    Locked,
    /// No Secret Service answered on the session bus.
    Unavailable,
    /// Anything else, including an invalid stored value.
    Other,
}

impl CredentialIssue {
    fn from_outcome(outcome: &CredentialOutcome) -> Self {
        let cause = match outcome {
            CredentialOutcome::UnlockCancelled => KeyringCause::Locked,
            CredentialOutcome::Unavailable => KeyringCause::Unavailable,
            CredentialOutcome::Failed(reason) if reason.to_ascii_lowercase().contains("locked") => {
                KeyringCause::Locked
            }
            _ => KeyringCause::Other,
        };
        Self {
            summary: outcome.user_summary(),
            silent: outcome.is_cancellation(),
            cause,
        }
    }

    /// What a Matrix connection that needs its store key should tell the user.
    pub fn matrix_store_key_guidance(&self) -> &'static str {
        match self.cause {
            KeyringCause::Locked => {
                "The system keyring is locked, so Matrix cannot open its encrypted storage. \
                 Press Connect again and unlock the keyring when asked."
            }
            KeyringCause::Unavailable => {
                "The system keyring is not running, so Matrix cannot keep its encryption key. \
                 Sign out and back in to start the keyring, then press Connect again."
            }
            KeyringCause::Other => {
                "The system keyring could not be opened, so Matrix cannot keep its encryption \
                 key. Unlock the keyring, or sign out and back in if no unlock prompt \
                 appears, then press Connect again."
            }
        }
    }
}

/// The key that encrypts a managed Matrix account's SDK store and session.
fn matrix_store_key(account: Uuid) -> CredentialKey {
    CredentialKey::new(
        "dev.enzim.Messages",
        account.to_string(),
        "matrix-store-key",
    )
}

pub struct Credentials {
    store: Arc<dyn CredentialStore>,
    owner: Option<CredentialMutationOwner>,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("owned_mutations", &self.owner.is_some())
            .finish_non_exhaustive()
    }
}

impl Credentials {
    pub async fn connect() -> Arc<Self> {
        if std::env::var_os("MESSAGES_DISABLE_KEYRING").is_none()
            && let Ok((owner, store)) = SecretServiceTransport::connect_with_mutation_owner().await
        {
            return Arc::new(Self {
                store: Arc::new(store),
                owner: Some(owner),
            });
        }
        Arc::new(Self {
            store: Arc::new(UnavailableCredentialStore),
            owner: None,
        })
    }

    #[cfg(test)]
    pub fn with_store(store: Arc<dyn CredentialStore>) -> Arc<Self> {
        Arc::new(Self { store, owner: None })
    }

    pub async fn get(&self, key: CredentialRef) -> Result<Option<Token>, CredentialIssue> {
        match self.store.get(key.store_key()).await {
            CredentialOutcome::Retrieved(secret) => std::str::from_utf8(secret.expose_secret())
                .map(|token| Some(token.to_owned().into()))
                .map_err(|_| CredentialIssue {
                    summary: "The saved credential is invalid.",
                    silent: false,
                    cause: KeyringCause::Other,
                }),
            CredentialOutcome::NotFound => Ok(None),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }

    pub async fn set(&self, key: CredentialRef, token: Token) -> Result<(), CredentialIssue> {
        match self
            .store
            .set(
                key.store_key(),
                Secret::new(token.expose().as_bytes().to_vec()),
            )
            .await
        {
            CredentialOutcome::Stored => Ok(()),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }

    pub async fn matrix_store_key(&self, account: Uuid) -> Result<Option<Token>, CredentialIssue> {
        match self.store.get(matrix_store_key(account)).await {
            CredentialOutcome::Retrieved(secret) => std::str::from_utf8(secret.expose_secret())
                .map(|key| Some(key.to_owned().into()))
                .map_err(|_| CredentialIssue {
                    summary: "The saved credential is invalid.",
                    silent: false,
                    cause: KeyringCause::Other,
                }),
            CredentialOutcome::NotFound => Ok(None),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }

    pub async fn set_matrix_store_key(
        &self,
        account: Uuid,
        key: &Token,
    ) -> Result<(), CredentialIssue> {
        match self
            .store
            .set(
                matrix_store_key(account),
                Secret::new(key.expose().as_bytes().to_vec()),
            )
            .await
        {
            CredentialOutcome::Stored => Ok(()),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }

    pub async fn delete_matrix_store_key(&self, account: Uuid) -> Result<(), CredentialIssue> {
        match self.store.delete(matrix_store_key(account)).await {
            CredentialOutcome::Deleted | CredentialOutcome::NotFound => Ok(()),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }

    pub async fn delete(&self, key: CredentialRef) -> Result<(), CredentialIssue> {
        match self.store.delete(key.store_key()).await {
            CredentialOutcome::Deleted | CredentialOutcome::NotFound => Ok(()),
            outcome => Err(CredentialIssue::from_outcome(&outcome)),
        }
    }
}

#[cfg(test)]
mod keyring_guidance_tests {
    use super::*;

    #[test]
    fn a_locked_or_missing_keyring_names_the_next_step() {
        for (outcome, cause, step) in [
            (
                CredentialOutcome::UnlockCancelled,
                KeyringCause::Locked,
                "unlock the keyring when asked",
            ),
            (
                CredentialOutcome::Unavailable,
                KeyringCause::Unavailable,
                "Sign out and back in",
            ),
            (
                CredentialOutcome::Failed(
                    "org.freedesktop.Secret.Error.IsLocked: collection is locked".into(),
                ),
                KeyringCause::Locked,
                "unlock the keyring when asked",
            ),
            (
                CredentialOutcome::Failed("org.freedesktop.DBus.Error.UnknownObject".into()),
                KeyringCause::Other,
                "Unlock the keyring",
            ),
        ] {
            let issue = CredentialIssue::from_outcome(&outcome);
            assert_eq!(issue.cause, cause);
            let guidance = issue.matrix_store_key_guidance();
            assert!(guidance.contains(step), "{guidance}");
            assert!(guidance.contains("Connect again"), "{guidance}");
            assert!(!guidance.contains("Credential operation"), "{guidance}");
            assert!(!guidance.contains("org.freedesktop"), "{guidance}");
        }
    }
}

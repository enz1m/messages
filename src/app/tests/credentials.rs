use enzui_services::credential_store::{MemoryCredentialStore, UnavailableCredentialStore};

use super::*;
use crate::platform::credentials::Credentials;

fn form(app: &mut App, server: &TestServer) {
    app.account_form.protocol = "matrix".into();
    app.account_form.native_bridge = false;
    app.account_form.endpoint = format!("{}/matrix", server.url);
    app.account_form.user = "@you:example.test".into();
    app.account_form.token = "test-token".into();
    app.account_form.remember_token = true;
}

#[tokio::test]
async fn credentials_connect_restore_and_remove_keep_tokens_out_of_snapshots() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let vault = Arc::new(MemoryCredentialStore::new());
    let mut app = app_in(directory.path());
    app.credentials = Some(Credentials::with_store(vault.clone()));
    let task = app.update(Message::Open(crate::app::Dialog::ConnectAccount));
    drive(&mut app, task).await;
    form(&mut app, &server);
    let task = app.update(Message::Connect);
    drive(&mut app, task).await;
    assert!(app.dialog.is_none());
    assert_eq!(vault.entry_count(), 1);
    assert_eq!(app.credential_keys.len(), 1);
    assert!(app.credential_cleanup.is_empty());
    let account = app.store.accounts[0].id;
    let snapshot = crate::persistence::load(app.snapshot_path()).await.unwrap();
    assert!(
        !std::fs::read_to_string(app.snapshot_path())
            .unwrap()
            .contains("test-token")
    );
    let mut restored = app_in(directory.path());
    restored.credentials = Some(Credentials::with_store(vault.clone()));
    let task = restored.update(Message::Loaded(Ok(snapshot)));
    drive(&mut restored, task).await;
    assert!(restored.adapters.contains_key(&account));
    assert_eq!(
        restored.store.accounts[0].connection,
        ConnectionState::Online
    );
    assert_eq!(vault.get_call_count(), 1);
    let task = restored.update(Message::RemoveAccount(account));
    let effects = outputs(task).await;
    assert_eq!(
        vault.entry_count(),
        1,
        "cleanup must await the durable account removal"
    );
    for effect in effects {
        let Action::Output(message) = effect else {
            panic!("unexpected effect")
        };
        let task = restored.update(message);
        drive(&mut restored, task).await;
    }
    assert_eq!(vault.entry_count(), 0);
    assert!(restored.credential_cleanup.is_empty());
    let snapshot = crate::persistence::load(restored.snapshot_path())
        .await
        .unwrap()
        .unwrap();
    assert!(snapshot.store.accounts.is_empty());
    assert!(snapshot.credential_keys.is_empty());
    assert!(snapshot.credential_cleanup.is_empty());
}

#[tokio::test]
async fn credentials_unavailable_keyring_keeps_a_working_session_without_plaintext_fallback() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = app_in(directory.path());
    app.credentials = Some(Credentials::with_store(Arc::new(
        UnavailableCredentialStore,
    )));
    form(&mut app, &server);
    let task = app.update(Message::Connect);
    drive(&mut app, task).await;
    assert_eq!(app.adapters.len(), 1);
    assert!(app.credential_keys.is_empty());
    assert!(
        app.credential_notice
            .as_deref()
            .unwrap()
            .contains("this session only")
    );
    assert!(
        !std::fs::read_to_string(app.snapshot_path())
            .unwrap()
            .contains("test-token")
    );
    assert_eq!(app.credential_failed.len(), 1);
    let task = app.update(Message::Tick);
    drive(&mut app, task).await;
    assert!(app.credential_busy.is_empty());
    assert_eq!(app.credential_failed.len(), 1);
}

#[tokio::test]
async fn credentials_snapshot_failure_blocks_keyring_mutation() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let vault = Arc::new(MemoryCredentialStore::new());
    let mut app = matrix_app(directory.path(), &server).await;
    app.credentials = Some(Credentials::with_store(vault.clone()));
    let blocker = directory.path().join("blocker");
    std::fs::write(&blocker, "file, not directory").unwrap();
    app.storage_path = blocker.join("state.json");
    app.stage_credential(app.store.accounts[0].id, Some("test-token".into()), true);
    app.changed();
    let task = app.save();
    drive(&mut app, task).await;
    assert_eq!(vault.entry_count(), 0);
    assert!(app.credential_keys.is_empty());
    assert_eq!(app.credential_pending.len(), 1);
    assert!(app.notice.is_some());
}

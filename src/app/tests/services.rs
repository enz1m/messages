use super::*;

#[tokio::test]
async fn services_unavailable_saved_accounts_remain_read_only_without_starting_helpers_or_losing_drafts()
 {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = matrix_app(directory.path(), &server).await;
    let account = app.store.accounts[0].id;
    app.adapters.clear();
    app.store.accounts[0].protocol = ProtocolId::new("unavailable-test");
    app.connections[0].protocol = ProtocolId::new("unavailable-test");
    let managed: messages_protocols::ManagedConnection =
        serde_json::from_value(serde_json::json!({"service":"unavailable-test"})).unwrap();
    assert!(matches!(
        managed,
        messages_protocols::ManagedConnection::Retired { .. }
    ));
    app.connections[0].managed = Some(managed);
    let encoded = serde_json::to_value(&app.connections[0]).unwrap();
    assert_eq!(encoded["managed"]["service"], "unavailable-test");
    let room = app.store.conversations[0].key.clone();
    app.store.room_mut(&room).unwrap().draft = "Keep this unsent draft".into();
    let rooms = serde_json::to_value(&app.store.conversations).unwrap();
    let task = app.restore_accounts();
    drive(&mut app, task).await;
    assert!(app.adapters.is_empty());
    assert!(app.managed_hosts.is_empty());
    assert!(!app.credential_restoring.contains(&account));
    assert!(matches!(
        app.store.accounts[0].connection,
        ConnectionState::Failed(_)
    ));
    assert!(
        !app.store
            .capabilities(&room)
            .supports(messages_core::Capability::SendText)
    );
    assert_eq!(
        serde_json::to_value(&app.store.conversations).unwrap(),
        rooms
    );
    assert_eq!(serde_json::to_value(&app.connections[0]).unwrap(), encoded);
}

#[cfg(feature = "center")]
#[tokio::test]
async fn accounts_connect_only_once_there_is_a_window() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = matrix_app(directory.path(), &server).await;
    let account = app.store.accounts[0].id;
    app.adapters.clear();
    app.connections[0].protocol = ProtocolId::new("signal");
    app.connections[0].managed = Some(messages_protocols::ManagedConnection::Signal);

    app.windowless = true;
    let _ = app.restore_accounts();
    assert!(!app.credential_restoring.contains(&account));

    let _ = app.present_task();
    assert!(app.credential_restoring.contains(&account));
}

#[tokio::test]
async fn a_helper_that_ends_is_started_again() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = matrix_app(directory.path(), &server).await;
    let account = app.store.accounts[0].id;
    app.connections[0].protocol = ProtocolId::new("signal");
    app.connections[0].managed = Some(messages_protocols::ManagedConnection::Signal);
    let child = tokio::process::Command::new("/bin/true").spawn().unwrap();
    let host = Arc::new(crate::platform::services::Host::from_child(child));
    app.managed_hosts.insert(account, host.clone());
    while !host.has_ended() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    let _ = app.restart_services();
    assert!(app.managed_hosts.is_empty() && !app.adapters.contains_key(&account));
    assert_eq!(
        app.store.accounts[0].connection,
        ConnectionState::Connecting
    );
    assert!(!app.credential_restoring.contains(&account));

    // Nothing else may ask for ticks while the only account waits for its helper.
    app.adapters.clear();
    app.saved_revision = app.revision;
    assert!(app.needs_ticks());

    app.service_starts.get_mut(&account).unwrap().due = Some(std::time::Instant::now());
    let _ = app.restart_services();
    assert!(app.credential_restoring.contains(&account));
    assert!(app.service_starts[&account].due.is_none());
}

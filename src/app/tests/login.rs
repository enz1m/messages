use super::*;
use messages_protocols::login::LoginState;

#[tokio::test]
async fn matrix_recovery_masks_input_preserves_session_and_rejects_stale_completion() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = matrix_app(directory.path(), &server).await;
    let account = app.store.accounts[0].id;
    let task = app.update(Message::MatrixRecovery(account));
    drive(&mut app, task).await;
    assert!(app.login.is_none());
    app.connections[0].native_bridge = true;
    let config = app.connections[0].clone();
    let mut remote = config.clone();
    remote.endpoint = "https://helper.example.invalid".into();
    let remote = app.registry.connect(remote, None).unwrap();
    assert!(!remote.supports_encryption_recovery());
    assert!(matches!(
        remote
            .authenticate(messages_protocols::login::LoginInput {
                user: String::new(),
                value: "synthetic-recovery-secret".to_owned().into(),
                recover: true
            })
            .await,
        Err(messages_protocols::AdapterError::Unsupported(_))
    ));
    app.adapters.insert(
        account,
        app.registry
            .connect(config, Some("test-token".into()))
            .unwrap(),
    );
    let session = app.session(account);
    let task = app.update(Message::MatrixRecovery(account));
    drive(&mut app, task).await;
    assert!(matches!(
        app.login.as_ref().unwrap().state,
        LoginState::MatrixRecovery
    ));
    let task = app.update(Message::LoginLoad(account));
    drive(&mut app, task).await;
    assert!(matches!(
        app.login.as_ref().unwrap().state,
        LoginState::MatrixRecovery
    ));
    let secret = Message::LoginValue("synthetic-recovery-secret".to_owned().into());
    assert!(!format!("{secret:?}").contains("synthetic-recovery-secret"));
    let _ = app.update(secret);
    let task = app.update(Message::LoginSubmit);
    assert!(app.login.as_ref().unwrap().value.is_empty());
    let delayed = outputs(task).await;
    let task = app.update(Message::CloseDialog);
    drive(&mut app, task).await;
    let task = app.update(Message::MatrixRecovery(account));
    drive(&mut app, task).await;
    let showing = app.login.as_ref().unwrap().showing;
    super::requests::complete(&mut app, delayed).await;
    assert_eq!(app.login.as_ref().unwrap().showing, showing);
    let _ = app.update(Message::LoginValue(
        "synthetic-invalid-recovery".to_owned().into(),
    ));
    let task = app.update(Message::LoginSubmit);
    drive(&mut app, task).await;
    assert!(
        app.login
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .contains("recovery key or passphrase")
    );
    assert!(app.login.as_ref().unwrap().value.is_empty());
    let _ = app.update(Message::LoginValue(
        "synthetic-recovery-secret".to_owned().into(),
    ));
    let task = app.update(Message::LoginSubmit);
    drive(&mut app, task).await;
    assert!(app.login.is_none());
    assert!(app.session_is_current(session));
    let state = server.state.lock().unwrap();
    assert!(state.requests.iter().any(|r| r.method == "POST"
        && r.path.ends_with("/v1/login")
        && r.body["operation"] == "recover"));
    assert!(
        !std::fs::read_to_string(app.snapshot_path())
            .unwrap_or_default()
            .contains("synthetic-recovery-secret")
    );
}

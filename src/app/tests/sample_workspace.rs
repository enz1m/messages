use super::*;
use crate::app::Dialog;

#[tokio::test]
async fn sample_banner_visibility_and_connect_action_preserve_snapshot_separation() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = app_in(directory.path());
    let sample_room = app.current_room().expect("sample room selected").clone();

    assert!(app.demo);
    assert!(crate::view::has_conversation_banner(&app, &sample_room));
    assert!(!crate::view::show_sidebar_sample_banner(&app, false));
    assert!(crate::view::show_sidebar_sample_banner(&app, true));
    assert_eq!(
        app.snapshot_path(),
        directory.path().join("sample-state.json")
    );

    let _ = app.update(Message::Open(Dialog::ConnectAccount));
    assert_eq!(app.dialog, Some(Dialog::ConnectAccount));
    assert!(server.state.lock().unwrap().requests.is_empty());

    let _ = app.update(Message::CloseDialog);
    assert_eq!(app.dialog, None);
    assert!(app.demo);

    let _ = app.update(Message::Open(Dialog::ConnectAccount));
    app.account_form.protocol = "matrix".into();
    app.account_form.managed = false;
    app.account_form.native_bridge = false;
    app.account_form.endpoint = format!("{}/matrix", server.url);
    app.account_form.user = "@you:example.test".into();
    app.account_form.token = "test-token".into();
    let task = app.update(Message::Connect);
    drive(&mut app, task).await;

    assert!(!app.demo);
    assert_eq!(app.snapshot_path(), directory.path().join("state.json"));
    assert!(directory.path().join("sample-state.json").exists());
    let real_room = app.current_room().expect("real room selected");
    assert!(!crate::view::has_conversation_banner(&app, real_room));
    assert!(!crate::view::show_sidebar_sample_banner(&app, false));
    assert!(!crate::view::show_sidebar_sample_banner(&app, true));
}

#[test]
fn a_first_launch_opens_an_empty_workspace_with_a_connect_action() {
    if crate::persistence::sample_workspace_requested() {
        return;
    }
    let (app, _) = App::new();
    assert!(app.store.accounts.is_empty());
    assert!(app.store.conversations.is_empty());
    assert!(app.current_room().is_none());
    assert!(!crate::view::show_sidebar_sample_banner(&app, true));

    let sample = fixture::sample_store();
    let selected = sample.conversations.first().map(|room| room.key.clone());
    let mut snapshot = crate::persistence::Snapshot {
        version: 1,
        preferences: Default::default(),
        store: sample,
        demo: true,
        selected,
        dark: None,
        connections: Vec::new(),
        credential_keys: Default::default(),
        credential_cleanup: Vec::new(),
        account_purges: Vec::new(),
    };
    crate::persistence::without_sample_conversations(&mut snapshot);
    assert!(snapshot.store.accounts.is_empty());
    assert!(snapshot.store.conversations.is_empty());
    assert!(snapshot.store.outbox.is_empty());
    assert!(snapshot.selected.is_none());
}

use super::*;
use messages_protocols::SyncBatch;

#[tokio::test]
async fn delete_conversation_reclaims_attachments_and_rejects_replay_without_remote_deletion() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = files::signal_app(directory.path(), &server).await;
    app.window_focused = false;
    let key = app.selected.clone().unwrap();
    let old = app.store.room(&key).unwrap().clone();
    let path = directory.path().join("draft.txt");
    tokio::fs::write(&path, b"draft").await.unwrap();
    let staged =
        crate::platform::files::stage(app.file_root(&key).join("outgoing"), vec![path], 10, 1024)
            .await
            .unwrap();
    let private = staged[0].path.clone();
    app.store.room_mut(&key).unwrap().draft_attachments = staged;
    let task = app.update(Message::DeleteConversation(key.clone()));
    drive(&mut app, task).await;
    assert!(app.store.room(&key).is_none());
    assert!(!tokio::fs::try_exists(private).await.unwrap());
    let saved = crate::persistence::load(app.snapshot_path())
        .await
        .unwrap()
        .unwrap();
    assert!(saved.store.room(&key).is_none());
    app.store = saved.store;
    app.apply_sync(
        key.account,
        SyncBatch {
            conversations: vec![old.clone()],
            messages: vec![(key.clone(), old.messages.clone())],
            ..Default::default()
        },
    );
    assert!(app.store.room(&key).is_none());
    let mut future = old.messages.last().unwrap().clone();
    future.own = false;
    future.id = "new-after-deletion".into();
    future.timestamp = chrono::Utc::now() + chrono::Duration::seconds(1);
    app.apply_sync(
        key.account,
        SyncBatch {
            messages: vec![(key.clone(), vec![future])],
            ..Default::default()
        },
    );
    assert_eq!(app.store.room(&key).unwrap().messages.len(), 1);
    assert_eq!(app.store.room(&key).unwrap().unread, 1);
    assert!(
        !server
            .state
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|request| request.body["method"] == "remoteDelete")
    );
}

#[tokio::test]
async fn matrix_room_invitations_are_shown_and_can_be_accepted_or_declined() {
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let joined = Arc::new(Mutex::new(Vec::<String>::new()));
    let left = Arc::new(Mutex::new(Vec::<String>::new()));
    let joined_srv = joined.clone();
    let left_srv = left.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let _task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let joined_srv = joined_srv.clone();
            let left_srv = left_srv.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("")
                    .split('?')
                    .next()
                    .unwrap_or("");
                let body = if path.ends_with("/sync") {
                    let mut invite = serde_json::Map::new();
                    if !joined_srv
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|id| id == "!accept:example.test")
                    {
                        invite.insert(
                            "!accept:example.test".into(),
                            json!({
                                "invite_state": {
                                    "events": [
                                        {"type": "m.room.name", "content": {"name": "Design Review"}},
                                        {"type": "m.room.member", "state_key": "@alice:example.test", "content": {"membership": "join", "displayname": "Alice"}},
                                        {"type": "m.room.member", "state_key": "@you:example.test", "sender": "@alice:example.test", "content": {"membership": "invite"}}
                                    ]
                                }
                            }),
                        );
                    }
                    if !left_srv
                        .lock()
                        .unwrap()
                        .iter()
                        .any(|id| id == "!decline:example.test")
                    {
                        invite.insert(
                            "!decline:example.test".into(),
                            json!({
                                "invite_state": {
                                    "events": [
                                        {"type": "m.room.name", "content": {"name": "Spam Room"}},
                                        {"type": "m.room.member", "state_key": "@you:example.test", "sender": "@bob:example.test", "content": {"membership": "invite"}}
                                    ]
                                }
                            }),
                        );
                    }
                    let mut join = serde_json::Map::new();
                    for id in joined_srv.lock().unwrap().iter() {
                        join.insert(
                            id.clone(),
                            json!({
                                "state": {"events": [{"type": "m.room.name", "content": {"name": "Design Review"}}]},
                                "timeline": {"events": [], "limited": false},
                                "unread_notifications": {"notification_count": 0}
                            }),
                        );
                    }
                    json!({"next_batch": "s1", "rooms": {"join": join, "invite": invite}})
                } else if let Some(rest) = path.strip_prefix("/_matrix/client/v3/rooms/") {
                    if let Some(room_id) = rest.strip_suffix("/join") {
                        joined_srv.lock().unwrap().push(room_id.to_owned());
                        json!({"room_id": room_id})
                    } else if let Some(room_id) = rest.strip_suffix("/leave") {
                        left_srv.lock().unwrap().push(room_id.to_owned());
                        json!({})
                    } else {
                        json!({})
                    }
                } else {
                    json!({})
                };
                let bytes = serde_json::to_vec(&body).unwrap();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.write_all(&bytes).await;
            });
        }
    });

    let directory = tempfile::tempdir().unwrap();
    let mut app = App::sample().0;
    app.storage_path = directory.path().join("state.json");
    app.loading = false;
    app.demo = false;
    app.store.accounts.clear();
    app.store.conversations.clear();
    let account = uuid::Uuid::new_v4();
    let config = messages_protocols::ConnectionConfig {
        account,
        protocol: messages_core::ProtocolId::new("matrix"),
        label: "Matrix".into(),
        endpoint: server,
        user_id: "@you:example.test".into(),
        rooms: Vec::new(),
        bot: false,
        native_bridge: false,
        managed: None,
    };
    let task = app.install_connection(config, Some("token".into()), false);
    drive(&mut app, task).await;

    let accept_key = messages_core::RoomKey::new(account, "!accept:example.test");
    let decline_key = messages_core::RoomKey::new(account, "!decline:example.test");
    let invited_accept = app.store.room(&accept_key).unwrap();
    assert!(invited_accept.invited);
    assert_eq!(invited_accept.title, "Design Review");
    assert_eq!(invited_accept.invited_by.as_deref(), Some("Alice"));
    let invited_decline = app.store.room(&decline_key).unwrap();
    assert!(invited_decline.invited);
    assert_eq!(invited_decline.title, "Spam Room");

    let task = app.update(Message::RespondInvite(accept_key.clone(), true));
    drive(&mut app, task).await;
    assert_eq!(joined.lock().unwrap().as_slice(), ["!accept:example.test"]);
    assert!(!app.store.room(&accept_key).unwrap().invited);

    let task = app.update(Message::RespondInvite(decline_key.clone(), false));
    drive(&mut app, task).await;
    assert_eq!(left.lock().unwrap().as_slice(), ["!decline:example.test"]);
    assert!(app.store.room(&decline_key).is_none());
}

#[tokio::test]
async fn a_sync_that_repeats_the_last_one_is_not_saved_again() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = files::signal_app(directory.path(), &server).await;
    let key = app.selected.clone().unwrap();
    let mut room = app.store.room(&key).unwrap().clone();
    let mut sync = |room: &messages_core::Conversation| {
        let mut batch = SyncBatch {
            conversations: vec![room.clone()],
            ..Default::default()
        };
        batch.fingerprint = crate::app::sync::fingerprint(&batch);
        let before = app.revision;
        app.apply_sync(key.account, batch);
        app.revision != before
    };
    assert!(sync(&room));
    assert!(!sync(&room));
    room.title = "Renamed".into();
    assert!(sync(&room));
}

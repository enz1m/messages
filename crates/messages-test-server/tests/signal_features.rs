use messages_core::{
    Attachment, Capability, ChatMessage, OutgoingAttachment, ProtocolId, RoomKey, SendRequest,
    fixture,
};
use messages_protocols::{ConnectionConfig, MessageAction, Registry};
use messages_test_server::TestServer;
use serde_json::{Value, json};
use uuid::Uuid;

fn config(server: &TestServer) -> ConnectionConfig {
    ConnectionConfig {
        account: fixture::account_id(0),
        protocol: ProtocolId::new("signal"),
        label: "Signal".into(),
        endpoint: format!("{}/signal", server.url),
        user_id: "you".into(),
        rooms: Vec::new(),
        bot: false,
        native_bridge: false,
        managed: None,
    }
}

fn event(id: u32, envelope: Value) -> Vec<u8> {
    let value = json!({"params":{"account":"you","envelope":envelope}});
    format!("id: {id}\nevent: receive\ndata: {value}\n\n").into_bytes()
}

#[tokio::test]
async fn signal_file_transfers_preserve_bytes_room_identity_and_preflight_bounds() {
    {
        let server = TestServer::start().await.unwrap();
        server.state.lock().unwrap().signal_chunks = Some(vec![(
            0,
            event(
                1,
                json!({
                    "sourceNumber":"+15550100001", "sourceName":"Maya", "dataMessage":{
                        "timestamp":1791510100000_i64,"message":null,
                        "attachments":[{"id":"fixture-file","filename":"report.txt","contentType":"text/plain","size":13}]
                    }
                }),
            ),
        )]);
        let adapter = Registry::default().connect(config(&server), None).unwrap();
        assert!(adapter.capabilities().supports(Capability::AttachFiles));
        let batch = adapter.sync(None).await.unwrap();
        assert_eq!(batch.messages.len(), 1);
        assert_eq!(
            server
                .state
                .lock()
                .unwrap()
                .requests
                .iter()
                .find(|request| request.path.ends_with("/events"))
                .unwrap()
                .last_event
                .as_deref(),
            Some("0")
        );
        let (room, messages) = &batch.messages[0];
        assert!(messages[0].body.is_empty());
        assert_eq!(messages[0].attachments.len(), 1);
        let file = &messages[0].attachments[0];
        assert_eq!(file.name, "report.txt");
        assert_eq!(
            adapter.attachment(room, file).await.unwrap(),
            b"Hello Signal!"
        );
        {
            let state = server.state.lock().unwrap();
            let request = state.requests.last().unwrap();
            assert_eq!(request.body["method"], "getAttachment");
            assert_eq!(request.body["params"]["recipient"], "+15550100001");
            assert_eq!(request.body["params"]["id"], "fixture-file");
        }
        let other = RoomKey::new(Uuid::new_v4(), &room.room);
        assert!(adapter.attachment(&other, file).await.is_err());
        let mut file = file.clone();
        file.bytes = 12;
        assert!(adapter.attachment(room, &file).await.is_err());
        server.state.lock().unwrap().signal_attachment_data = Some("not base64".into());
        file.bytes = 0;
        assert!(adapter.attachment(room, &file).await.is_err());
    }

    {
        let server = TestServer::start().await.unwrap();
        let directory = std::env::temp_dir().join(format!("messages-signal-{}", Uuid::new_v4()));
        tokio::fs::create_dir(&directory).await.unwrap();
        let path = directory.join("report.txt");
        tokio::fs::write(&path, b"Hello Signal!").await.unwrap();
        let request = SendRequest {
            transaction: Uuid::new_v4(),
            room: RoomKey::new(fixture::account_id(0), "+15550100001"),
            body: "A caption".into(),
            reply_to: Some("+15550100001:1791510100000".into()),
            attachments: vec![OutgoingAttachment {
                id: Uuid::new_v4(),
                path,
                name: "report.txt".into(),
                mime: "text/plain".into(),
                bytes: 13,
            }],
        };
        let adapter = Registry::default().connect(config(&server), None).unwrap();
        let sent = adapter.send(&request).await.unwrap();
        assert!(sent.starts_with("you:"));
        {
            let state = server.state.lock().unwrap();
            let params = &state.requests.last().unwrap().body["params"];
            assert_eq!(
                params["attachments"][0],
                "data:text/plain;filename=report.txt;base64,SGVsbG8gU2lnbmFsIQ=="
            );
            assert_eq!(params["message"], "A caption");
            assert_eq!(params["quoteTimestamp"], 1791510100000_i64);
            assert_eq!(params["quoteAuthor"], "+15550100001");
        }
        tokio::fs::remove_dir_all(directory).await.unwrap();
    }

    {
        let server = TestServer::start().await.unwrap();
        server.state.lock().unwrap().signal_chunks = Some(vec![(
            0,
            event(
                1,
                json!({"sourceNumber":"+15550100001","dataMessage":{
                    "timestamp":1791510100000_i64,"groupInfo":{"groupId":"group-fixture","groupName":"Weekend plans"},"attachments":[{"id":"fixture-file","filename":"clip.mp4","contentType":"video/mp4","size":13}]
                }}),
            ),
        )]);
        let adapter = Registry::default().connect(config(&server), None).unwrap();
        let batch = adapter.sync(None).await.unwrap();
        assert_eq!(batch.messages[0].0.room, "group:group-fixture");
        assert_eq!(
            batch
                .conversations
                .iter()
                .find(|room| room.key.room == "group:group-fixture")
                .unwrap()
                .title,
            "Weekend plans"
        );
        adapter
            .attachment(&batch.messages[0].0, &batch.messages[0].1[0].attachments[0])
            .await
            .unwrap();
        let state = server.state.lock().unwrap();
        let params = &state.requests.last().unwrap().body["params"];
        assert_eq!(params["groupId"], "group-fixture");
        assert!(params.get("recipient").is_none());
    }

    {
        let server = TestServer::start().await.unwrap();
        let adapter = Registry::default().connect(config(&server), None).unwrap();
        let file = Attachment {
            id: "file".into(),
            name: "huge.bin".into(),
            mime: "application/octet-stream".into(),
            bytes: messages_core::MAX_ATTACHMENT_BYTES + 1,
            remote_url: None,
        };
        assert!(
            adapter
                .attachment(&RoomKey::new(fixture::account_id(0), "+15550100001"), &file)
                .await
                .is_err()
        );
        assert!(server.state.lock().unwrap().requests.is_empty());
    }
}

#[tokio::test]
async fn signal_features_protected_content_is_not_retained_in_local_history() {
    let server = TestServer::start().await.unwrap();
    let target = 1791510100000_i64;
    server.state.lock().unwrap().signal_chunks = Some(vec![
        (
            0,
            event(
                1,
                json!({"sourceNumber":"+15550100001","dataMessage":{"timestamp":target,"message":"Private text","expiresInSeconds":30,"attachments":[{"id":"private-file","filename":"private.png","size":100}]}}),
            ),
        ),
        (
            0,
            event(
                2,
                json!({"sourceNumber":"+15550100001","dataMessage":{"timestamp":target+1,"message":null,"viewOnce":true,"attachments":[{"id":null,"filename":"private.png"}]}}),
            ),
        ),
        (
            0,
            event(
                3,
                json!({"sourceNumber":"+15550100001","editMessage":{"targetSentTimestamp":target,"dataMessage":{"timestamp":target+2,"message":"Private edited text","expiresInSeconds":30}}}),
            ),
        ),
    ]);
    let adapter = Registry::default().connect(config(&server), None).unwrap();
    let batch = adapter.sync(None).await.unwrap();
    assert_eq!(batch.messages.len(), 2);
    for (_, messages) in &batch.messages {
        assert_eq!(messages[0].body, "Protected message — open it in Signal.");
        assert!(messages[0].attachments.is_empty());
        assert!(messages[0].reply_to.is_none());
    }
    assert!(batch.changes.is_empty());
}

#[tokio::test]
async fn signal_features_a_correction_that_misses_a_recipient_is_reported() {
    let server = TestServer::start().await.unwrap();
    let message = {
        let state = server.state.lock().unwrap();
        let room = &state.store.conversations[0];
        let own = room.messages.iter().find(|message| message.own).unwrap();
        ChatMessage {
            id: format!("you:{}", own.timestamp.timestamp_millis()),
            ..own.clone()
        }
    };
    let room = RoomKey::new(fixture::account_id(0), "+15550100001");
    let adapter = Registry::default().connect(config(&server), None).unwrap();
    for (results, reported) in [
        (vec![json!({"type":"SUCCESS"})], false),
        (
            vec![json!({"type":"SUCCESS"}), json!({"type":"NETWORK_FAILURE"})],
            true,
        ),
    ] {
        server.state.lock().unwrap().signal_results = results;
        for action in [
            MessageAction::Edit {
                message: message.clone(),
                body: "Half past nine".into(),
            },
            MessageAction::Delete {
                message: message.clone(),
            },
        ] {
            assert_eq!(adapter.action(&room, action).await.is_err(), reported);
        }
    }
}

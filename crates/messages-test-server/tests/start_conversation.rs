use messages_core::{ProtocolId, fixture};
use messages_protocols::{AdapterError, ConnectionConfig, Registry};
use messages_test_server::TestServer;

fn config(server: &TestServer, protocol: &str, index: usize) -> ConnectionConfig {
    ConnectionConfig {
        account: fixture::account_id(index),
        protocol: ProtocolId::new(protocol),
        label: protocol.into(),
        endpoint: format!("{}/{protocol}", server.url),
        user_id: "@you:example.test".into(),
        rooms: Vec::new(),
        bot: false,
        native_bridge: false,
        managed: None,
    }
}

#[tokio::test]
async fn start_non_matrix_lookups_and_channel_opens_are_account_scoped() {
    let server = TestServer::start().await.unwrap();
    let registry = Registry::default();
    let signal = registry
        .connect(config(&server, "signal", 0), None)
        .unwrap();
    assert!(
        signal
            .start_conversation("not a phone number")
            .await
            .is_err()
    );
    assert!(server.state.lock().unwrap().requests.is_empty());
    let conversation = signal.start_conversation("+15550100077").await.unwrap();
    assert_eq!(conversation.key.room, "+15550100077");
    assert!(matches!(
        signal.start_conversation("+15550109999").await,
        Err(AdapterError::Configuration(_))
    ));
    for (protocol, index, recipient) in [("whatsapp", 3, "+15550100077")] {
        let mut connection = config(&server, protocol, index);
        connection.account = uuid::Uuid::new_v4();
        let account = connection.account;
        let adapter = registry
            .connect(connection, Some("test-token".into()))
            .unwrap();
        let room = adapter.start_conversation(recipient).await.unwrap();
        assert_eq!(room.key.account, account);
        assert!(room.messages.is_empty());

        assert!(
            server
                .state
                .lock()
                .unwrap()
                .store
                .room(&messages_core::RoomKey::new(
                    fixture::account_id(index),
                    &room.key.room
                ))
                .is_some()
        );
    }
}

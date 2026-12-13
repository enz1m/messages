use messages_core::{ProtocolId, fixture};
use messages_protocols::{ConnectionConfig, Registry};
use messages_test_server::TestServer;
use serde_json::json;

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

fn event(body: &str) -> String {
    let value = json!({"params":{"account":"you","envelope":{"source":"+15550100001","sourceName":"Maya",
        "dataMessage":{"timestamp":1791510100000_i64,"message":body}}}});
    format!("id: 101\r\nevent: receive\r\ndata: {value}\r\n\r\n")
}

#[tokio::test]
async fn signal_stream_retains_partial_events_and_connection_between_sync_windows() {
    let server = TestServer::start().await.unwrap();
    let text = "Café in 東京 — see you there 👋🏽";
    let bytes = event(text).into_bytes();
    let split = bytes.windows(3).position(|b| b == "東".as_bytes()).unwrap() + 1;
    server.state.lock().unwrap().signal_chunks = Some(
        bytes[..split]
            .chunks(1)
            .map(|b| (0, b.to_vec()))
            .chain(
                bytes[split..]
                    .chunks(1)
                    .enumerate()
                    .map(|(i, b)| (if i == 0 { 950 } else { 0 }, b.to_vec())),
            )
            .collect(),
    );
    let adapter = Registry::default().connect(config(&server), None).unwrap();
    let first = adapter.sync(None).await.unwrap();
    assert!(first.messages.is_empty());
    assert_ne!(first.cursor.as_deref(), Some("101"));
    let second = adapter.sync(first.cursor.as_deref()).await.unwrap();
    assert_eq!(second.messages.len(), 1);
    assert_eq!(second.messages[0].1[0].body, text);
    assert_eq!(second.cursor.as_deref(), Some("101"));
    assert_eq!(
        server
            .state
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|request| request.path.ends_with("/events"))
            .count(),
        1
    );
}

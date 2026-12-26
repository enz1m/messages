use chrono::Utc;
use messages_core::{Capability, MessageStore, OutgoingAttachment, fixture};
use uuid::Uuid;

#[test]
fn media_outbox_attachment_only_send_is_durable_and_keeps_retry_identity() {
    let mut store = fixture::sample_store();
    let key = store.conversations[0].key.clone();
    store.accounts[0].capabilities = messages_core::Capabilities::new(Capability::ALL);
    store.room_mut(&key).unwrap().capabilities = messages_core::Capabilities::new(Capability::ALL);
    let file = OutgoingAttachment {
        id: Uuid::new_v4(),
        path: "/private/report.pdf".into(),
        name: "report.pdf".into(),
        mime: "application/pdf".into(),
        bytes: 45,
    };
    store
        .room_mut(&key)
        .unwrap()
        .draft_attachments
        .push(file.clone());
    let request = store
        .queue_with_attachments(&key, String::new(), vec![file], Utc::now())
        .unwrap();
    assert_eq!(request.attachments.len(), 1);
    assert!(store.room(&key).unwrap().draft_attachments.is_empty());
    let snapshot = serde_json::to_vec(&store).unwrap();
    let mut restored: MessageStore = serde_json::from_slice(&snapshot).unwrap();
    let retry = restored.begin_send(request.transaction).unwrap();
    assert_eq!(retry.attachments[0].id, request.attachments[0].id);
    assert_eq!(retry.attachments[0].path, request.attachments[0].path);
    assert!(retry.body.is_empty());
    assert_eq!(
        restored
            .room(&key)
            .unwrap()
            .messages
            .last()
            .unwrap()
            .attachments[0]
            .name,
        "report.pdf"
    );
}

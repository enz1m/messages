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
        .unwrap()
        .remove(0);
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

#[test]
fn media_outbox_files_sent_together_to_matrix_stay_separate_messages() {
    let mut store = fixture::sample_store();
    let key = store
        .conversations
        .iter()
        .find(|room| room.key.account == fixture::account_id(1))
        .unwrap()
        .key
        .clone();
    store.accounts[1].capabilities = messages_core::Capabilities::new(Capability::ALL);
    store.room_mut(&key).unwrap().capabilities = messages_core::Capabilities::new(Capability::ALL);
    let file = |name: &str| OutgoingAttachment {
        id: Uuid::new_v4(),
        path: format!("/private/{name}").into(),
        name: name.into(),
        mime: "application/pdf".into(),
        bytes: 45,
    };
    let sent = store
        .queue_with_attachments(
            &key,
            "Both plans".into(),
            vec![file("first.pdf"), file("second.pdf")],
            Utc::now(),
        )
        .unwrap();
    assert_eq!(sent.len(), 2);
    for (request, id) in sent.iter().zip(["$first", "$second"]) {
        store.begin_send(request.transaction).unwrap();
        store.acknowledge(&key, request.transaction, id.into());
    }
    assert!(store.outbox.is_empty());
    let rows: Vec<_> = store
        .room(&key)
        .unwrap()
        .messages
        .iter()
        .filter(|message| message.id == "$first" || message.id == "$second")
        .map(|message| {
            let names: Vec<_> = message.attachments.iter().map(|file| &*file.name).collect();
            (&*message.id, &*message.body, names)
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("$first", "Both plans", vec!["first.pdf"]),
            ("$second", "", vec!["second.pdf"]),
        ]
    );
}

use super::*;
use enzui_iced_core::activation::lifecycle::StopChoice;

#[tokio::test]
async fn finish_stop_drains_only_queued_messages_and_never_retries_uncertain_work() {
    let directory = tempfile::tempdir().unwrap();
    let server = TestServer::start().await.unwrap();
    let mut app = matrix_app(directory.path(), &server).await;
    let room = app.selected.clone().unwrap();
    let queued = app
        .store
        .queue_message(&room, "Restored queued message".into(), chrono::Utc::now())
        .unwrap();
    let uncertain = app
        .store
        .queue_message(&room, "Never blind retry".into(), chrono::Utc::now())
        .unwrap();
    app.store.begin_send(uncertain.transaction).unwrap();
    app.store.fail_send(
        &room,
        uncertain.transaction,
        messages_core::SendError::Uncertain,
    );
    app.changed();
    let save = app.save();
    drive(&mut app, save).await;
    let window = iced::window::Id::unique();
    app.begin_stop(StopChoice::FinishThenExit, window);
    let task = app.update(Message::CloseRequested(window));
    assert_eq!(drive(&mut app, task).await, [window]);
    assert!(
        !app.store
            .outbox
            .iter()
            .any(|item| item.request.transaction == queued.transaction)
    );
    assert_eq!(
        app.store
            .outbox
            .iter()
            .find(|item| item.request.transaction == uncertain.transaction)
            .unwrap()
            .state,
        OutboxState::Uncertain
    );
    assert_eq!(
        server
            .state
            .lock()
            .unwrap()
            .requests
            .iter()
            .filter(|r| r.method == "PUT" && r.path.contains("/send/"))
            .count(),
        1
    );
}

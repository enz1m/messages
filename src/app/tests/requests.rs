use super::*;

pub(super) async fn complete(app: &mut App, effects: Vec<Action<Message>>) {
    for effect in effects {
        match effect {
            Action::Output(message) => {
                let task = app.update(message);
                drive(app, task).await;
            }
            other => panic!("unexpected request effect: {other:?}"),
        }
    }
}

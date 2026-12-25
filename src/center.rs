//! Messages' enzui-center functions, behind the `center` feature.

use enzui_iced_agent::center::background::{
    BackgroundApp, BackgroundExit, DEFAULT_IDLE_EXIT, Disposition, run as run_background_loop,
};
use enzui_iced_agent::center::task_host::{TaskHost, TaskHostError};
use enzui_iced_agent::center::{
    AppFunction, AppFunctionRegistry, AppMetadata, CenterFailure, CenterHost, CenterOutcome,
    CenterProvision, CenterTurn, ConnectorEvent, ConsentScope, FunctionRisk, FunctionSpec,
    object_schema,
};
use iced::{Subscription, Task, widget::text_editor};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use crate::app::{App, Message};
use crate::desktop_search::room_id;

pub(crate) const CENTER_APP_ID: &str = "dev.enzim.Messages";
pub(crate) const LIST_LIMIT_MAX: usize = 50;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CenterCall {
    ListConversations {
        limit: usize,
    },
    SearchMessages {
        query: String,
        conversation_id: Option<String>,
        limit: usize,
    },
    PrepareSend {
        conversation_id: Option<String>,
        contact: Option<String>,
        body: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareSendArgs {
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    contact: Option<String>,
    body: String,
}

pub(crate) fn registry() -> AppFunctionRegistry<CenterCall> {
    let scopes = vec![
        ConsentScope::Once,
        ConsentScope::Session,
        ConsentScope::Always,
    ];
    let list = FunctionSpec::new(
        "list_conversations",
        "List conversations",
        "Lists conversations in Messages with their stable conversation_id, title, unread count, and archived state.",
        object_schema(
            json!({
                "limit": {"type": "integer", "minimum": 1, "maximum": LIST_LIMIT_MAX}
            }),
            &[],
        ),
        object_schema(
            json!({
                "conversations": {"type": "array", "items": object_schema(json!({
                    "conversation_id": {"type": "string"},
                    "title": {"type": "string"},
                    "unread": {"type": "integer"},
                    "archived": {"type": "boolean"}
                }), &["conversation_id", "title", "unread", "archived"])},
                "total": {"type": "integer"}
            }),
            &["conversations", "total"],
        ),
        FunctionRisk::SensitiveRead,
        scopes.clone(),
    );
    let search = FunctionSpec::new(
        "search_messages",
        "Search messages",
        "Searches message text and sender names across conversations (or within one conversation_id).",
        object_schema(
            json!({
                "query": {"type": "string", "minLength": 1, "maxLength": 200},
                "conversation_id": {"type": "string", "minLength": 1, "maxLength": 512},
                "limit": {"type": "integer", "minimum": 1, "maximum": LIST_LIMIT_MAX}
            }),
            &["query"],
        ),
        object_schema(
            json!({
                "messages": {"type": "array", "items": object_schema(json!({
                    "message_id": {"type": "string"},
                    "conversation_id": {"type": "string"},
                    "conversation_title": {"type": "string"},
                    "sender": {"type": "string"},
                    "body": {"type": "string"},
                    "timestamp": {"type": "string"}
                }), &["message_id", "conversation_id", "conversation_title", "sender", "body", "timestamp"])},
                "total": {"type": "integer"}
            }),
            &["messages", "total"],
        ),
        FunctionRisk::SensitiveRead,
        scopes,
    );
    let prepare = FunctionSpec::new(
        "prepare_send",
        "Prepare a message for the person to send",
        "Opens the conversation (by conversation_id from list_conversations or exact contact title) and prefills a draft message for the person to review and send. Never sends automatically.",
        object_schema(
            json!({
                "conversation_id": {"type": "string", "minLength": 1, "maxLength": 512},
                "contact": {"type": "string", "minLength": 1, "maxLength": 200},
                "body": {"type": "string", "minLength": 1, "maxLength": 8192}
            }),
            &["body"],
        ),
        object_schema(
            json!({
                "conversation_id": {"type": "string"},
                "title": {"type": "string"},
                "state": {"type": "string", "enum": ["awaiting_user"]}
            }),
            &["conversation_id", "title", "state"],
        ),
        FunctionRisk::ExternalSideEffect,
        vec![ConsentScope::Once],
    )
    .required_capabilities(vec![
        enzui_iced_agent::center::review::USER_REVIEW_CAPABILITY.to_owned(),
    ]);
    AppFunctionRegistry::from_functions(vec![
        AppFunction::typed(list, |args: ListArgs| CenterCall::ListConversations {
            limit: args.limit.unwrap_or(30).clamp(1, LIST_LIMIT_MAX),
        })
        .expect("list_conversations spec"),
        AppFunction::typed(search, |args: SearchArgs| CenterCall::SearchMessages {
            query: args.query,
            conversation_id: args.conversation_id,
            limit: args.limit.unwrap_or(20).clamp(1, LIST_LIMIT_MAX),
        })
        .expect("search_messages spec"),
        AppFunction::typed(prepare, |args: PrepareSendArgs| CenterCall::PrepareSend {
            conversation_id: args.conversation_id,
            contact: args.contact,
            body: args.body,
        })
        .expect("prepare_send spec"),
    ])
    .expect("the messages registry is valid")
}

pub(crate) fn metadata() -> AppMetadata {
    AppMetadata {
        id: CENTER_APP_ID.into(),
        name: "Messages".into(),
        description: "Messaging conversations".into(),
        version: env!("CARGO_PKG_VERSION").into(),
    }
}

impl App {
    pub(crate) fn start_center(&mut self) {
        let Some(provision) = CenterProvision::discover(CENTER_APP_ID) else {
            return;
        };
        match CenterHost::spawn(provision, metadata(), registry()) {
            Ok(host) => self.center = Some(host),
            Err(error) => eprintln!("enzim-messages: center connector disabled: {error}"),
        }
    }

    pub(crate) fn center_subscription(&self) -> Subscription<Message> {
        self.center
            .as_ref()
            .map_or_else(Subscription::none, |host| {
                host.subscription(Message::Center)
            })
    }

    pub(crate) fn background_subscription(&self) -> Subscription<Message> {
        self.background_tasks
            .as_ref()
            .map_or_else(Subscription::none, |tasks| {
                tasks.subscription(1, |result| result.unwrap_or(Message::BackgroundTaskRefused))
            })
    }

    /// Continues the windowless process in its first window.
    pub(crate) fn present_task(&mut self) -> Task<Message> {
        self.windowless = false;
        let deferred = self
            .background_tasks
            .as_ref()
            .map_or_else(Task::none, |tasks| tasks.take_deferred());
        Task::batch([deferred, self.restore_accounts()])
    }

    pub(crate) fn center_event(&mut self, event: ConnectorEvent) -> Task<Message> {
        let Some(host) = self.center.as_mut() else {
            return Task::none();
        };
        let CenterTurn::Call(call, request) = host.receive_with_ends(event).turn else {
            return Task::none();
        };
        let (task, outcome) = self.apply_center_call(request);
        if let Some(host) = self.center.as_mut() {
            host.answer(call, outcome);
        }
        task
    }

    fn apply_center_call(&mut self, request: CenterCall) -> (Task<Message>, CenterOutcome) {
        match request {
            CenterCall::ListConversations { limit } => {
                let total = self.store.conversations.len();
                let conversations: Vec<Value> = self
                    .store
                    .conversations
                    .iter()
                    .take(limit)
                    .map(|room| {
                        json!({
                            "conversation_id": room_id(&room.key),
                            "title": room.title,
                            "unread": room.unread,
                            "archived": room.archived,
                        })
                    })
                    .collect();
                (
                    Task::none(),
                    Ok(json!({ "conversations": conversations, "total": total })),
                )
            }
            CenterCall::SearchMessages {
                query,
                conversation_id,
                limit,
            } => {
                let needle = query.trim().to_lowercase();
                if needle.is_empty() {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "invalid_arguments",
                            "search query cannot be empty",
                        )),
                    );
                }
                let mut matched = Vec::new();
                for room in &self.store.conversations {
                    let cid = room_id(&room.key);
                    if let Some(ref filter_cid) = conversation_id
                        && filter_cid != &cid
                    {
                        continue;
                    }
                    for msg in room.messages.iter().rev() {
                        if msg.deleted || !msg.is_readable() {
                            continue;
                        }
                        if msg.body.to_lowercase().contains(&needle)
                            || msg.sender_name.to_lowercase().contains(&needle)
                        {
                            matched.push(json!({
                                "message_id": msg.id,
                                "conversation_id": cid,
                                "conversation_title": room.title,
                                "sender": if msg.sender_name.is_empty() {
                                    msg.sender.clone()
                                } else {
                                    msg.sender_name.clone()
                                },
                                "body": msg.body,
                                "timestamp": msg.timestamp.to_rfc3339(),
                            }));
                        }
                    }
                }
                let total = matched.len();
                matched.truncate(limit);
                (
                    Task::none(),
                    Ok(json!({ "messages": matched, "total": total })),
                )
            }
            CenterCall::PrepareSend {
                conversation_id,
                contact,
                body,
            } => {
                if body.trim().is_empty() {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "invalid_arguments",
                            "message body cannot be empty",
                        )),
                    );
                }
                let idx = if let Some(cid) = conversation_id.as_deref() {
                    self.store
                        .conversations
                        .iter()
                        .position(|room| room_id(&room.key) == cid)
                } else if let Some(name) =
                    contact.as_deref().map(str::trim).filter(|s| !s.is_empty())
                {
                    let matches: Vec<usize> = self
                        .store
                        .conversations
                        .iter()
                        .enumerate()
                        .filter(|(_, room)| room.title.trim().eq_ignore_ascii_case(name))
                        .map(|(i, _)| i)
                        .collect();
                    match matches.as_slice() {
                        [i] => Some(*i),
                        [] => None,
                        _ => {
                            return (
                                Task::none(),
                                Err(CenterFailure::new(
                                    "ambiguous",
                                    "multiple conversations match contact; pass conversation_id from list_conversations",
                                )),
                            );
                        }
                    }
                } else {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "invalid_arguments",
                            "provide conversation_id or contact",
                        )),
                    );
                };
                let Some(idx) = idx else {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "not_found",
                            "no matching conversation found",
                        )),
                    );
                };
                let room = &mut self.store.conversations[idx];
                if !room.draft.trim().is_empty() {
                    return (
                        Task::none(),
                        Err(CenterFailure::new(
                            "busy",
                            "that conversation already has an unsent draft",
                        )),
                    );
                }
                let key = room.key.clone();
                let cid = room_id(&key);
                let title = room.title.clone();
                room.draft = body.clone();
                let stop_prev = self
                    .selected
                    .clone()
                    .filter(|prev| prev != &key)
                    .map_or_else(Task::none, |prev| self.stop_typing(&prev));
                self.selected = Some(key);
                self.show_detail = true;
                self.editing = None;
                self.editor = text_editor::Content::with_text(&body);
                self.changed();
                let save = self.save();
                self.center_present_requested = true;
                (
                    Task::batch([stop_prev, save]),
                    Ok(json!({
                        "conversation_id": cid,
                        "title": title,
                        "state": "awaiting_user",
                    })),
                )
            }
        }
    }
}

struct Background {
    app: App,
    present: bool,
    tasks: Arc<TaskHost<Message>>,
}

impl BackgroundApp for Background {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        if matches!(message, Message::Launched) {
            let chosen = self.app.instance.drain_searches::<()>(None).0;
            if !self.app.instance.drain::<()>(None).0.is_empty() || !chosen.is_empty() {
                self.present = true;
            }
            // Opened once there is a window.
            self.app.desktop_search.chosen.extend(chosen);
            return Task::none();
        }
        let task = self.app.update(message);
        if self.app.center_present_requested {
            self.present = true;
        }
        task
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            self.app.center_subscription(),
            self.app.instance.subscription(|_| Message::Launched),
            self.app.background_subscription(),
        ])
    }

    fn disposition(&self) -> Disposition {
        if self.present || self.app.center_present_requested {
            return Disposition::Present;
        }
        let live_calls = self.app.center.as_ref().map_or(0, CenterHost::live_calls);
        if self.app.loading || live_calls > 0 || self.tasks.has_work() {
            return Disposition::Working;
        }
        // Started for the desktop's Search, there may be no agent connection,
        // and the answer still has to go out.
        Disposition::Idle
    }

    fn wake_at(&self) -> Option<Instant> {
        let deadline = self.app.center.as_ref()?.next_deadline()?;
        let wait = deadline
            .duration_since(SystemTime::now())
            .unwrap_or_default();
        Some(Instant::now() + wait)
    }

    fn wake(&mut self) -> Task<Message> {
        if let Some(host) = self.app.center.as_mut() {
            let _ = host.poll_ended();
        }
        Task::none()
    }

    fn refused(&mut self, _error: TaskHostError) -> Task<Message> {
        Task::none()
    }
}

pub(crate) fn run_background(
    instance: enzui_iced_widgets::single_instance::SingleInstance,
) -> Result<Option<App>, String> {
    let tasks =
        Arc::new(TaskHost::spawn().map_err(|error| format!("task host did not start: {error}"))?);
    let (mut app, boot) = App::new();
    app.windowless = true;
    app.background_tasks = Some(Arc::clone(&tasks));
    app.start_center();
    app.instance = instance;
    app.serve_search();
    match run_background_loop(
        Background {
            app,
            present: false,
            tasks: Arc::clone(&tasks),
        },
        boot,
        &tasks,
        DEFAULT_IDLE_EXIT,
    )
    .map_err(|error| error.to_string())?
    {
        BackgroundExit::Present(bg) => Ok(Some(bg.app)),
        BackgroundExit::Idle(mut bg) | BackgroundExit::Exit(mut bg) => {
            if let Some(host) = bg.app.center.take() {
                host.shutdown();
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_registry_exposes_flat_schemas_and_user_review_on_prepare_send() {
        let reg = registry();
        for id in ["list_conversations", "search_messages", "prepare_send"] {
            let desc = reg.descriptor(id).expect("registered");
            assert!(desc.input_schema.get("oneOf").is_none());
        }
        let prep = reg.descriptor("prepare_send").expect("prepare_send");
        assert_eq!(prep.risk, FunctionRisk::ExternalSideEffect);
        assert_eq!(prep.allowed_consent, vec![ConsentScope::Once]);
        assert!(
            prep.required_capabilities
                .iter()
                .any(|c| c == enzui_iced_agent::center::review::USER_REVIEW_CAPABILITY)
        );
    }
}

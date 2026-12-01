//! One-hop child-to-parent lifecycle propagation and idle panel release on Delivered.
use crate::collab::runtime::Runtime;
use crate::core::{escape_json, AppendRequest, Record, Room, RUNTIME_AUTHOR};
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};

pub(super) fn handle_progress<R: Runtime>(
    store: &Store,
    runtime: &R,
    room: &Room,
    record: &Record,
) -> Result<()> {
    let Some(parent_id) = room.parent.as_deref() else {
        return Ok(());
    };
    if record.author == RUNTIME_AUTHOR {
        return Ok(());
    }
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(record.content.get()) else {
        return Ok(());
    };
    if obj
        .get("mentions")
        .and_then(Value::as_array)
        .is_some_and(|m| !m.is_empty())
    {
        return Ok(());
    }
    let Some(stage) = obj.get("room_progress").and_then(Value::as_str) else {
        return Ok(());
    };
    if !matches!(stage, "delivered" | "reopened") {
        return Ok(());
    }
    let text = obj
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if text.is_empty() {
        return Ok(());
    }

    if let Some(parent) = store.get_room(parent_id)? {
        let mut payload = json!({
            "type": "child_progress",
            "child_room": room.id,
            "child_title": room.title,
            "source_seq": record.seq,
            "progress": stage,
            "text": text,
        });
        if let Some(coord) = parent.coordinator.as_deref() {
            payload["mentions"] = json!([coord]);
        }
        let content = escape_json(serde_json::to_string(&payload)?);
        let key = format!("propagate:{}:{}", room.id, record.seq);
        store.append(
            &parent.id,
            AppendRequest {
                author: RUNTIME_AUTHOR,
                content: &content,
                idempotency_key: &key,
                allow_runtime_author: true,
            },
        )?;
    }

    if stage == "delivered" {
        let _ = runtime.stop_room(&room.id);
        store.clear_room_active_panels(&room.id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Dispatcher;
    use crate::collab::panel_name;
    use crate::collab::runtime::{PanelStatus, Runtime, SubmitResult};
    use crate::core::{AppendRequest, Bot};
    use crate::store::dispatch_db::DeliveryState;
    use crate::store::Store;
    use anyhow::Result;
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;

    struct MockRuntime {
        statuses: RefCell<BTreeMap<String, PanelStatus>>,
        calls: RefCell<Vec<String>>,
    }

    impl MockRuntime {
        fn new() -> Self {
            Self {
                statuses: RefCell::new(BTreeMap::new()),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl Runtime for MockRuntime {
        fn status(&self, panel: &str) -> Result<PanelStatus> {
            Ok(self
                .statuses
                .borrow()
                .get(panel)
                .copied()
                .unwrap_or(PanelStatus::Missing))
        }
        fn launch(&self, panel: &str, room_id: &str, bot: &Bot, _: &Path) -> Result<()> {
            self.calls
                .borrow_mut()
                .push(format!("launch:{room_id}:{}", bot.id));
            self.statuses
                .borrow_mut()
                .insert(panel.to_owned(), PanelStatus::Idle);
            Ok(())
        }
        fn stop(&self, panel: &str) -> Result<()> {
            self.calls.borrow_mut().push(format!("stop:{panel}"));
            self.statuses.borrow_mut().remove(panel);
            Ok(())
        }
        fn stop_room(&self, room_id: &str) -> Result<Vec<String>> {
            self.calls.borrow_mut().push(format!("stop_room:{room_id}"));
            self.statuses.borrow_mut().clear();
            Ok(vec![])
        }
        fn submit(&self, panel: &str, task: &str, _: PanelStatus) -> Result<SubmitResult> {
            self.calls.borrow_mut().push(format!(
                "submit:{panel}:{}",
                task.lines().next().unwrap_or("")
            ));
            self.statuses
                .borrow_mut()
                .insert(panel.to_owned(), PanelStatus::Working);
            Ok(SubmitResult {
                accepted: true,
                started: Some(true),
                pending: false,
            })
        }
    }

    #[test]
    fn one_hop_propagation_self_wake_and_delivered_release() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Coord", &["pi".into()]).unwrap();
        let grand = store
            .create_room("Root", None, std::slice::from_ref(&bot.id), Some(&bot.id))
            .unwrap();
        let parent = store
            .create_room(
                "Proj",
                Some(&grand.id),
                std::slice::from_ref(&bot.id),
                Some(&bot.id),
            )
            .unwrap();
        let child = store
            .create_room(
                "Task",
                Some(&parent.id),
                std::slice::from_ref(&bot.id),
                None,
            )
            .unwrap();

        let dispatcher = Dispatcher {
            store: store.clone(),
            runtime: MockRuntime::new(),
        };

        // @self wake from parent -> child works normally.
        let assign = format!(r#"{{"text":"do it","mentions":["{}"]}}"#, bot.id);
        store
            .append(
                &child.id,
                AppendRequest {
                    author: &bot.id,
                    content: &assign,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        dispatcher.pump().unwrap();
        assert!(dispatcher
            .runtime
            .calls
            .borrow()
            .iter()
            .any(|c| c.starts_with(&format!("launch:{}", child.id))));

        // Child delivers -> propagates one hop to parent (not grand!), stops child room, clears active_panels.
        let panel = panel_name(store.root(), &child.id, &bot.id).unwrap();
        dispatcher
            .runtime
            .statuses
            .borrow_mut()
            .insert(panel.clone(), PanelStatus::Done);
        store
            .append(
                &child.id,
                AppendRequest {
                    author: &bot.id,
                    content: r#"{"text":"done","room_progress":"delivered"}"#,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        dispatcher.pump().unwrap();
        assert_eq!(store.read(&parent.id, 0, None).unwrap().len(), 1);
        assert_eq!(store.read(&grand.id, 0, None).unwrap().len(), 0);
        assert!(!store.is_active_panel(&child.id, &bot.id).unwrap());

        // Unexpected disappearance while active triggers unknown.
        store
            .append(
                &child.id,
                AppendRequest {
                    author: "owner",
                    content: r#"{"text":"reopen","room_progress":"reopened"}"#,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        store
            .append(
                &child.id,
                AppendRequest {
                    author: "owner",
                    content: &assign,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        dispatcher.pump().unwrap();
        assert!(store.is_active_panel(&child.id, &bot.id).unwrap());
        dispatcher.runtime.statuses.borrow_mut().remove(&panel);
        store
            .append(
                &child.id,
                AppendRequest {
                    author: "owner",
                    content: &assign,
                    idempotency_key: "",
                    allow_runtime_author: false,
                },
            )
            .unwrap();
        dispatcher.pump().unwrap();
        let unknown = dispatcher
            .deliveries(Some(&child.id))
            .unwrap()
            .into_iter()
            .any(|d| d.state == DeliveryState::Unknown);
        assert!(unknown);
    }
}

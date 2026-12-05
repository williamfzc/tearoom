//! One-hop child-to-parent lifecycle propagation and idle panel release on Delivered.
use super::idle;
use crate::collab::panel_name;
use crate::collab::progress::{project_progress, ProgressStage};
use crate::collab::runtime::{PanelStatus, Runtime};
use crate::core::{escape_json, AppendRequest, Record, Room, RUNTIME_AUTHOR};
use crate::store::Store;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(super) fn handle_progress(store: &Store, room: &Room, record: &Record) -> Result<()> {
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
    if !matches!(stage, "delivered" | "canceled" | "reopened") {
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
            "type": crate::core::CHILD_PROGRESS_TYPE,
            "child_room": room.id,
            "child_number": room.number,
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

    Ok(())
}

/// Stops a closed task Room's panels once nothing is in flight and no panel is
/// still working or blocked; the rows go only once hc confirmed the kill.
pub(super) fn release_delivered_idle_panels<R: Runtime>(store: &Store, runtime: &R) -> Result<()> {
    let rows = store.list_active_panels()?;
    let mut active: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (room, bot) in &rows {
        active.entry(room.as_str()).or_default().push(bot.as_str());
    }
    for (room_id, bots) in active {
        let Some(room) = store.get_room(room_id)? else {
            continue;
        };
        if room.parent.is_none() {
            continue;
        }
        let records = store.read(room_id, 0, None)?;
        if !matches!(
            project_progress(true, &records, &room.roster).map(|p| p.stage),
            Some(ProgressStage::Delivered | ProgressStage::Canceled)
        ) {
            continue;
        }
        if idle::in_flight(store, Some(room_id))? {
            continue;
        }
        let busy = bots
            .iter()
            .map(|bot| panel_name(store.root(), room_id, bot))
            .collect::<Result<Vec<_>>>()?
            .iter()
            .any(|panel| {
                matches!(
                    runtime.status(panel),
                    Ok(PanelStatus::Working | PanelStatus::Blocked)
                )
            });
        if !busy {
            idle::release_room(store, runtime, room_id)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::mock_runtime::MockRuntime;
    use super::super::Dispatcher;
    use crate::collab::panel_name;
    use crate::collab::runtime::PanelStatus;
    use crate::core::AppendRequest;
    use crate::store::dispatch_db::DeliveryState;
    use crate::store::Store;

    #[test]
    fn one_hop_propagation_self_wake_and_delivered_release() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_or_init(dir.path()).unwrap();
        let bot = store.create_bot("Coord", &["pi".into()]).unwrap();
        let grand = store
            .create_room(
                "Root",
                None,
                std::slice::from_ref(&bot.id),
                Some(&bot.id),
                &[],
            )
            .unwrap();
        let parent = store
            .create_room(
                "Proj",
                Some(&grand.id),
                std::slice::from_ref(&bot.id),
                Some(&bot.id),
                &[],
            )
            .unwrap();
        let child = store
            .create_room(
                "Task",
                Some(&parent.id),
                std::slice::from_ref(&bot.id),
                None,
                &[],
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

        // Delivered mid-turn while Working/Submitted must NOT kill panel prematurely; releases once Done.
        let panel = panel_name(store.root(), &child.id, &bot.id).unwrap();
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
        assert!(store.is_active_panel(&child.id, &bot.id).unwrap());
        dispatcher
            .runtime
            .statuses
            .borrow_mut()
            .insert(panel.clone(), PanelStatus::Done);
        dispatcher.pump().unwrap();
        assert!(!store.is_active_panel(&child.id, &bot.id).unwrap());
        assert!(dispatcher
            .deliveries(Some(&child.id))
            .unwrap()
            .iter()
            .all(|d| d.state == DeliveryState::Completed));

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

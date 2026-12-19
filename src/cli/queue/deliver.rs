//! Follow-up delivery, coalesced steer, and interrupt-and-send subcommands
//! for staged Project and Task queues.
use crate::cli::{open_store, parse, print_json, refuse_worker, require};
use crate::collab::follow_up;
use crate::store::staged_queue::{PoppedStaged, QueueScope};
use crate::store::Store;
use anyhow::{Context, Result};
use serde_json::json;

pub(super) fn send_now(scope: QueueScope, raw: &[String]) -> Result<()> {
    let Some((store, existing)) =
        super::parse_id_cmd(scope, raw, "send-now", "send queued messages immediately")?
    else {
        return Ok(());
    };
    let popped = store.send_now_staged_message(&existing.id)?;
    let bots = popped.staged.target_bots.clone();
    if !bots.is_empty() {
        let seq = popped.record.seq;
        crate::cli::service::activate(store.root()).with_context(|| {
            format!("Record e{seq} is saved but the local service did not start")
        })?;
    }
    let receipt = deliver_follow_up(&store, scope, &popped.staged.scope_id, &bots);
    print_json(&json!({
        "id": popped.staged.id, "record": popped.record,
        "followUpDelivered": receipt.nudged, "followUpStatus": receipt.status,
        "followUpQueuedForPump": receipt.queued_for_pump, "followUpRejected": receipt.rejected,
    }))
}

pub(super) fn steer_all(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(raw, &[flag], &[])?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue steer --{flag} <{flag}>"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("steer queued messages")?;
    require(a.get(flag), &format!("--{flag}"))?;
    let store = open_store()?;
    let popped = store.send_now_staged_scope(scope, a.get(flag))?;
    let scope_id = popped
        .first()
        .map(|p| p.staged.scope_id.clone())
        .unwrap_or_else(|| a.get(flag).to_owned());
    let bots = unique_bots(&popped);
    if !bots.is_empty() {
        crate::cli::service::activate(store.root())
            .context("Records are saved but the local service did not start")?;
    }
    let receipt = deliver_follow_up(&store, scope, &scope_id, &bots);
    let ids: Vec<_> = popped.iter().map(|p| &p.staged.id).collect();
    let records: Vec<_> = popped.iter().map(|p| &p.record).collect();
    print_json(&json!({
        "ids": ids, "records": records,
        "followUpDelivered": receipt.nudged, "followUpStatus": receipt.status,
        "followUpQueuedForPump": receipt.queued_for_pump, "followUpRejected": receipt.rejected,
    }))
}

pub(super) fn interrupt_send(scope: QueueScope, raw: &[String]) -> Result<()> {
    let flag = scope.as_str();
    let a = parse(raw, &[flag, "id"], &[])?;
    if a.help(&format!(
        "Usage: tearoom {flag} queue interrupt-send (--id <id> | --{flag} <{flag}>)"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("interrupt and send queued messages")?;
    let store = open_store()?;
    let popped = if let Some(id) = a.values.get("id").filter(|s| !s.trim().is_empty()) {
        vec![store.send_now_staged_message(&super::load_scoped(&store, scope, id)?.id)?]
    } else {
        require(a.get(flag), &format!("--{flag}"))?;
        store.send_now_staged_scope(scope, a.get(flag))?
    };
    let scope_id = popped
        .first()
        .map(|p| p.staged.scope_id.clone())
        .unwrap_or_else(|| a.get(flag).to_owned());
    let bots = unique_bots(&popped);
    let receipt = if bots.is_empty() {
        follow_up::InterruptReceipt::default()
    } else {
        let res = crate::cli::hc_runtime(&store).and_then(|runtime| match scope {
            QueueScope::Project => follow_up::interrupt_project(&store, &runtime, &scope_id, &bots),
            QueueScope::Task => follow_up::interrupt_task(&store, &runtime, &bots),
        });
        let receipt = res.unwrap_or_else(|err| {
            eprintln!("interrupt not delivered: {err:#}");
            follow_up::InterruptReceipt {
                queued_for_pump: bots.len(),
                delivery_status: "queued_for_pump",
                ..Default::default()
            }
        });
        crate::cli::service::activate(store.root())
            .context("Records are saved but the local service did not start")?;
        receipt
    };
    let ids: Vec<_> = popped.iter().map(|p| &p.staged.id).collect();
    let records: Vec<_> = popped.iter().map(|p| &p.record).collect();
    print_json(&json!({
        "ids": ids, "records": records, "interrupted": receipt.interrupted,
        "interruptOutcomes": receipt.outcomes, "queuedForPump": receipt.queued_for_pump,
        "deliveryStatus": receipt.delivery_status,
    }))
}

fn unique_bots(popped: &[PoppedStaged]) -> Vec<String> {
    let mut bots = Vec::new();
    for item in popped {
        for bot in &item.staged.target_bots {
            if !bots.contains(bot) {
                bots.push(bot.clone());
            }
        }
    }
    bots
}

fn deliver_follow_up(
    store: &Store,
    scope: QueueScope,
    scope_id: &str,
    bots: &[String],
) -> follow_up::FollowUpReceipt {
    if bots.is_empty() {
        return follow_up::FollowUpReceipt::from_counts(0, 0, 0);
    }
    let res = crate::cli::hc_runtime(store).and_then(|runtime| match scope {
        QueueScope::Project => follow_up::deliver_project(store, &runtime, scope_id, bots),
        QueueScope::Task => {
            let task = store.resolve_task(scope_id)?;
            follow_up::deliver_task(store, &runtime, &task, bots)
        }
    });
    res.unwrap_or_else(|err| {
        eprintln!("follow-up not delivered: {err:#}");
        follow_up::FollowUpReceipt::from_counts(0, bots.len(), 0)
    })
}

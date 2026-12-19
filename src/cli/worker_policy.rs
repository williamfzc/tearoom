//! Worker admission policy CLI surface (`tearoom worker policy`).
//! Reads and updates workspace Worker access rules stored in Store.
use super::{author, open_store, parse, print_json, refuse_worker, Args};
use crate::core::{AppendRequest, OWNER_AUTHOR};
use crate::store::worker_policy::{canonical_agent, WorkerPolicy, WorkerPolicyPatch};
use anyhow::{anyhow, bail, Result};
use serde_json::json;

const SET_USAGE: &str = "Usage: tearoom worker policy set (--json '<json>' | [--default-agent <agent>] [--priority <agent,...>] [--allow <agent>...] [--deny <agent>...] [--model <agent>=<model>...] [--allow-custom-command <true|false>] [--worktree-prompt <true|false>]) [--as owner]";
const REQUEST_USAGE: &str = "Usage: tearoom worker policy request (--task <task> | --project <project>) [--allow <agent>...] [--deny <agent>...] [--default-agent <agent>] [--model <agent>=<model>...] [--reason <text>] [--as <author>] [--idempotency-key <key>]";

pub(super) fn policy(raw: &[String]) -> Result<()> {
    let Some((action, rest)) = raw.split_first() else {
        return show_policy(&open_store()?);
    };
    match action.as_str() {
        "show" if rest.is_empty() => show_policy(&open_store()?),
        "set" => policy_set(rest),
        "request" => policy_request(rest),
        _ => bail!(
            "Usage: tearoom worker policy [show|set (...)|request (--task <task> | --project <project>) ...]"
        ),
    }
}

fn show_policy(store: &crate::store::Store) -> Result<()> {
    let policy = store.worker_policy()?;
    let cooldowns = store.active_agent_cooldowns()?;
    let mut value = serde_json::to_value(&policy)?;
    if !cooldowns.is_empty() {
        if let Some(obj) = value.as_object_mut() {
            obj.insert("cooldowns".into(), serde_json::to_value(&cooldowns)?);
            if let Some(recommended) = policy.preferred_available_agent(&cooldowns) {
                obj.insert("recommendedAgent".into(), serde_json::json!(recommended));
            }
        }
    }
    print_json(&value)
}

fn policy_set(raw: &[String]) -> Result<()> {
    let flags = [
        "json",
        "as",
        "default-agent",
        "priority",
        "allow",
        "deny",
        "model",
        "allow-custom-command",
        "worktree-prompt",
    ];
    let a = parse(raw, &flags, &[])?;
    if a.help(SET_USAGE) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("change the Worker policy")?;
    let has_json = a.values.contains_key("json");
    let has_patch = [
        "default-agent",
        "priority",
        "allow-custom-command",
        "worktree-prompt",
    ]
    .iter()
    .any(|k| a.values.contains_key(*k))
        || ["allow", "deny", "model"]
            .iter()
            .any(|k| a.repeated.contains_key(*k));
    if has_json == has_patch {
        bail!(if has_json {
            "--json cannot be combined with partial policy flags"
        } else {
            "provide --json or at least one policy flag"
        });
    }
    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    if actor != OWNER_AUTHOR {
        bail!("only owner can change the Worker policy");
    }
    let mut policy: WorkerPolicy = if has_json {
        serde_json::from_str(a.get("json"))?
    } else {
        let mut current = store.worker_policy()?;
        apply_policy_flags(&mut current, &a)?;
        current
    };
    store.save_worker_policy(&mut policy, &actor)?;
    print_json(&policy)
}

fn policy_request(raw: &[String]) -> Result<()> {
    if raw
        .iter()
        .any(|arg| arg == "--allow-custom-command" || arg.starts_with("--allow-custom-command="))
    {
        bail!("--allow-custom-command cannot be requested via approval card; only owner may set it directly");
    }
    let flags = [
        "task",
        "project",
        "allow",
        "deny",
        "default-agent",
        "model",
        "reason",
        "as",
        "idempotency-key",
    ];
    let a = parse(raw, &flags, &[])?;
    if a.help(REQUEST_USAGE) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("request a Worker policy change")?;
    let has_task = a.values.contains_key("task");
    let has_project = a.values.contains_key("project");
    if has_task == has_project {
        bail!("provide exactly one of --task or --project");
    }
    let normalize_canonical = |raw: &str, flag: &str| -> Result<String> {
        let trimmed = raw.trim();
        canonical_agent(trimmed)
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("{flag} must name a canonical built-in Worker Agent, got {trimmed:?}"))
    };
    let mut patch = WorkerPolicyPatch::default();
    for v in a.repeated.get("allow").into_iter().flatten() {
        patch.allow.push(normalize_canonical(v, "--allow")?);
    }
    for v in a.repeated.get("deny").into_iter().flatten() {
        patch.deny.push(normalize_canonical(v, "--deny")?);
    }
    for v in a.repeated.get("model").into_iter().flatten() {
        let (agent, model) = v
            .split_once('=')
            .ok_or_else(|| anyhow!("--model expects <agent>=<model> (use <agent>= to clear)"))?;
        let model = model.trim();
        patch.models.insert(
            normalize_canonical(agent, "--model")?,
            (!model.is_empty()).then(|| model.to_owned()),
        );
    }
    if let Some(v) = a.values.get("default-agent") {
        patch.default_agent = Some(normalize_canonical(v, "--default-agent")?);
    }

    let store = open_store()?;
    let actor = author(&store, a.values.get("as").map(String::as_str))?;
    // Validate against a copy of current policy before posting the Ask.
    let mut candidate = store.worker_policy()?;
    patch.validate_and_apply(&mut candidate)?;

    let content = patch
        .build_ask_record(a.values.get("reason").map(String::as_str))
        .to_string();
    let req = AppendRequest {
        author: &actor,
        content: &content,
        idempotency_key: a.get("idempotency-key"),
        allow_runtime_author: false,
    };
    let (scope, scope_id, record) = if has_task {
        let task = store.resolve_task(a.get("task"))?;
        let record = store.append_task_comment(&task.id, req, &[])?;
        ("task", task.id, record)
    } else {
        let project = store.resolve_project(a.get("project"))?;
        let record = store.append_project(&project.id, req)?;
        ("project", project.id, record)
    };
    print_json(&json!({
        "scope": scope,
        "scopeId": scope_id,
        "record": record,
        "policyRequest": patch,
    }))
}

fn apply_policy_flags(policy: &mut WorkerPolicy, a: &Args) -> Result<()> {
    let normalize = |raw: &str, flag: &str| -> Result<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            bail!("{flag} requires a non-empty agent name");
        }
        Ok(canonical_agent(trimmed).unwrap_or(trimmed).to_owned())
    };
    let bool_flag = |key: &str| -> Result<Option<bool>> {
        a.values
            .get(key)
            .map(|v| {
                v.trim()
                    .parse::<bool>()
                    .map_err(|_| anyhow!("--{key} must be true or false"))
            })
            .transpose()
    };
    for v in a.repeated.get("allow").into_iter().flatten() {
        policy
            .agents
            .entry(normalize(v, "--allow")?)
            .or_default()
            .allowed = true;
    }
    for v in a.repeated.get("deny").into_iter().flatten() {
        policy
            .agents
            .entry(normalize(v, "--deny")?)
            .or_default()
            .allowed = false;
    }
    for v in a.repeated.get("model").into_iter().flatten() {
        let (agent, model) = v
            .split_once('=')
            .ok_or_else(|| anyhow!("--model expects <agent>=<model> (use <agent>= to clear)"))?;
        let model = model.trim();
        policy
            .agents
            .entry(normalize(agent, "--model")?)
            .or_default()
            .model = (!model.is_empty()).then(|| model.to_owned());
    }
    if let Some(v) = a.values.get("priority") {
        policy.priority = v.split(',').map(|id| id.trim().to_owned()).collect();
    }
    if let Some(v) = a.values.get("default-agent") {
        let mut seen = std::collections::HashSet::new();
        if policy.priority.iter().any(|id| !seen.insert(id)) {
            bail!("duplicate priority Agent");
        }
        let id = normalize(v, "--default-agent")?;
        if !policy.agents.get(&id).is_some_and(|rule| rule.allowed) {
            bail!("--default-agent must name an enabled Worker Agent");
        }
        policy.priority.retain(|entry| entry != &id);
        policy.priority.insert(0, id);
    }
    if let Some(v) = bool_flag("allow-custom-command")? {
        policy.allow_custom_command = v;
    }
    if let Some(v) = bool_flag("worktree-prompt")? {
        policy.worktree_prompt = v;
    }
    Ok(())
}

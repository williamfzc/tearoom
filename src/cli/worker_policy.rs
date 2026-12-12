//! Worker admission policy CLI surface (`tearoom worker policy`).
//! Reads and updates workspace Worker access rules stored in Store.
use super::{author, open_store, parse, print_json, refuse_worker, Args};
use crate::core::OWNER_AUTHOR;
use crate::store::worker_policy::{canonical_agent, WorkerPolicy};
use anyhow::{anyhow, bail, Result};

const SET_USAGE: &str = "Usage: tearoom worker policy set (--json '<json>' | [--default-agent <agent>] [--priority <agent,...>] [--allow <agent>...] [--deny <agent>...] [--model <agent>=<model>...] [--allow-custom-command <true|false>] [--worktree-prompt <true|false>]) [--as owner]";

pub(super) fn policy(raw: &[String]) -> Result<()> {
    let Some((action, rest)) = raw.split_first() else {
        return show_policy(&open_store()?);
    };
    match action.as_str() {
        "show" if rest.is_empty() => show_policy(&open_store()?),
        "set" => policy_set(rest),
        _ => bail!(
            "Usage: tearoom worker policy [show|set (--json <json> | --default-agent <agent> | --priority <agent,...> | --allow <agent> | --deny <agent> | --model <agent>=<model> | --allow-custom-command <true|false> | --worktree-prompt <true|false>) [--as owner]]"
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

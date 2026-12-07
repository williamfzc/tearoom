//! First-class `tearoom wake` command surface over Project Wake Records
//! (docs/architecture/wakes.md, docs/reference/cli.md). Adds no entity and no
//! side ledger: every mutation appends one validated Project Record.
use super::project_write::json_form_content;
use super::workers::resolve_agent_command;
use super::{author, open_store, parse, parse_seq, print_json, refuse_worker, require, split_refs};
use crate::collab::dispatch::open_wake_entries;
use crate::collab::wake_records::project_open_wakes;
use crate::core::{AppendRequest, Record};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Map, Value};

pub(super) fn wake_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        bail!("Usage: tearoom wake <create|list|show|pause|resume|trigger|cancel>")
    };
    match action.as_str() {
        "-h" | "--help" | "help" => {
            println!("Usage: tearoom wake <create|list|show|pause|resume|trigger|cancel>");
            Ok(())
        }
        "create" => create(rest),
        "list" => list(rest),
        "show" => show(rest),
        "pause" => control(rest, "pause"),
        "resume" => control(rest, "resume"),
        "trigger" => control(rest, "trigger"),
        "cancel" => cancel(rest),
        _ => bail!("unknown wake command {action:?}"),
    }
}

fn create(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &[
            "project",
            "text",
            "at",
            "in",
            "every",
            "cron",
            "tz",
            "to",
            "task",
            "run",
            "run-arg",
            "run-cwd",
            "when",
            "timeout-secs",
            "until",
            "worker-agent",
            "worker-model",
            "worker-command",
            "worker-arg",
            "worker-prompt",
            "worker-cwd",
            "notify",
            "as",
            "idempotency-key",
        ],
        &["once"],
    )?;
    if a.help(
        "Usage: tearoom wake create --project <p> --text <t> (--at <rfc3339> | --in <secs> | --every <secs> [--at <rfc3339>] | --cron <expr> [--tz <iana>]) (--to @<bot>... | --worker-agent <preset> [--worker-model <m>] --worker-prompt <p> | --worker-command <prog> [--worker-arg <arg>...] --worker-prompt <p>) [--task <t>] [--run <prog> [--run-arg <arg>...] [--run-cwd <dir>] [--when <success|failure>] [--timeout-secs <n>]] [--once] [--until <rfc3339>] [--notify <always|on_failure|never>]",
    ) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("create Wakes")?;
    require(a.get("project"), "--project")?;
    require(a.get("text"), "--text")?;

    let mut wake = Map::new();
    if !a.get("to").is_empty() {
        wake.insert("to".into(), json!(split_refs(a.get("to"))));
    }
    if !a.get("task").is_empty() {
        wake.insert("task".into(), json!(a.get("task")));
    }
    if !a.get("at").is_empty() {
        wake.insert("at".into(), json!(a.get("at")));
    }
    if !a.get("in").is_empty() {
        let secs: i64 = a
            .get("in")
            .parse()
            .map_err(|_| anyhow!("--in must be a whole number of seconds"))?;
        wake.insert("in".into(), json!(secs));
    }
    if !a.get("every").is_empty() {
        let secs: i64 = a
            .get("every")
            .parse()
            .map_err(|_| anyhow!("--every must be a whole number of seconds"))?;
        wake.insert("every".into(), json!(secs));
    }
    if !a.get("cron").is_empty() {
        wake.insert("cron".into(), json!(a.get("cron")));
    }
    if !a.get("tz").is_empty() {
        wake.insert("tz".into(), json!(a.get("tz")));
    }
    if a.switches.contains("once") {
        wake.insert("once".into(), Value::Bool(true));
    }
    if !a.get("when").is_empty() {
        wake.insert("when".into(), json!(a.get("when")));
    }
    if !a.get("until").is_empty() {
        wake.insert("until".into(), json!(a.get("until")));
    }
    if !a.get("run").is_empty() {
        let mut cmd = vec![a.get("run").to_owned()];
        cmd.extend(a.repeated.get("run-arg").cloned().unwrap_or_default());
        let mut run = Map::new();
        run.insert("command".into(), json!(cmd));
        if !a.get("run-cwd").is_empty() {
            run.insert("cwd".into(), json!(a.get("run-cwd")));
        }
        if !a.get("timeout-secs").is_empty() {
            let secs: i64 = a
                .get("timeout-secs")
                .parse()
                .map_err(|_| anyhow!("--timeout-secs must be a whole number of seconds"))?;
            run.insert("timeout_secs".into(), json!(secs));
        }
        wake.insert("run".into(), Value::Object(run));
    }
    if !a.get("worker-agent").is_empty() || !a.get("worker-command").is_empty() {
        if !a.get("worker-agent").is_empty() && !a.get("worker-command").is_empty() {
            bail!("provide either --worker-agent or --worker-command, not both");
        }
        require(a.get("worker-prompt"), "--worker-prompt")?;
        let command = if !a.get("worker-agent").is_empty() {
            resolve_agent_command(a.get("worker-agent"), a.get("worker-model"))?
        } else {
            let mut c = vec![a.get("worker-command").to_owned()];
            c.extend(a.repeated.get("worker-arg").cloned().unwrap_or_default());
            c
        };
        let mut worker = Map::new();
        worker.insert("command".into(), json!(command));
        worker.insert("prompt".into(), json!(a.get("worker-prompt")));
        if !a.get("worker-cwd").is_empty() {
            worker.insert("cwd".into(), json!(a.get("worker-cwd")));
        }
        if !a.get("notify").is_empty() {
            worker.insert("notify".into(), json!(a.get("notify")));
        }
        wake.insert("worker".into(), Value::Object(worker));
    }
    let payload = json!({"text": a.get("text"), "wake": Value::Object(wake)});
    let record = append_json(
        a.get("project"),
        a.values.get("as").map(String::as_str),
        &payload.to_string(),
        a.get("idempotency-key"),
    )?;
    print_json(&record)
}

fn list(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project"], &["all"])?;
    if a.help("Usage: tearoom wake list [--project <project>] [--all]") {
        return Ok(());
    }
    a.no_positional()?;
    let store = open_store()?;
    let projects = if a.get("project").is_empty() {
        store.list_projects(None)?
    } else {
        vec![store.resolve_project(a.get("project"))?]
    };
    let include_all = a.switches.contains("all");
    for project in projects {
        let records = store.read_project(&project.id, 0, None)?;
        let runs = store.list_wake_runs(Some(&project.id))?;
        let entries = open_wake_entries(&records, &runs, &project.bots);
        for mut entry in entries {
            if !include_all && entry["paused"].as_bool() == Some(true) {
                continue;
            }
            entry["projectId"] = json!(project.id);
            entry["projectNumber"] = json!(project.number);
            entry["projectTitle"] = json!(project.title);
            print_json(&entry)?;
        }
    }
    Ok(())
}

fn show(raw: &[String]) -> Result<()> {
    let a = parse(raw, &["project", "seq"], &[])?;
    if a.help("Usage: tearoom wake show --project <project> --seq <seq>") {
        return Ok(());
    }
    a.no_positional()?;
    require(a.get("project"), "--project")?;
    require(a.get("seq"), "--seq")?;
    let seq = parse_seq(a.get("seq"))?;
    let store = open_store()?;
    let project = store.resolve_project(a.get("project"))?;
    let records = store.read_project(&project.id, 0, None)?;
    let runs = store.list_wake_runs(Some(&project.id))?;
    let mut entry = open_wake_entries(&records, &runs, &project.bots)
        .into_iter()
        .find(|e| e["seq"].as_u64() == Some(seq))
        .ok_or_else(|| anyhow!("no open Wake e{seq} on Project #{}", project.number))?;
    entry["projectId"] = json!(project.id);
    entry["projectNumber"] = json!(project.number);
    print_json(&entry)
}

fn control(raw: &[String], action: &str) -> Result<()> {
    let a = parse(raw, &["project", "seq", "as", "idempotency-key"], &[])?;
    if a.help(&format!(
        "Usage: tearoom wake {action} --project <project> --seq <seq>"
    )) {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("control Wakes")?;
    require(a.get("project"), "--project")?;
    require(a.get("seq"), "--seq")?;
    let seq = parse_seq(a.get("seq"))?;
    let payload = json!({
        "text": format!("Wake e{seq} {action}"),
        "reply_to": seq,
        "wake_control": action,
    });
    let record = append_json(
        a.get("project"),
        a.values.get("as").map(String::as_str),
        &payload.to_string(),
        a.get("idempotency-key"),
    )?;
    print_json(&record)
}

fn cancel(raw: &[String]) -> Result<()> {
    let a = parse(
        raw,
        &["project", "seq", "text", "as", "idempotency-key"],
        &[],
    )?;
    if a.help("Usage: tearoom wake cancel --project <project> --seq <seq> [--text <reason>]") {
        return Ok(());
    }
    a.no_positional()?;
    refuse_worker("cancel Wakes")?;
    require(a.get("project"), "--project")?;
    require(a.get("seq"), "--seq")?;
    let seq = parse_seq(a.get("seq"))?;
    let store = open_store()?;
    let project = store.resolve_project(a.get("project"))?;
    let who = author(&store, a.values.get("as").map(String::as_str))?;
    let open = project_open_wakes(&store.read_project(&project.id, 0, None)?);
    if !open.iter().any(|w| w.seq == seq) {
        bail!("no open Wake e{seq} on Project #{}", project.number);
    }
    let text = if a.get("text").is_empty() {
        format!("Cancel wake e{seq}")
    } else {
        a.get("text").to_owned()
    };
    let payload = json!({"text": text, "reply_to": seq, "cancel": true});
    let record = append_json(
        &project.id,
        Some(&who),
        &payload.to_string(),
        a.get("idempotency-key"),
    )?;
    print_json(&record)
}

fn append_json(
    project_ref: &str,
    as_author: Option<&str>,
    raw_json: &str,
    idempotency_key: &str,
) -> Result<Record> {
    let store = open_store()?;
    let project = store.resolve_project(project_ref)?;
    let who = author(&store, as_author)?;
    let (content, wakes_service) = json_form_content(&store, &project, &who, raw_json)?;
    let record = store.append_project(
        &project.id,
        AppendRequest {
            author: &who,
            content: &content,
            idempotency_key,
            allow_runtime_author: false,
        },
    )?;
    if wakes_service {
        let _ = super::service::activate(store.root());
    }
    Ok(record)
}

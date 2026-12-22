//! Minimalist 4-tool MCP surface: `open_board` and `cli_info` for the host model plus app-only RPC and polling.
use super::protocol::BOARD_URI;
use super::McpState;
use crate::core::TaskStatus;
use crate::store::Store;
use crate::workspace::dispatch::{self, is_mutating_command, DispatchPolicy};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

pub(super) fn list() -> Value {
    json!({
        "tools": [
            {
                "name": "open_board",
                "title": "Tearoom",
                "description": "Open or focus the interactive Tearoom Board panel and return a compact summary of open Needs you items and active Projects/Tasks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": "string", "description": "Optional Project id or #number to open." },
                        "task": { "type": "string", "description": "Optional Task id or #number to inspect." },
                        "filter": { "type": "string", "description": "Optional view filter such as needs_you, all, or a task status." }
                    }
                },
                "_meta": {
                    "ui": { "resourceUri": BOARD_URI },
                    "com.google.antigravity/ui": {
                        "entrypoints": [
                            { "type": "aux_pane", "title": "Tearoom", "hideFloatingComposer": true },
                            { "type": "global", "title": "Tearoom" }
                        ]
                    }
                }
            },
            {
                "name": "cli_info",
                "title": "Tearoom CLI info",
                "description": "Return the exact tearoom CLI binary path, active workspace environment, and starter commands (--help, skill) so the host agent can drive Tearoom via shell.",
                "inputSchema": {
                    "type": "object",
                    "properties": {}
                }
            },
            {
                "name": "tearoom_rpc",
                "description": "Internal workspace RPC bridge for the Tearoom MCP App UI.",
                "inputSchema": {
                    "type": "object",
                    "required": ["command"],
                    "properties": {
                        "command": { "type": "string" },
                        "args": { "type": "object" }
                    }
                },
                "_meta": { "ui": { "visibility": ["app"] } }
            },
            {
                "name": "tearoom_poll",
                "description": "Internal stateless revision poller for the Tearoom MCP App UI.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "sinceRevision": { "type": "integer" }
                    }
                },
                "_meta": { "ui": { "visibility": ["app"] } }
            }
        ]
    })
}

pub(super) async fn call(state: &McpState, params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Missing tool name".to_owned()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "open_board" => Ok(call_open_board(state, &args).await),
        "cli_info" => Ok(call_cli_info(state)),
        "tearoom_rpc" => Ok(call_rpc(state, &args).await),
        "tearoom_poll" => Ok(call_poll(state, &args)),
        other => Err((-32602, format!("Unknown tool: {other}"))),
    }
}

fn resolve_cli_path() -> PathBuf {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_else(|_| std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tearoom")))
}

fn shell_quote(raw: &str) -> String {
    if !raw.is_empty()
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@+".contains(&b))
    {
        raw.to_owned()
    } else {
        format!("'{}'", raw.replace('\'', "'\\''"))
    }
}

fn call_cli_info(state: &McpState) -> Value {
    let cli_path = resolve_cli_path();
    let cli_str = cli_path.display().to_string();
    let workspace_home = state.workspace_root.display().to_string();

    let mut env = Map::new();
    env.insert("TEAROOM_HOME".to_owned(), json!(workspace_home));
    for key in ["TEAROOM_SERVICE_DIR", "HC_SOCKET", "HC_SESSION"] {
        if let Ok(val) = std::env::var(key) {
            if !val.trim().is_empty() {
                env.insert(key.to_owned(), json!(val));
            }
        }
    }

    let env_prefix: Vec<String> = env
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| format!("{k}={}", shell_quote(s))))
        .collect();
    let cmd = |sub: &str| -> String { format!("{} {sub}", shell_quote(&cli_str)) };
    let commands = json!({
        "help": cmd("--help"),
        "skill": cmd("skill"),
        "projects": cmd("project list"),
        "tasks": cmd("task list"),
        "bots": cmd("bot list"),
    });

    let mut lines = vec![
        format!("Binary: {cli_str}"),
        format!("Workspace: {workspace_home}"),
        format!("Env: {}", env_prefix.join(" ")),
        "Start here:".to_owned(),
        format!(
            "- {}  (command reference)",
            commands["help"].as_str().unwrap_or("")
        ),
        format!(
            "- {}  (Agent workflow guide)",
            commands["skill"].as_str().unwrap_or("")
        ),
        format!("- {}", commands["projects"].as_str().unwrap_or("")),
        format!("- {}", commands["tasks"].as_str().unwrap_or("")),
        format!("- {}", commands["bots"].as_str().unwrap_or("")),
    ];
    if env.len() > 1 {
        lines.push(
            "Pass the Env values above when running commands against this workspace.".to_owned(),
        );
    }

    json!({
        "content": [{ "type": "text", "text": lines.join("\n") }],
        "structuredContent": {
            "cliPath": cli_str,
            "workspaceHome": workspace_home,
            "env": env,
            "commands": commands,
        }
    })
}

async fn call_open_board(state: &McpState, args: &Value) -> Value {
    state.maybe_auto_resume();
    let root = state.workspace_root.clone();
    let summary = tokio::task::spawn_blocking(move || build_board_summary(&root))
        .await
        .unwrap_or_else(|err| format!("Tearoom workspace summary unavailable: {err}"));

    let target = json!({
        "project": args.get("project").and_then(Value::as_str),
        "task": args.get("task").and_then(Value::as_str),
        "filter": args.get("filter").and_then(Value::as_str),
    });

    json!({
        "content": [{ "type": "text", "text": summary }],
        "structuredContent": {
            "initialTarget": target,
            "workspaceHome": state.workspace_root.display().to_string(),
        }
    })
}

fn build_board_summary(root: &std::path::Path) -> String {
    let header =
        "Tearoom Board opened. (Call `cli_info` for exact CLI path/env, or run `tearoom skill`)\n";
    if !root.join("tearoom.sqlite").is_file() {
        return format!(
            "{header}Workspace at {} is not initialized yet. Create a Project or Bot from the panel or via CLI.",
            root.display()
        );
    }
    let Ok(store) = Store::open(root) else {
        return format!(
            "{header}Workspace at {} could not be opened.",
            root.display()
        );
    };
    let projects = store.list_projects(None).unwrap_or_default();
    let user_projects: Vec<_> = projects
        .iter()
        .filter(|p| p.direct_bot_id.is_none())
        .collect();
    let bots = store.list_bots().unwrap_or_default();
    let tasks = store.list_tasks(None, None).unwrap_or_default();
    let active_tasks: Vec<_> = tasks
        .iter()
        .filter(|t| !matches!(t.status, TaskStatus::Delivered | TaskStatus::Canceled))
        .collect();
    let waiting_tasks: Vec<_> = active_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Waiting)
        .collect();

    let mut lines = vec![format!(
        "{header}Projects: {} · Bots: {} · Open Tasks: {} (waiting: {})",
        user_projects.len(),
        bots.len(),
        active_tasks.len(),
        waiting_tasks.len()
    )];
    if !user_projects.is_empty() {
        lines.push("Projects:".to_owned());
        for project in user_projects.iter().take(8) {
            let open_count = active_tasks
                .iter()
                .filter(|t| t.project_id == project.id)
                .count();
            lines.push(format!(
                "- #{} {} ({open_count} open)",
                project.number, project.title
            ));
        }
    }
    if !active_tasks.is_empty() {
        lines.push("Recent open Tasks:".to_owned());
        for task in active_tasks.iter().take(8) {
            lines.push(format!(
                "- #{} [{}] {}",
                task.number,
                task.status.as_str(),
                task.title
            ));
        }
    }
    lines.join("\n")
}

async fn call_rpc(state: &McpState, args: &Value) -> Value {
    let Some(command) = args.get("command").and_then(Value::as_str) else {
        return tool_error("Missing required string argument `command`");
    };
    let payload = args.get("args").cloned().unwrap_or_else(|| json!({}));
    match dispatch::dispatch(command, payload, DispatchPolicy::Local).await {
        Ok(value) => {
            if is_mutating_command(command) {
                state.changes.bump();
            }
            let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned());
            json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": value
            })
        }
        Err(err) => tool_error(&err.message),
    }
}

fn call_poll(state: &McpState, args: &Value) -> Value {
    let since = args.get("sinceRevision").and_then(Value::as_u64);
    let (revision, changed) = state.changes.poll_since(since);
    json!({
        "content": [{ "type": "text", "text": format!("{{\"revision\":{revision},\"changed\":{changed}}}") }],
        "structuredContent": { "revision": revision, "changed": changed }
    })
}

fn tool_error(message: &str) -> Value {
    json!({
        "isError": true,
        "content": [{ "type": "text", "text": message }]
    })
}

//! JSON-RPC 2.0 protocol dispatcher for Tearoom's MCP Apps server.
//! Serves `initialize`, `ping`, `resources/*`, and `tools/*` without touching stdout directly.
use super::tools;
use super::McpState;
use serde_json::{json, Value};

pub(super) const BOARD_URI: &str = "ui://tearoom/board.html";
pub(super) const BOARD_MIME: &str = "text/html;profile=mcp-app";
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

mod embedded_mcp_ui {
    include!(concat!(env!("OUT_DIR"), "/embedded_mcp_ui.rs"));
}

pub(super) async fn handle_request(state: &McpState, msg: Value) -> Value {
    let id = msg.get("id").cloned().unwrap_or(Value::Null);
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    let outcome = match method {
        "initialize" => Ok(handle_initialize(&params)),
        "ping" => Ok(json!({})),
        "resources/list" => Ok(handle_resources_list()),
        "resources/read" => handle_resources_read(state, &params),
        "tools/list" => Ok(tools::list()),
        "tools/call" => tools::call(state, &params).await,
        other => Err((-32601, format!("Method not found: {other}"))),
    };

    match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    }
}

fn handle_initialize(params: &Value) -> Value {
    let protocol_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    json!({
        "protocolVersion": protocol_version,
        "capabilities": {
            "tools": {},
            "resources": {}
        },
        "serverInfo": {
            "name": "tearoom",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Tearoom provides an interactive Board panel via `open_board` for viewing Projects, Tasks, Workers, and Needs you items.\nIf you have shell access, call `cli_info` first to get the exact `tearoom` binary path, workspace env, and `--help` / `skill` commands for reading/creating Tasks, assigning Bots, spawning Workers, and answering asks."
    })
}

fn handle_resources_list() -> Value {
    json!({
        "resources": [{
            "uri": BOARD_URI,
            "name": "Tearoom Board",
            "description": "Interactive Tearoom workspace board, task inspector, and Needs you queue",
            "mimeType": BOARD_MIME,
            "_meta": {
                "ui": { "prefersBorder": false }
            }
        }]
    })
}

fn handle_resources_read(state: &McpState, params: &Value) -> Result<Value, (i32, String)> {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "Missing resource uri".to_owned()))?;
    if uri != BOARD_URI {
        return Err((-32002, format!("Resource not found: {uri}")));
    }
    let html = read_board_html(state)?;
    Ok(json!({
        "contents": [{
            "uri": BOARD_URI,
            "mimeType": BOARD_MIME,
            "text": html,
            "_meta": {
                "ui": { "prefersBorder": false }
            }
        }]
    }))
}

fn read_board_html(state: &McpState) -> Result<String, (i32, String)> {
    if let Some(path) = &state.ui_file {
        let content = std::fs::read_to_string(path).map_err(|err| {
            (
                -32002,
                format!("Failed to read MCP UI file {}: {err}", path.display()),
            )
        })?;
        return Ok(content);
    }
    let Some(bytes) = embedded_mcp_ui::html() else {
        return Err((
            -32002,
            "MCP UI bundle not built; run make frontend-build".to_owned(),
        ));
    };
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|err| (-32603, format!("Embedded MCP UI is not valid UTF-8: {err}")))
}

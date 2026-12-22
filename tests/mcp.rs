//! Integration test for `tearoom mcp` stdio JSON-RPC 2.0 server and embedded MCP Apps bundle.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use tempfile::TempDir;

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn(home: &TempDir) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tearoom"))
            .arg("mcp")
            .env("TEAROOM_HOME", home.path())
            .env("TEAROOM_SERVICE_DIR", home.path().join("service"))
            .env("TEAROOM_HC_AUTOSTART", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn tearoom mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn send_notification(&mut self, method: &str, params: Value) {
        let line = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
        .unwrap();
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn send_request(&mut self, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let line = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))
        .unwrap();
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        id
    }

    fn read_response(&mut self) -> Value {
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).expect("read stdout line");
        assert!(n > 0, "unexpected EOF from tearoom mcp");
        serde_json::from_str(&line).expect("valid JSON-RPC response")
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.send_request(method, params);
        let resp = self.read_response();
        assert_eq!(resp["id"], json!(id), "unexpected response id: {resp}");
        assert!(resp.get("error").is_none(), "unexpected error: {resp}");
        resp["result"].clone()
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_end_to_end_protocol_and_stateless_poll() {
    let home = TempDir::new().unwrap();
    let mut client = McpClient::spawn(&home);

    // 1. Initialize + notification + ping.
    let init = client.call(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test-host", "version": "1.0.0" }
        }),
    );
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "tearoom");
    let instructions = init["instructions"].as_str().unwrap_or("");
    assert!(instructions.contains("cli_info"), "{instructions}");
    assert!(instructions.contains("--help"), "{instructions}");
    assert!(instructions.contains("skill"), "{instructions}");
    client.send_notification("notifications/initialized", json!({}));
    assert_eq!(client.call("ping", json!({})), json!({}));

    // 2. Minimalist 4-tool contract.
    let tools = client.call("tools/list", json!({}));
    let list = tools["tools"].as_array().expect("tools array");
    assert_eq!(list.len(), 4, "expected exactly 4 tools: {tools}");
    let by_name = |name: &str| list.iter().find(|t| t["name"] == name).expect(name);

    let open = by_name("open_board");
    assert_eq!(
        open["_meta"]["ui"]["resourceUri"],
        "ui://tearoom/board.html"
    );
    let entrypoints = open["_meta"]["com.google.antigravity/ui"]["entrypoints"]
        .as_array()
        .expect("entrypoints");
    assert!(entrypoints
        .iter()
        .any(|e| e["type"] == "aux_pane" && e["hideFloatingComposer"] == true));
    assert!(entrypoints.iter().any(|e| e["type"] == "global"));
    let cli_info_tool = by_name("cli_info");
    assert!(cli_info_tool.get("_meta").is_none());
    assert_eq!(
        by_name("tearoom_rpc")["_meta"]["ui"]["visibility"],
        json!(["app"])
    );
    assert_eq!(
        by_name("tearoom_poll")["_meta"]["ui"]["visibility"],
        json!(["app"])
    );

    // 2b. cli_info returns a real executable path, active env, and starter commands.
    let cli_info = client.call("tools/call", json!({ "name": "cli_info", "arguments": {} }));
    let cli_path = cli_info["structuredContent"]["cliPath"]
        .as_str()
        .expect("cliPath string");
    assert!(
        std::path::Path::new(cli_path).is_file(),
        "missing cliPath: {cli_path}"
    );
    assert_eq!(
        cli_info["structuredContent"]["workspaceHome"].as_str(),
        home.path().to_str()
    );
    assert_eq!(
        cli_info["structuredContent"]["env"]["TEAROOM_HOME"].as_str(),
        home.path().to_str()
    );
    assert!(cli_info["structuredContent"]["env"]["TEAROOM_SERVICE_DIR"]
        .as_str()
        .is_some());
    let help_cmd = cli_info["structuredContent"]["commands"]["help"]
        .as_str()
        .expect("commands.help");
    let skill_cmd = cli_info["structuredContent"]["commands"]["skill"]
        .as_str()
        .expect("commands.skill");
    assert!(help_cmd.contains("--help"), "{help_cmd}");
    assert!(skill_cmd.contains("skill"), "{skill_cmd}");
    let help_status = Command::new(cli_path)
        .arg("--help")
        .stdout(Stdio::null())
        .status()
        .expect("run returned cliPath --help");
    assert!(help_status.success());

    // 3. Embedded UI resource contract.
    let resources = client.call("resources/list", json!({}));
    assert_eq!(resources["resources"][0]["uri"], "ui://tearoom/board.html");
    assert_eq!(
        resources["resources"][0]["mimeType"],
        "text/html;profile=mcp-app"
    );
    let read = client.call(
        "resources/read",
        json!({ "uri": "ui://tearoom/board.html" }),
    );
    let html = read["contents"][0]["text"].as_str().expect("html text");
    assert!(html.contains(r#"<div id="root">"#));
    assert!(html.contains(r#"data-runtime="mcp""#));
    assert!(!html.contains("<script src="));
    assert!(!html.contains("<script type=\"module\" src="));
    assert!(!html.contains(r#"<link rel="stylesheet""#));
    assert!(!html.contains("xterm-helper-textarea"));
    assert!(
        html.len() < 2 * 1024 * 1024,
        "bundle too large: {}",
        html.len()
    );

    // 4. Compact open_board payload.
    let opened = client.call(
        "tools/call",
        json!({ "name": "open_board", "arguments": { "project": "#1", "filter": "needs_you" } }),
    );
    assert!(opened.to_string().len() < 64 * 1024);
    assert_eq!(
        opened["structuredContent"]["initialTarget"]["project"],
        "#1"
    );
    assert_eq!(
        opened["structuredContent"]["initialTarget"]["filter"],
        "needs_you"
    );

    // 5. Initial stateless revision for two independent views.
    let poll_a0 = client.call(
        "tools/call",
        json!({ "name": "tearoom_poll", "arguments": {} }),
    );
    let poll_b0 = client.call(
        "tools/call",
        json!({ "name": "tearoom_poll", "arguments": {} }),
    );
    let rev0_a = poll_a0["structuredContent"]["revision"].as_u64().unwrap();
    let rev0_b = poll_b0["structuredContent"]["revision"].as_u64().unwrap();
    assert_eq!(rev0_a, rev0_b);

    // 6. Workspace RPC mutations + attachment upload + unknown command error.
    let proj = client.call(
        "tools/call",
        json!({
            "name": "tearoom_rpc",
            "arguments": { "command": "project_create", "args": { "title": "MCP Test" } }
        }),
    );
    assert_ne!(proj["isError"], true, "{proj}");
    let project_id = proj["structuredContent"]["id"].as_str().unwrap().to_owned();

    let task = client.call(
        "tools/call",
        json!({
            "name": "tearoom_rpc",
            "arguments": {
                "command": "task_create",
                "args": { "project": project_id, "title": "Verify MCP Apps" }
            }
        }),
    );
    assert_ne!(task["isError"], true, "{task}");
    let task_id = task["structuredContent"]["id"].as_str().unwrap().to_owned();

    let upload = client.call(
        "tools/call",
        json!({
            "name": "tearoom_rpc",
            "arguments": {
                "command": "task_attachment_upload",
                "args": {
                    "task": task_id,
                    "name": "note.txt",
                    "mime": "text/plain",
                    "data": STANDARD.encode("hello mcp")
                }
            }
        }),
    );
    assert_ne!(upload["isError"], true, "{upload}");
    assert!(upload["structuredContent"]["file"].as_str().is_some());

    let snap = client.call(
        "tools/call",
        json!({
            "name": "tearoom_rpc",
            "arguments": { "command": "workspace_snapshot", "args": {} }
        }),
    );
    assert_ne!(snap["isError"], true, "{snap}");
    assert_eq!(
        snap["structuredContent"]["projects"][0]["title"],
        "MCP Test"
    );

    let unknown = client.call(
        "tools/call",
        json!({
            "name": "tearoom_rpc",
            "arguments": { "command": "no_such_command", "args": {} }
        }),
    );
    assert_eq!(unknown["isError"], true);

    // 7. Both independent views observe the revision bump (no cross-view consumption).
    let poll_a1 = client.call(
        "tools/call",
        json!({ "name": "tearoom_poll", "arguments": { "sinceRevision": rev0_a } }),
    );
    let poll_b1 = client.call(
        "tools/call",
        json!({ "name": "tearoom_poll", "arguments": { "sinceRevision": rev0_b } }),
    );
    assert_eq!(poll_a1["structuredContent"]["changed"], true);
    assert_eq!(poll_b1["structuredContent"]["changed"], true);
    assert_eq!(
        poll_a1["structuredContent"]["revision"],
        poll_b1["structuredContent"]["revision"]
    );

    // 8. Concurrent in-flight requests return cleanly without stdio deadlock.
    let id1 = client.send_request("ping", json!({}));
    let id2 = client.send_request(
        "tools/call",
        json!({ "name": "tearoom_poll", "arguments": { "sinceRevision": poll_a1["structuredContent"]["revision"] } }),
    );
    let r1 = client.read_response();
    let r2 = client.read_response();
    let mut ids = vec![r1["id"].as_u64().unwrap(), r2["id"].as_u64().unwrap()];
    ids.sort();
    assert_eq!(ids, vec![id1, id2]);
}

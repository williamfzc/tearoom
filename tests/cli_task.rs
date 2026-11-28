//! Cross-process task intake and directory binding over the real CLI.
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};
use tearoom::{core::AppendRequest, store::Store};

fn command(base: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tearoom"));
    command
        .current_dir(base)
        .env("TEAROOM_TASK_HOME", base.join("catalog"))
        .env("TEAROOM_SERVICE_DIR", base.join("service"));
    command
}

fn succeeds(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn run(base: &Path, args: &[&str]) -> Vec<u8> {
    succeeds(command(base).args(args).output().unwrap())
}

fn parsed(base: &Path, args: &[&str]) -> Value {
    serde_json::from_slice(&run(base, args)).unwrap()
}

#[test]
fn external_intake_keeps_one_unstaffed_room_without_waking_agents() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    assert_eq!(parsed(base, &["task", "list"]), json!([]));
    assert!(!base.join("catalog").exists());
    let title = "Follow up / next steps";
    let note = "Check @builder and keep this as a note.\nMore context.";
    let task = parsed(
        base,
        &[
            "task", "add", "--title", title, "--note", note, "--as", "importer",
        ],
    );
    let id = task["id"].as_str().unwrap();
    assert!(id.starts_with("task-"));
    assert_eq!(task["name"], title);
    assert!(!base.join(".tearoom").exists());
    assert!(!base.join("service").exists());
    assert!(!base.join("catalog/work").exists());
    let listed = parsed(base, &["task", "list"]);
    assert_eq!(listed[0]["id"], id);
    assert_eq!(listed[0]["progress"], "todo");
    assert_eq!(listed[0]["directory"], Value::Null);
    let record = parsed(base, &["--task-list", "read", "--room", id]);
    assert_eq!(record["room"], id);
    assert_eq!(record["seq"], 1);
    assert_eq!(record["author"], "importer");
    assert_eq!(record["content"], note);
    let scoped = parsed(base, &["--task-list", "room", "show", "--room", title]);
    assert_eq!(scoped["id"], id);
    assert_eq!(scoped["roles"], json!([]));
}

#[test]
fn binding_survives_separate_processes_without_moving_history() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let target = base.join("working tree");
    std::fs::create_dir(&target).unwrap();
    let task = parsed(
        base,
        &["task", "add", "--title", "Browse", "--note", "shared"],
    );
    let id = task["id"].as_str().unwrap();
    let bound = parsed(
        base,
        &["task", "bind", "--room", id, "--directory", "working tree"],
    );
    let path = target.canonicalize().unwrap();
    assert_eq!(bound, json!({"id": id, "directory": path}));
    std::fs::remove_dir(&target).unwrap();
    assert_eq!(parsed(base, &["task", "list"])[0]["directory"], json!(path));
    let managed = parsed(base, &["task", "bind", "--room", "Browse", "--managed"]);
    let managed_dir = base.join("catalog/work").join(id).canonicalize().unwrap();
    assert_eq!(managed, json!({"id": id, "directory": managed_dir}));
    assert_eq!(
        parsed(base, &["--task-list", "read", "--room", id])["content"],
        "shared"
    );
    assert!(!managed_dir.join(".tearoom").exists());
}

#[test]
fn catalog_roster_may_be_empty_before_assignment_only() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let task = parsed(base, &["task", "add", "--title", "Review"]);
    let id = task["id"].as_str().unwrap();
    run(
        base,
        &[
            "--task-list",
            "role",
            "init",
            "--name",
            "builder",
            "--agent-type",
            "shell",
            "--command",
            "true",
        ],
    );
    let add = [
        "--task-list",
        "room",
        "roles",
        "--room",
        id,
        "--add",
        "builder",
        "--mediator",
        "builder",
    ];
    let remove = [
        "--task-list",
        "room",
        "roles",
        "--room",
        id,
        "--remove",
        "builder",
    ];
    run(base, &add);
    run(base, &remove);
    run(base, &add);
    let store = Store::open(base.join("catalog")).unwrap();
    store
        .append(
            id,
            "operator",
            AppendRequest {
                content: r#"{"text":"work", "mentions":["builder"]}"#,
                idempotency_key: "",
            },
        )
        .unwrap();
    let failure = command(base).args(remove).output().unwrap();
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("at least one reusable role"));
}

#[test]
fn existing_project_store_is_not_adopted_as_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let catalog = base.join("catalog");
    let project = Store::init(&catalog).unwrap();
    project.create_room("existing", "").unwrap();
    let failure = command(base)
        .args(["task", "add", "--title", "Review"])
        .output()
        .unwrap();
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("not a task list Store"));
    assert_eq!(project.rooms().unwrap().len(), 1);
}

#[test]
fn concurrent_first_intakes_share_the_exact_catalog() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let children: Vec<_> = ["Alpha", "Beta"]
        .into_iter()
        .map(|title| {
            command(base)
                .args(["task", "add", "--title", title, "--note", title])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    let store = base.join("catalog");
    for child in children {
        let room: Value =
            serde_json::from_slice(&succeeds(child.wait_with_output().unwrap())).unwrap();
        let record = parsed(
            base,
            &[
                "--task-list",
                "read",
                "--room",
                room["id"].as_str().unwrap(),
            ],
        );
        assert_eq!(record["content"], room["name"]);
    }
    assert_eq!(Store::open(store).unwrap().rooms().unwrap().len(), 2);
}

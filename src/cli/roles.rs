//! Reusable role definitions at the CLI boundary: create, inspect, change,
//! and delete them. Room roster editing lives in the sibling `room_roles`.
use super::{open, parse, print_json};
use crate::collab::state::{dispatch_lock, DeliveryState, DispatchState};
use crate::collab::{Config, Role};
use crate::store::Store;
use anyhow::{anyhow, bail, Result};

pub(in crate::cli) use super::room_roles::room_roles;

pub(super) fn role_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom role <init|update|delete|list|show>");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom role <init|update|delete|list|show>");
        return Ok(());
    }
    let definition_options = &[
        "name",
        "description",
        "agent-type",
        "command",
        "arg",
        "cwd",
        "instructions",
        "model",
    ];
    let options: &[&str] = match action.as_str() {
        "init" | "update" => definition_options,
        "delete" | "show" => &["name"],
        "list" => &[],
        _ => bail!("unknown role command {action:?}"),
    };
    let args = parse(rest, options, &[])?;
    if args.help("Usage: tearoom role init --name <name> --agent-type <type> --command <program> [--arg <arg>] [--cwd <dir>] [--description <text>] [--instructions <text>] [--model <value>]\n       tearoom role update --name <name> [--agent-type <type>] [--command <program> [--arg <arg>]] [--cwd <dir>] [--description <text>] [--instructions <text>] [--model <value>]\n       tearoom role delete --name <name>\n       tearoom role list\n       tearoom role show --name <name>\n\n--model names the model a launch passes to the Agent CLI; --model \"\" clears it.") {
        return Ok(());
    }
    args.no_positional()?;
    match action.as_str() {
        "delete" => {
            let name = require_name(args.get("name"))?;
            delete_role(&existing_root()?, name)?;
            eprintln!("role {name:?} deleted; any already-running Agent process is unaffected");
            print_json(&serde_json::json!({"name":name,"deleted":true}))
        }
        "init" => {
            let name = require_name(args.get("name"))?;
            if args.get("command").trim().is_empty() {
                bail!("--command is required");
            }
            if args.get("agent-type").trim().is_empty() {
                bail!("--agent-type is required");
            }
            let role = Role {
                description: args.get("description").trim().into(),
                agent_type: args.get("agent-type").trim().into(),
                command: args.argv("command", "arg"),
                directory: args.get("cwd").trim().into(),
                instructions: args.get("instructions").into(),
                model: args.get("model").trim().into(),
            };
            Config::update(&init_root()?, |config| {
                if config.roles.contains_key(name) {
                    bail!("role {name:?} already exists; use 'tearoom role update' to change it");
                }
                config.roles.insert(name.into(), role.clone());
                Ok(())
            })?;
            print_json(&serde_json::json!({"name":name,"role":role}))
        }
        "update" => {
            let name = require_name(args.get("name"))?;
            let has_command = args.values.contains_key("command");
            if args.repeated.contains_key("arg") && !has_command {
                bail!("--arg requires --command during role update");
            }
            if ![
                "description",
                "agent-type",
                "command",
                "cwd",
                "instructions",
                "model",
            ]
            .iter()
            .any(|key| args.values.contains_key(*key))
            {
                bail!("provide at least one role field to update");
            }
            let mut updated = None;
            let mut restart_required = false;
            Config::update(&existing_root()?, |config| {
                let role = config
                    .roles
                    .get_mut(name)
                    .ok_or_else(|| anyhow!("unknown role {name:?}"))?;
                if args.values.contains_key("description") {
                    role.description = args.get("description").trim().into();
                }
                if args.values.contains_key("agent-type") {
                    let agent_type = args.get("agent-type").trim();
                    restart_required |= role.agent_type != agent_type;
                    role.agent_type = agent_type.into();
                }
                if has_command {
                    if args.get("command").trim().is_empty() {
                        bail!("--command must not be empty");
                    }
                    let argv = args.argv("command", "arg");
                    restart_required |= role.command != argv;
                    role.command = argv;
                }
                if args.values.contains_key("cwd") {
                    let directory = args.get("cwd").trim();
                    restart_required |= role.directory != directory;
                    role.directory = directory.into();
                }
                if args.values.contains_key("instructions") {
                    restart_required |= role.instructions != args.get("instructions");
                    role.instructions = args.get("instructions").into();
                }
                if args.values.contains_key("model") {
                    restart_required |= role.model != args.get("model").trim();
                    role.model = args.get("model").trim().into();
                }
                updated = Some(role.clone());
                Ok(())
            })?;
            if restart_required {
                eprintln!("role {name:?} launch settings changed; running role processes keep their current process and settings, while newly started processes use this configuration");
            }
            print_json(&serde_json::json!({"name":name,"role":updated.unwrap()}))
        }
        "list" => {
            for (name, role) in Config::load(&existing_root()?)?.roles {
                print_json(&serde_json::json!({"name":name,"role":role}))?;
            }
            Ok(())
        }
        "show" => {
            let name = require_name(args.get("name"))?;
            let config = Config::load(&existing_root()?)?;
            let role = config
                .roles
                .get(name)
                .ok_or_else(|| anyhow!("unknown role {name:?}"))?;
            print_json(&serde_json::json!({"name":name,"role":role}))
        }
        _ => bail!("unknown role command {action:?}"),
    }
}

fn require_name(name: &str) -> Result<&str> {
    if name.trim().is_empty() {
        bail!("--name is required");
    }
    Ok(name)
}

fn existing_root() -> Result<std::path::PathBuf> {
    Ok(open()?.root().to_path_buf())
}

fn init_root() -> Result<std::path::PathBuf> {
    let cwd = std::env::current_dir()?;
    match Store::find(&cwd) {
        Ok(_) => Ok(Store::open(&cwd)?.root().to_path_buf()),
        Err(error) if error.to_string().contains("no workspace") => {
            Ok(Store::init(&cwd)?.root().to_path_buf())
        }
        Err(error) => Err(error),
    }
}

fn delete_role(root: &std::path::Path, name: &str) -> Result<()> {
    let _dispatch_lock = dispatch_lock(root)?;
    let state = DispatchState::load(root)?;
    if state.intents.iter().any(|intent| {
        intent.deliveries.iter().any(|delivery| {
            delivery.role == name
                && !matches!(
                    delivery.state,
                    DeliveryState::Completed | DeliveryState::Skipped
                )
        })
    }) {
        bail!("role {name:?} has unresolved deliveries; resolve them before deleting it");
    }
    Config::update(root, |config| {
        if config
            .rooms
            .values()
            .any(|room| room.roles.iter().any(|role| role == name))
        {
            bail!(
                "role {name:?} is assigned to a Room; remove its Room bindings before deleting it"
            );
        }
        let store = Store::open(root)?;
        for room in store.rooms()? {
            for record in store.read(&room.id, *state.cursor.get(&room.id).unwrap_or(&0))? {
                if serde_json::from_str::<crate::collab::Message>(record.content.get())
                    .is_ok_and(|message| message.mentions.iter().any(|role| role == name))
                {
                    bail!("role {name:?} has unscanned messages; keep or resolve them before deleting it");
                }
            }
        }
        if config.roles.remove(name).is_none() {
            bail!("unknown role {name:?}");
        }
        Ok(())
    })
}

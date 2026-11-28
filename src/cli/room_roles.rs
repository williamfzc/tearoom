//! Room roster editing and observation at the CLI boundary: bind reusable
//! Roles to a Room, choose its mediator, and read live panel observations.

use super::{hc_runtime, open, parse, print_json};
use crate::collab::runtime::Runtime;
use crate::collab::Config;
use anyhow::{anyhow, bail, Result};

/// `tearoom room roles` — the Room's Role roster and mediator.
pub(super) fn room_roles(args: &[String]) -> Result<()> {
    let args = parse(args, &["room", "add", "remove", "mediator"], &["observe"])?;
    if args.help(
        "Usage: tearoom room roles --room <name> [--add <roles>] [--remove <roles>] [--mediator <role>] [--observe]\n       Mediation is off unless a roster role is named with --mediator;\n       --mediator \"\" clears it.",
    ) {
        return Ok(());
    }
    args.no_positional()?;
    let room = args.get("room");
    if room.trim().is_empty() {
        bail!("--room is required");
    }
    let store = open()?;
    let id = super::resolve(&store, room)?;
    let root = store.root();
    let adds = crate::mentions::parse_explicit(args.get("add")).map_err(|e| anyhow!(e))?;
    let removes = crate::mentions::parse_explicit(args.get("remove")).map_err(|e| anyhow!(e))?;
    let mut mediator =
        crate::mentions::parse_explicit(args.get("mediator")).map_err(|e| anyhow!(e))?;
    if mediator.len() > 1 {
        bail!("--mediator takes one role");
    }
    let mediator = mediator.pop();
    // Absent flag preserves the setting; an empty flag disables mediation.
    let wanted = args
        .values
        .contains_key("mediator")
        .then_some(mediator.as_ref());
    if !adds.is_empty() || !removes.is_empty() || wanted.is_some() {
        Config::update(root, |config| {
            let binding = config.rooms.entry(id.clone()).or_default();
            let mut roles: std::collections::BTreeSet<_> = binding.roles.iter().cloned().collect();
            for name in &adds {
                if !config.roles.contains_key(name) {
                    bail!("unknown role {name:?}; init it first with 'tearoom role init'");
                }
                roles.insert(name.clone());
            }
            for name in &removes {
                roles.remove(name);
            }
            if roles.is_empty()
                && (!adds.is_empty() || !removes.is_empty())
                && !(crate::tasks::is_catalog(&store)
                    && crate::collab::progress::room_progress(&store.read(&id, 0)?) == "todo")
            {
                bail!("a Room must keep at least one reusable role; add a replacement before removing the last role");
            }
            let mediator = match wanted {
                // Flag absent: keep the binding's mediator.
                None => binding.mediator.clone().filter(|_| !roles.is_empty()),
                Some(None) => Some(String::new()),
                Some(Some(name)) => {
                    if !config.roles.contains_key(name) {
                        bail!("unknown role {name:?}; init it first with 'tearoom role init'");
                    }
                    if !roles.contains(name) {
                        bail!("mediator {name:?} must be on the Room roster first");
                    }
                    Some(name.clone())
                }
            };
            binding.roles = roles.into_iter().collect();
            binding.mediator = mediator;
            Ok(())
        })?;
    }
    let config = Config::load(root)?;
    let binding = config.rooms.get(&id);
    let mediator = binding.and_then(|b| b.effective_mediator());
    let mut names = binding.map_or_else(Vec::new, |r| r.roles.clone());
    names.sort();
    for name in names {
        let mut entry = serde_json::json!({"room":super::room_display(&store, &id),"role":name,"definition":config.roles.get(&name),"mediator":mediator == Some(name.as_str())});
        if args.switches.contains("observe") {
            let panel = crate::collab::panel_name(root, &id, &name)?;
            let observed = hc_runtime().and_then(|runtime| runtime.status(&panel));
            entry["panel"] = serde_json::json!(panel);
            match observed {
                Ok(value) => entry["observed"] = serde_json::json!(value.as_str()),
                Err(error) => {
                    entry["observed"] = serde_json::json!("unknown");
                    entry["observed_error"] = serde_json::json!(error.to_string());
                }
            }
        }
        print_json(&entry)?;
    }
    Ok(())
}

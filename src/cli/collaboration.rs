//! Collaboration CLI commands: `collab run|deliveries|resolve|restart`.
use super::{hc_runtime, open_store, parse, print_json};
use crate::collab::dispatch::Dispatcher;
use anyhow::{anyhow, bail, Result};

pub(super) fn collab_command(args: &[String]) -> Result<()> {
    let Some((action, rest)) = args.split_first() else {
        println!("Usage: tearoom collab <run|deliveries|resolve|restart>");
        return Ok(());
    };
    if action == "--help" || action == "-h" {
        println!("Usage: tearoom collab <run|deliveries|resolve|restart>");
        return Ok(());
    }
    let args = match action.as_str() {
        "run" => parse(rest, &[], &[])?,
        "deliveries" => parse(rest, &["room"], &[])?,
        "resolve" => parse(rest, &["room", "seq", "bot", "outcome"], &["confirm"])?,
        "restart" => parse(rest, &["room", "bot"], &["confirm"])?,
        _ => bail!("unknown collab command {action:?}"),
    };
    if args.help(
        "Usage: tearoom collab run\n       \
         tearoom collab deliveries [--room <room>]\n       \
         tearoom collab resolve --room <room> --seq <seq> --bot <bot> --outcome <delivered|skip|retry> [--confirm]\n       \
         tearoom collab restart --room <room> --bot <bot> [--confirm]",
    ) {
        return Ok(());
    }
    args.no_positional()?;
    let store = open_store()?;
    let dispatcher = Dispatcher {
        runtime: hc_runtime(&store)?,
        store,
    };
    match action.as_str() {
        "deliveries" => {
            let room_opt = args.values.get("room").map(String::as_str);
            print_json(&dispatcher.deliveries(room_opt)?)
        }
        "run" => super::service::activate(dispatcher.store.root())
            .map(|()| println!("local collaboration service is running")),
        "resolve" => {
            let seq: u64 = args.get("seq").parse().map_err(|_| {
                anyhow!("--room, positive --seq, --bot, and --outcome are required")
            })?;
            let (room_ref, bot_ref, outcome) =
                (args.get("room"), args.get("bot"), args.get("outcome"));
            if room_ref.is_empty() || seq == 0 || bot_ref.is_empty() || outcome.is_empty() {
                bail!("--room, positive --seq, --bot, and --outcome are required");
            }
            let confirm = args.switches.contains("confirm");
            if confirm && outcome != "retry" {
                bail!("--confirm is only valid with --outcome retry");
            }
            let room = dispatcher.store.resolve_room(room_ref)?;
            let bot = dispatcher.store.resolve_bot(bot_ref)?;
            dispatcher.resolve(&room.id, seq, &bot.id, outcome, confirm)?;
            println!("resolved {}#{seq} @{} as {outcome}", room.id, bot.id);
            Ok(())
        }
        "restart" => {
            let (room_ref, bot_ref) = (args.get("room"), args.get("bot"));
            if room_ref.is_empty() || bot_ref.is_empty() {
                bail!("--room and --bot are required");
            }
            let room = dispatcher.store.resolve_room(room_ref)?;
            let bot = dispatcher.store.resolve_bot(bot_ref)?;
            super::service::restart(
                dispatcher.store.root(),
                &room.id,
                &bot.id,
                args.switches.contains("confirm"),
            )
        }
        _ => bail!("unknown collab command {action:?}"),
    }
}

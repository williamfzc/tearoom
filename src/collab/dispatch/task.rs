//! Formats the addressed Record and Room commands for an Agent wake.

use crate::collab::{runtime::quote, Message, Role};
use crate::core::Record;
use crate::store::Store;
use anyhow::{Context, Result};
use std::fmt::Write;
use std::path::PathBuf;

/// A Room command must resolve its Store without depending on Agent cwd.
fn room_command(store: &Store, role: &Role) -> Result<String> {
    let executable = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tearoom"));
    let cli = quote(&executable.to_string_lossy());
    let workspace = store.root().parent().context("workspace has no parent")?;
    let path = quote(&workspace.to_string_lossy());
    if crate::tasks::is_catalog(store) {
        Ok(format!("env TEAROOM_TASK_HOME={path} {cli} --task-list"))
    } else if role.directory(store.root())? == workspace {
        Ok(cli)
    } else {
        Ok(format!("cd {path} && {cli}"))
    }
}

pub(super) fn for_role(
    store: &Store,
    record: &Record,
    role_name: &str,
    role: &Role,
    first: bool,
) -> Result<String> {
    let command = room_command(store, role)?;
    let mut instructions = first.then(|| role.instructions.clone());
    if let Some(instructions) = instructions
        .as_mut()
        .filter(|_| crate::tasks::is_catalog(store))
    {
        let home = crate::tasks::bot_home(store, role_name)?;
        write!(instructions, "\n\nBot files are in {}.", home.display())?;
    }
    compose(record, role_name, &command, instructions.as_deref())
}

fn compose(
    record: &Record,
    role: &str,
    command: &str,
    instructions: Option<&str>,
) -> Result<String> {
    let message: Message =
        serde_json::from_str(record.content.get()).context("read wake message")?;
    let mut task = String::new();
    if let Some(instructions) = instructions.map(str::trim).filter(|text| !text.is_empty()) {
        write!(task, "{instructions}\n\n")?;
    }
    let room = quote(&record.room);
    let author = quote(role);
    let reference = quote(&format!("{}#{}", record.room, record.seq));
    writeln!(
        task,
        "Room {}, addressed to {role} at record {}.",
        record.room, record.seq
    )?;
    writeln!(task, "Read context: {command} read --room {room}")?;
    writeln!(task, "Reply: {command} send --room {room} --as {author} --reply-to {reference} --text 'your reply'")?;
    if instructions.is_some() {
        writeln!(task, "Use --to @role only when asking that role to act.")?;
    }
    if let Some(reply) = message.reply_to {
        writeln!(task, "In reply to {:?} record {}.", reply.room, reply.seq)?;
    }
    write!(
        task,
        "Message from {:?}: {}",
        record.author,
        serde_json::to_string(&message.text)?
    )?;
    Ok(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;

    #[test]
    fn quotes_commands_and_preserves_the_addressed_message_and_reference() {
        let record = Record {
            room: "team's room".into(),
            seq: 8,
            author: "builder".into(),
            at: "now".into(),
            content: RawValue::from_string(
                r#"{"text":"Review this:\nline 2","reply_to":{"room":"plan","seq":3}}"#.into(),
            )
            .unwrap(),
        };
        let task = compose(&record, "reviewer", "'/tmp/my cli'", None).unwrap();
        assert!(task.contains("read --room 'team'\\''s room'"));
        assert!(task.contains("--reply-to 'team'\\''s room#8'"));
        assert!(task.contains("In reply to \"plan\" record 3."));
        assert!(task.ends_with(r#"Message from "builder": "Review this:\nline 2""#));
        assert!(!task.contains("Use --to"));
    }
}

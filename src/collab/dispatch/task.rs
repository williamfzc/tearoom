//! Formats the addressed Record and Room commands for an Agent wake.

use crate::collab::{runtime::quote, Message};
use crate::core::Record;
use anyhow::{Context, Result};
use std::fmt::Write;

pub(super) fn compose(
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

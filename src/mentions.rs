//! Explicit `--to` mention parsing for `project send`: who a message
//! addresses, checked before a Bot name is resolved against the workspace.
use crate::core::{valid_bot_name, OWNER_AUTHOR};
use std::collections::HashSet;

/// Comma-separated names with an optional leading `@`. `@owner` is a valid
/// recipient only where an ask makes sense; `@all` is never one.
pub fn parse_send_mentions(value: &str, allow_owner: bool) -> Result<Vec<String>, String> {
    if value.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for item in value.split(',') {
        let raw = item.trim();
        let token = raw.strip_prefix('@').unwrap_or(raw);
        if token == "all" {
            return Err("@all is not supported; address an explicit Bot or @owner".into());
        }
        let valid = (allow_owner && token == OWNER_AUTHOR) || valid_bot_name(token);
        if !valid {
            return Err(format!("invalid mention {item:?}"));
        }
        if !seen.insert(token) {
            return Err(format!("recipient {token:?} mentioned more than once"));
        }
        names.push(token.to_owned());
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_mentions_reject_all_and_duplicates() {
        assert_eq!(
            parse_send_mentions(" @alice, bob ", true).unwrap(),
            ["alice", "bob"]
        );
        assert!(parse_send_mentions("@all", true)
            .unwrap_err()
            .contains("@all"));
        assert!(parse_send_mentions("@alice,alice", true)
            .unwrap_err()
            .contains("more than once"));
        assert!(parse_send_mentions("alice,", true)
            .unwrap_err()
            .contains("invalid mention"));
        assert!(parse_send_mentions("@owner", false).is_err());
        assert_eq!(
            parse_send_mentions("@owner, @alice", true).unwrap(),
            ["owner", "alice"]
        );
    }
}

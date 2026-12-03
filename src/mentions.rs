//! Explicit Bot-mention parsing and Bot-name validation at the CLI boundary.
use crate::core::is_reserved_name;
use std::collections::HashSet;
use unicode_general_category::{get_general_category, GeneralCategory};

fn letter_or_digit(ch: char) -> bool {
    matches!(
        get_general_category(ch),
        GeneralCategory::UppercaseLetter
            | GeneralCategory::LowercaseLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::DecimalNumber
    )
}

fn name_char(ch: char) -> bool {
    letter_or_digit(ch) || ch == '_' || ch == '-'
}

pub fn valid_bot_name(name: &str) -> bool {
    if is_reserved_name(name) {
        return false;
    }
    let mut chars = name.chars();
    matches!(chars.next(), Some(ch) if letter_or_digit(ch)) && chars.all(name_char)
}

pub fn parse_explicit(value: &str) -> Result<Vec<String>, String> {
    parse_mentions_inner(value, false)
}

pub fn parse_send_mentions(value: &str) -> Result<Vec<String>, String> {
    parse_mentions_inner(value, true)
}

fn parse_mentions_inner(value: &str, allow_owner: bool) -> Result<Vec<String>, String> {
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
        let valid = (allow_owner && token == crate::core::OWNER_AUTHOR) || valid_bot_name(token);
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
    fn bot_names_follow_unicode_rules_and_reject_reserved() {
        assert!(valid_bot_name("审查١_2"));
        assert!(valid_bot_name("builder-a1b2c3d4"));
        assert!(!valid_bot_name("_bot"));
        assert!(!valid_bot_name("bot\u{301}"));
        assert!(!valid_bot_name("owner"));
        assert!(!valid_bot_name("tearoom"));
        assert!(!valid_bot_name("all"));
    }

    #[test]
    fn explicit_mentions_reject_all_and_duplicates() {
        assert_eq!(parse_explicit(" @alice, bob ").unwrap(), ["alice", "bob"]);
        assert!(parse_explicit("@all").unwrap_err().contains("@all"));
        assert!(parse_explicit("@alice,alice")
            .unwrap_err()
            .contains("more than once"));
        assert!(parse_explicit("alice,")
            .unwrap_err()
            .contains("invalid mention"));
        assert!(parse_explicit("@owner").is_err());
        assert_eq!(
            parse_send_mentions("@owner, @alice").unwrap(),
            ["owner", "alice"]
        );
    }
}

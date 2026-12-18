//! Read-only discovery of native `herdr-core` agent templates
//! (`~/.config/herdr-core/templates/*.md`). Tearoom never invents a parallel
//! template format; it reads `hc`'s own header fields (`command`, `description`,
//! `ready`) so Bots can opt into `ready: quiet` and the desktop picker can list
//! custom templates alongside built-in Agent presets.
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// Metadata read from one `herdr-core` template Markdown file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HcTemplate {
    pub name: String,
    pub command: String,
    pub description: String,
    pub ready_quiet: bool,
}

/// Directory where `herdr-core` stores user agent templates.
pub fn templates_dir() -> Option<PathBuf> {
    templates_dir_from(
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

pub fn templates_dir_from(xdg: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = xdg
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| home.map(|h| h.join(".config")))?;
    Some(base.join("herdr-core").join("templates"))
}

/// Load one named `herdr-core` template if it exists and carries a `command`.
pub fn load_template(name: &str) -> Option<HcTemplate> {
    load_template_in(&templates_dir()?, name)
}

/// True when `name` matches an installed `herdr-core` template opting into
/// `ready: quiet`.
pub fn template_is_quiet(name: &str) -> bool {
    load_template(name).is_some_and(|t| t.ready_quiet)
}

/// True when the Bot's configured command names a `ready: quiet` template.
pub fn bot_uses_quiet_template(store: &crate::store::Store, bot_id: &str) -> Result<bool> {
    Ok(store
        .get_bot(bot_id)?
        .and_then(|bot| bot.command.into_iter().next())
        .is_some_and(|cmd| template_is_quiet(&cmd)))
}

/// List all valid `herdr-core` templates sorted by name.
pub fn list_templates() -> Vec<HcTemplate> {
    templates_dir()
        .map(|dir| list_templates_in(&dir))
        .unwrap_or_default()
}

pub fn list_templates_in(dir: &Path) -> Vec<HcTemplate> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(template) = load_template_in(dir, name) {
            found.push(template);
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Save a native `herdr-core` template Markdown file (`~/.config/herdr-core/templates/<name>.md`).
pub fn save_template(
    name: &str,
    command: &str,
    description: &str,
    ready_quiet: bool,
) -> Result<PathBuf> {
    let dir = templates_dir().context("cannot determine herdr-core templates directory")?;
    save_template_in(&dir, name, command, description, ready_quiet)
}

pub fn save_template_in(
    dir: &Path,
    name: &str,
    command: &str,
    description: &str,
    ready_quiet: bool,
) -> Result<PathBuf> {
    let name = name.trim();
    if name.is_empty()
        || name == "."
        || name == ".."
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        bail!("template name must use letters, digits, '-', '_', or '.'");
    }
    let command = command.trim();
    if command.is_empty() || command.contains(['\n', '\r']) {
        bail!("template command must be a single non-empty line");
    }
    let desc = description.trim().replace(['\n', '\r'], " ");
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let mut text = format!("---\ncommand: {command}\n");
    if !desc.is_empty() {
        text.push_str(&format!("description: {desc}\n"));
    }
    if ready_quiet {
        text.push_str("ready: quiet\nsubmit: enter\npaste_gap_ms: 80\n");
    }
    text.push_str("---\n");
    let path = dir.join(format!("{name}.md"));
    std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

pub fn load_template_in(dir: &Path, name: &str) -> Option<HcTemplate> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return None;
    }
    let text = std::fs::read_to_string(dir.join(format!("{name}.md"))).ok()?;
    parse_template(name, &text)
}

fn parse_template(name: &str, text: &str) -> Option<HcTemplate> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let mut command = String::new();
    let mut description = String::new();
    let mut ready_quiet = false;
    let mut closed = false;
    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            closed = true;
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "command" => command = value.to_owned(),
            "description" => description = value.to_owned(),
            "ready" => ready_quiet = value == "quiet",
            _ => {}
        }
    }
    if !closed || command.is_empty() {
        return None;
    }
    Some(HcTemplate {
        name: name.to_owned(),
        command,
        description,
        ready_quiet,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quiet_and_osc_herdr_core_templates() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("trae.md"),
            "---\ndescription: Custom Trae CLI\ncommand: trae\nready: quiet\nsubmit: enter\n---\nHelp out.\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("reviewer.md"),
            "---\ncommand: pi --model fast\n---\nReview only.\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("broken.md"), "not a template").unwrap();

        let listed = list_templates_in(dir.path());
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "reviewer");
        assert!(!listed[0].ready_quiet);
        assert_eq!(listed[1].name, "trae");
        assert_eq!(listed[1].command, "trae");
        assert_eq!(listed[1].description, "Custom Trae CLI");
        assert!(listed[1].ready_quiet);
        assert!(load_template_in(dir.path(), "../trae").is_none());
    }
}

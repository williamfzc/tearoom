//! Workspace theme configuration persisted in `$TEAROOM_HOME/theme.toml`.
//! Validates preset names and optional light/dark CSS token overrides safely.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::NamedTempFile;

pub const DEFAULT_APPEARANCE: &str = "system";
pub const DEFAULT_THEME: &str = "celadon";
pub const ALLOWED_APPEARANCES: &[&str] = &["system", "light", "dark"];
pub const ALLOWED_THEMES: &[&str] = &["celadon"];
const LEGACY_THEMES: &[&str] = &["ink", "stone", "slate"];

const ALLOWED_TOKENS: &[&str] = &[
    "bg",
    "rail_bg",
    "surface",
    "sheet_bg",
    "surface_subtle",
    "hover",
    "active_tint",
    "border",
    "border_strong",
    "ink",
    "muted",
    "faint",
    "btn_primary_bg",
    "btn_primary_hover",
    "btn_primary_ink",
    "accent",
    "accent_soft",
    "warn",
    "warn_bg",
    "ok",
    "danger",
    "danger_bg",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeConfig {
    pub appearance: String,
    pub theme: String,
    #[serde(default)]
    pub dark: BTreeMap<String, String>,
    #[serde(default)]
    pub light: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            appearance: DEFAULT_APPEARANCE.into(),
            theme: DEFAULT_THEME.into(),
            dark: BTreeMap::new(),
            light: BTreeMap::new(),
            error: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawThemeConfig {
    appearance: Option<String>,
    theme: Option<String>,
    #[serde(default)]
    dark: BTreeMap<String, String>,
    #[serde(default)]
    light: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct StoredThemeConfig<'a> {
    appearance: &'a str,
    theme: &'a str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    dark: &'a BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    light: &'a BTreeMap<String, String>,
}

fn validate_choice(value: &str, allowed: &[&str], field: &str) -> Result<String> {
    let trimmed = value.trim();
    if allowed.contains(&trimmed) {
        Ok(trimmed.to_string())
    } else {
        bail!(
            "invalid {field} {trimmed:?}; expected one of {}",
            allowed.join(", ")
        );
    }
}

fn validate_css_value(key: &str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        bail!("invalid theme token `{key}` value");
    }
    if trimmed.contains([';', '{', '}', '\n', '\r']) {
        bail!("unsafe characters in theme token `{key}`");
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("url(") || lower.contains("@import") {
        bail!("unsafe CSS expression in theme token `{key}`");
    }
    Ok(trimmed.to_string())
}

fn validate_overrides(
    section: &str,
    raw: BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (key, value) in raw {
        if !ALLOWED_TOKENS.contains(&key.as_str()) {
            bail!("unknown token `{key}` in [{section}]");
        }
        out.insert(key.clone(), validate_css_value(&key, &value)?);
    }
    Ok(out)
}

fn parse_theme_toml(text: &str) -> Result<ThemeConfig> {
    let raw: RawThemeConfig = toml::from_str(text).context("invalid TOML in theme.toml")?;
    let appearance = match raw.appearance {
        Some(v) => validate_choice(&v, ALLOWED_APPEARANCES, "appearance")?,
        None => DEFAULT_APPEARANCE.into(),
    };
    let theme = match raw.theme {
        Some(v) => {
            let trimmed = v.trim();
            if LEGACY_THEMES.contains(&trimmed) {
                DEFAULT_THEME.into()
            } else {
                validate_choice(trimmed, ALLOWED_THEMES, "theme")?
            }
        }
        None => DEFAULT_THEME.into(),
    };
    let dark = validate_overrides("dark", raw.dark)?;
    let light = validate_overrides("light", raw.light)?;
    Ok(ThemeConfig {
        appearance,
        theme,
        dark,
        light,
        error: None,
    })
}

pub fn read_theme_config(root: &Path) -> ThemeConfig {
    let path = root.join("theme.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return ThemeConfig::default(),
        Err(err) => {
            return ThemeConfig {
                error: Some(format!("could not read theme.toml: {err}")),
                ..ThemeConfig::default()
            };
        }
    };
    match parse_theme_toml(&text) {
        Ok(cfg) => cfg,
        Err(err) => ThemeConfig {
            error: Some(format!("theme.toml ignored: {err:#}")),
            ..ThemeConfig::default()
        },
    }
}

pub fn update_theme_config(
    root: &Path,
    appearance: Option<&str>,
    theme: Option<&str>,
) -> Result<ThemeConfig> {
    let path = root.join("theme.toml");
    let mut current = match fs::read_to_string(&path) {
        Ok(text) => parse_theme_toml(&text).context("refusing to overwrite invalid theme.toml")?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => ThemeConfig::default(),
        Err(err) => return Err(err).context("read theme.toml"),
    };
    if let Some(next_appearance) = appearance {
        current.appearance = validate_choice(next_appearance, ALLOWED_APPEARANCES, "appearance")?;
    }
    if let Some(next_theme) = theme {
        current.theme = validate_choice(next_theme, ALLOWED_THEMES, "theme")?;
    }
    fs::create_dir_all(root).context("create workspace root for theme.toml")?;
    let serialized = toml::to_string_pretty(&StoredThemeConfig {
        appearance: &current.appearance,
        theme: &current.theme,
        dark: &current.dark,
        light: &current.light,
    })
    .context("serialize theme.toml")?;
    let mut tmp = NamedTempFile::new_in(root).context("create temp theme.toml")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600))
            .context("set permissions on theme.toml")?;
    }
    use std::io::Write;
    tmp.write_all(serialized.as_bytes())
        .context("write temp theme.toml")?;
    tmp.persist(&path)
        .map_err(|e| e.error)
        .context("persist theme.toml")?;
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = read_theme_config(dir.path());
        assert_eq!(cfg, ThemeConfig::default());
        assert!(cfg.error.is_none());
    }

    #[test]
    fn reads_appearance_normalizes_legacy_preset_and_loads_overrides() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("theme.toml"),
            "appearance = \"light\"\ntheme = \"stone\"\n\n[dark]\nbg = \"#1D2024\"\n\n[light]\naccent = \"#1F7D71\"\n",
        )
        .unwrap();
        let cfg = read_theme_config(dir.path());
        assert_eq!(cfg.appearance, "light");
        assert_eq!(cfg.theme, "celadon");
        assert_eq!(cfg.dark.get("bg").map(String::as_str), Some("#1D2024"));
        assert_eq!(cfg.light.get("accent").map(String::as_str), Some("#1F7D71"));
        assert!(cfg.error.is_none());
    }

    #[test]
    fn malformed_toml_falls_back_with_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("theme.toml"), "theme = [broken").unwrap();
        let cfg = read_theme_config(dir.path());
        assert_eq!(cfg.appearance, DEFAULT_APPEARANCE);
        assert_eq!(cfg.theme, DEFAULT_THEME);
        assert!(cfg.error.as_deref().unwrap().contains("theme.toml ignored"));
    }

    #[test]
    fn rejects_unsafe_css_values() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("theme.toml"),
            "theme = \"celadon\"\n[dark]\nbg = \"red; } body { display: none\"\n",
        )
        .unwrap();
        let cfg = read_theme_config(dir.path());
        assert!(cfg.error.is_some());
        assert!(cfg.dark.is_empty());

        fs::write(
            dir.path().join("theme.toml"),
            "theme = \"celadon\"\n[light]\nbg = \"url(https://evil.example/a)\"\n",
        )
        .unwrap();
        let cfg2 = read_theme_config(dir.path());
        assert!(cfg2.error.is_some());
        assert!(cfg2.light.is_empty());
    }

    #[test]
    fn update_preserves_overrides_and_refuses_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("theme.toml"),
            "appearance = \"dark\"\ntheme = \"ink\"\n\n[dark]\naccent = \"#4EB5A6\"\n",
        )
        .unwrap();
        let updated = update_theme_config(dir.path(), Some("light"), None).unwrap();
        assert_eq!(updated.appearance, "light");
        assert_eq!(updated.theme, "celadon");
        assert_eq!(
            updated.dark.get("accent").map(String::as_str),
            Some("#4EB5A6")
        );

        let reread = read_theme_config(dir.path());
        assert_eq!(reread, updated);

        fs::write(dir.path().join("theme.toml"), "theme = \"unknown\"").unwrap();
        assert!(update_theme_config(dir.path(), Some("light"), None).is_err());
    }
}

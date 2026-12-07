//! Per-CLI local config and model-cache probes for desktop Bot setup.
use serde_json::Value;
use std::path::Path;

pub(super) fn detect_agent(
    id: &str,
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    match id {
        "agy" => detect_agy(home),
        "claude" => detect_claude(home, env_get),
        "codex" => detect_codex(home, env_get),
        "pi" => detect_pi(home, env_get),
        "opencode" => detect_opencode(home),
        "gemini" => detect_gemini(home, env_get),
        "cursor" => detect_cursor(home, env_get),
        "trae" => detect_trae(home),
        "omp" => detect_dir(
            home,
            ".omp",
            env_get,
            &["ANTHROPIC_API_KEY", "OPENAI_API_KEY"],
        ),
        "amp" => detect_dir(home, ".config/amp", env_get, &["AMP_API_KEY"]),
        "goose" => detect_dir(
            home,
            ".config/goose",
            env_get,
            &["OPENAI_API_KEY", "ANTHROPIC_API_KEY"],
        ),
        "copilot" => detect_dir(home, ".config/github-copilot", env_get, &["GITHUB_TOKEN"]),
        "kimi" => detect_dir(
            home,
            ".kimi",
            env_get,
            &["MOONSHOT_API_KEY", "KIMI_API_KEY"],
        ),
        "kiro" => detect_dir(home, ".kiro", env_get, &[]),
        "crush" => detect_dir(home, ".config/crush", env_get, &[]),
        "grok" => detect_dir(home, ".grok", env_get, &["XAI_API_KEY"]),
        "qoder" => detect_dir(home, ".qoder", env_get, &[]),
        "aider" => detect_dir(
            home,
            ".aider.conf.yml",
            env_get,
            &["OPENAI_API_KEY", "ANTHROPIC_API_KEY"],
        ),
        _ => (false, None, Vec::new()),
    }
}

pub(super) fn push_unique(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !out.iter().any(|x| x == trimmed) {
        out.push(trimmed.to_owned());
    }
}

fn detect_agy(home: Option<&Path>) -> (bool, Option<String>, Vec<String>) {
    let dir = home.map(|h| h.join(".gemini/antigravity-cli"));
    let ok = dir
        .as_ref()
        .is_some_and(|d| d.join("installation_id").is_file() || d.join("settings.json").is_file());
    let model = dir.and_then(|d| json_str(read_json(&d.join("settings.json")).as_ref(), "model"));
    let models = model.iter().cloned().collect();
    (ok, model, models)
}

fn detect_claude(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let settings = home.and_then(|h| read_json(&h.join(".claude/settings.json")));
    let json_env = settings.as_ref().and_then(|v| v.get("env"));
    let configured = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]
        .iter()
        .any(|k| env_str(env_get, k).is_some() || json_str(json_env, k).is_some())
        || home.is_some_and(|h| {
            h.join(".claude/.credentials.json").is_file() || h.join(".claude.json").is_file()
        });
    let raw = env_str(env_get, "ANTHROPIC_MODEL")
        .or_else(|| json_str(json_env, "ANTHROPIC_MODEL"))
        .or_else(|| json_str(settings.as_ref(), "model"));
    let model = match raw.as_deref() {
        Some("sonnet") => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL").or(raw),
        Some("opus") => json_str(json_env, "ANTHROPIC_DEFAULT_OPUS_MODEL").or(raw),
        Some("haiku") => json_str(json_env, "ANTHROPIC_DEFAULT_HAIKU_MODEL").or(raw),
        Some(_) => raw,
        None => json_str(json_env, "ANTHROPIC_DEFAULT_SONNET_MODEL"),
    };
    let mut models = Vec::new();
    for key in [
        "ANTHROPIC_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_SMALL_FAST_MODEL",
    ] {
        if let Some(val) = env_str(env_get, key).or_else(|| json_str(json_env, key)) {
            push_unique(&mut models, &val);
        }
    }
    if let Some(caps) = json_str(json_env, "CLAUDE_CODE_MODEL_CAPABILITIES") {
        for entry in caps.split(';') {
            if let Some(id) = entry.split('=').next() {
                push_unique(&mut models, id);
            }
        }
    }
    if let Some(list) = settings
        .as_ref()
        .and_then(|v| v.get("availableModels"))
        .and_then(|v| v.as_array())
    {
        for item in list.iter().filter_map(|v| v.as_str()) {
            push_unique(&mut models, item);
        }
    }
    if models.is_empty() && model.is_none() {
        for fallback in ["sonnet", "opus", "haiku"] {
            push_unique(&mut models, fallback);
        }
    }
    (configured, model, models)
}

fn detect_codex(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let configured = env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| h.join(".codex/auth.json").is_file());
    let model = home
        .and_then(|h| std::fs::read_to_string(h.join(".codex/config.toml")).ok())
        .and_then(|text| top_level_toml_string(&text, "model"));
    let mut models = Vec::new();
    if let Some(cache) = home.and_then(|h| read_json(&h.join(".codex/models_cache.json"))) {
        if let Some(arr) = cache.get("models").and_then(|v| v.as_array()) {
            for item in arr {
                if item.get("visibility").and_then(|v| v.as_str()) == Some("hide") {
                    continue;
                }
                if let Some(slug) =
                    json_str(Some(item), "slug").or_else(|| json_str(Some(item), "id"))
                {
                    push_unique(&mut models, &slug);
                }
            }
        }
    }
    (configured, model, models)
}

fn detect_pi(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let configured = env_str(env_get, "ANTHROPIC_API_KEY").is_some()
        || env_str(env_get, "OPENAI_API_KEY").is_some()
        || home.is_some_and(|h| {
            h.join(".pi/agent/models.json").is_file() || h.join(".pi/agent/auth.json").is_file()
        });
    let settings = home.and_then(|h| read_json(&h.join(".pi/agent/settings.json")));
    let model = json_str(settings.as_ref(), "defaultModel");
    let mut models = Vec::new();
    if let Some(cfg) = home.and_then(|h| read_json(&h.join(".pi/agent/models.json"))) {
        if let Some(providers) = cfg.get("providers").and_then(|v| v.as_object()) {
            for prov in providers.values() {
                if let Some(arr) = prov.get("models").and_then(|v| v.as_array()) {
                    for item in arr {
                        let id = item
                            .as_str()
                            .map(str::to_owned)
                            .or_else(|| json_str(Some(item), "id"));
                        if let Some(id) = id {
                            push_unique(&mut models, &id);
                        }
                    }
                }
            }
        }
    }
    (configured, model, models)
}

fn detect_opencode(home: Option<&Path>) -> (bool, Option<String>, Vec<String>) {
    let cfg = home.and_then(|h| read_json(&h.join(".config/opencode/opencode.json")));
    let configured = cfg.is_some()
        || home
            .is_some_and(|h| h.join(".config/opencode").is_dir() || h.join(".opencode").is_dir());
    let model = json_str(cfg.as_ref(), "model");
    let mut models = Vec::new();
    if let Some(providers) = cfg
        .as_ref()
        .and_then(|v| v.get("provider"))
        .and_then(|v| v.as_object())
    {
        for (pid, prov) in providers {
            if let Some(map) = prov.get("models").and_then(|v| v.as_object()) {
                for mid in map.keys() {
                    push_unique(&mut models, &format!("{pid}/{mid}"));
                }
            }
        }
    }
    (configured, model, models)
}

fn detect_gemini(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let settings = home.and_then(|h| read_json(&h.join(".gemini/settings.json")));
    let configured = env_str(env_get, "GEMINI_API_KEY").is_some()
        || settings.is_some()
        || home.is_some_and(|h| h.join(".gemini/oauth_creds.json").is_file());
    let model = env_str(env_get, "GEMINI_MODEL")
        .or_else(|| json_str(settings.as_ref(), "model"))
        .or_else(|| {
            settings
                .as_ref()
                .and_then(|v| v.get("model"))
                .and_then(|v| json_str(Some(v), "name"))
        });
    let models = model.iter().cloned().collect();
    (configured, model, models)
}

fn detect_cursor(
    home: Option<&Path>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> (bool, Option<String>, Vec<String>) {
    let cfg = home.and_then(|h| read_json(&h.join(".cursor/cli-config.json")));
    let configured = env_str(env_get, "CURSOR_API_KEY").is_some() || cfg.is_some();
    let model = cfg
        .as_ref()
        .and_then(|v| v.get("model"))
        .and_then(|v| json_str(Some(v), "modelId").or_else(|| v.as_str().map(str::to_owned)));
    let models = model.iter().cloned().collect();
    (configured, model, models)
}

fn detect_trae(home: Option<&Path>) -> (bool, Option<String>, Vec<String>) {
    let dir = home.map(|h| h.join(".trae"));
    let configured = dir.as_ref().is_some_and(|d| {
        d.join("traecli.toml").is_file() || d.join("config.yaml").is_file() || d.is_dir()
    });
    let model = dir
        .and_then(|d| std::fs::read_to_string(d.join("traecli.toml")).ok())
        .and_then(|text| top_level_toml_string(&text, "model"));
    let models = model.iter().cloned().collect();
    (configured, model, models)
}

fn detect_dir(
    home: Option<&Path>,
    rel: &str,
    env_get: &dyn Fn(&str) -> Option<String>,
    envs: &[&str],
) -> (bool, Option<String>, Vec<String>) {
    let configured = envs.iter().any(|k| env_str(env_get, k).is_some())
        || home.is_some_and(|h| h.join(rel).exists());
    (configured, None, Vec::new())
}

fn json_str(value: Option<&Value>, key: &str) -> Option<String> {
    let text = value?.get(key)?.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn env_str(env_get: &dyn Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    let text = env_get(key)?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn top_level_toml_string(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take_while(|l| !l.starts_with('['))
        .filter_map(|l| l.split_once('='))
        .filter(|(l, _)| l.trim() == key)
        .find_map(|(_, rhs)| {
            let rhs = rhs.trim();
            let q = rhs.chars().next().filter(|&c| c == '"' || c == '\'')?;
            let val = rhs[1..].split(q).next()?.trim();
            (!val.is_empty()).then(|| val.to_owned())
        })
}

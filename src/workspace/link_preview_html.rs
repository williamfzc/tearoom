//! Bounded HTML `<head>` metadata extractor and entity decoder for link previews.
//! Pure parsing module with no network or filesystem side effects.

const MAX_TITLE_CHARS: usize = 200;
const MAX_DESC_CHARS: usize = 320;
const MAX_SITE_CHARS: usize = 80;

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch != '&' {
            out.push(ch);
            continue;
        }
        let rest = &input[i..];
        let Some(semi) = rest.find(';').filter(|&p| p <= 12) else {
            out.push(ch);
            continue;
        };
        let ent = &rest[1..semi];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                u32::from_str_radix(&ent[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        if let Some(c) = decoded {
            out.push(c);
            for _ in 0..semi {
                chars.next();
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn clean_text(raw: &str, max_chars: usize) -> String {
    let decoded = decode_entities(raw);
    let collapsed: String = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}…")
    } else {
        truncated
    }
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0usize;
    while let Some(pos) = lower[search..].find(name) {
        let idx = search + pos;
        let before_ok = idx == 0
            || matches!(
                lower.as_bytes()[idx - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'/'
            );
        let after = idx + name.len();
        search = after;
        if !before_ok {
            continue;
        }
        let Some(rest) = tag[after..].trim_start().strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
            let val_rest = &rest[q.len_utf8()..];
            let end = val_rest.find(q)?;
            return Some(val_rest[..end].to_owned());
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        return Some(rest[..end].to_owned());
    }
    None
}

/// Extract `(title, description, site_name)` from an HTML document prefix.
pub fn parse_html_metadata(html: &str) -> (Option<String>, Option<String>, Option<String>) {
    let lower = html.to_ascii_lowercase();
    let mut title = None;
    let mut og_title = None;
    let mut desc = None;
    let mut og_desc = None;
    let mut site_name = None;

    if let Some(start) = lower.find("<title") {
        if let Some(gt) = lower[start..].find('>') {
            let content_start = start + gt + 1;
            if let Some(end) = lower[content_start..].find("</title>") {
                let t = clean_text(&html[content_start..content_start + end], MAX_TITLE_CHARS);
                if !t.is_empty() {
                    title = Some(t);
                }
            }
        }
    }

    let mut pos = 0usize;
    while let Some(found) = lower[pos..].find("<meta") {
        let tag_start = pos + found;
        let Some(gt) = lower[tag_start..].find('>') else {
            break;
        };
        let tag = &html[tag_start..tag_start + gt + 1];
        pos = tag_start + gt + 1;
        let key = extract_attr(tag, "property")
            .or_else(|| extract_attr(tag, "name"))
            .map(|s| s.to_ascii_lowercase());
        let Some(content) = extract_attr(tag, "content") else {
            continue;
        };
        match key.as_deref() {
            Some("og:title") | Some("twitter:title") if og_title.is_none() => {
                let v = clean_text(&content, MAX_TITLE_CHARS);
                if !v.is_empty() {
                    og_title = Some(v);
                }
            }
            Some("og:description") | Some("twitter:description") if og_desc.is_none() => {
                let v = clean_text(&content, MAX_DESC_CHARS);
                if !v.is_empty() {
                    og_desc = Some(v);
                }
            }
            Some("description") if desc.is_none() => {
                let v = clean_text(&content, MAX_DESC_CHARS);
                if !v.is_empty() {
                    desc = Some(v);
                }
            }
            Some("og:site_name") if site_name.is_none() => {
                let v = clean_text(&content, MAX_SITE_CHARS);
                if !v.is_empty() {
                    site_name = Some(v);
                }
            }
            _ => {}
        }
    }

    (og_title.or(title), og_desc.or(desc), site_name)
}

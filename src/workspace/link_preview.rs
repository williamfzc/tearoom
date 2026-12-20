//! Safe HTTP(S) link metadata fetcher for Task Link previews.
//! Enforces SSRF IP blocking, redirect re-validation, size/time caps, and an in-memory cache.
use super::link_preview_html::parse_html_metadata;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::net::lookup_host;
use tokio::process::Command;
use url::Url;

const MAX_BYTES: usize = 262_144; // 256 KiB
const MAX_REDIRECTS: usize = 3;
const MAX_CACHE_ENTRIES: usize = 256;
const OK_TTL: Duration = Duration::from_secs(15 * 60);
const ERR_TTL: Duration = Duration::from_secs(2 * 60);
const USER_AGENT: &str = "TearoomLinkPreview/0.5";

#[derive(Clone)]
struct CacheEntry {
    at: Instant,
    ttl: Duration,
    value: Value,
}

fn cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_get(url: &str) -> Option<Value> {
    let mut map = cache().lock().ok()?;
    let entry = map.get(url)?;
    if entry.at.elapsed() < entry.ttl {
        return Some(entry.value.clone());
    }
    map.remove(url);
    None
}

fn cache_put(url: &str, value: Value, ok: bool) {
    let Ok(mut map) = cache().lock() else { return };
    let at = Instant::now();
    if map.len() >= MAX_CACHE_ENTRIES {
        map.retain(|_, v| at.duration_since(v.at) < v.ttl);
        if map.len() >= MAX_CACHE_ENTRIES {
            if let Some(oldest) = map.iter().min_by_key(|(_, v)| v.at).map(|(k, _)| k.clone()) {
                map.remove(&oldest);
            }
        }
    }
    let ttl = if ok { OK_TTL } else { ERR_TTL };
    let entry = CacheEntry { at, ttl, value };
    map.insert(url.to_owned(), entry);
}

/// Validate scheme, host, userinfo, and port for safe public HTTP(S) fetching.
pub fn validate_url(raw: &str) -> Result<(Url, String, u16), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("URL must be non-empty and at most 2048 characters".into());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!("Unsupported URL scheme `{}`", parsed.scheme()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URL userinfo is not allowed".into());
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or("URL host is required")?;
    let port = parsed
        .port_or_known_default()
        .ok_or("URL port is invalid")?;
    if !matches!(port, 80 | 443) {
        return Err(format!("Port {port} is not allowed for link previews"));
    }
    let clean_host = host.trim_matches(['[', ']']).to_owned();
    Ok((parsed, clean_host, port))
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    let segs = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (segs[0] & 0xfe00) == 0xfc00
        || (segs[0] & 0xffc0) == 0xfe80
}

pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

async fn resolve_public_ip(host: &str, port: u16) -> Result<IpAddr, String> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if is_blocked_ip(ip) {
            Err(format!("Blocked non-public address {ip}"))
        } else {
            Ok(ip)
        };
    }
    let addrs = lookup_host((host, port))
        .await
        .map_err(|e| format!("DNS lookup failed for {host}: {e}"))?;
    let mut chosen: Option<IpAddr> = None;
    for addr in addrs {
        let ip = addr.ip();
        if is_blocked_ip(ip) {
            return Err(format!("Blocked non-public address {ip} for {host}"));
        }
        if chosen.is_none() || (chosen.is_some_and(|c| c.is_ipv6()) && ip.is_ipv4()) {
            chosen = Some(ip);
        }
    }
    chosen.ok_or_else(|| format!("No IP address resolved for {host}"))
}

fn split_headers_body(raw: &[u8]) -> (&[u8], &[u8]) {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        (&raw[..pos], &raw[pos + 4..])
    } else if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        (&raw[..pos], &raw[pos + 2..])
    } else {
        (raw, &[])
    }
}

fn parse_headers(headers: &[u8]) -> (Option<u16>, Option<String>, Option<String>) {
    let text = String::from_utf8_lossy(headers);
    let (mut status, mut location, mut content_type) = (None, None, None);
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim_end_matches('\r');
        if idx == 0 {
            status = trimmed
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok());
        } else if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "location" {
                location = Some(val.to_owned());
            } else if key == "content-type" {
                content_type = Some(val.to_owned());
            }
        }
    }
    (status, location, content_type)
}

async fn fetch_once(
    url: &Url,
    host: &str,
    port: u16,
    ip: IpAddr,
) -> Result<(Option<u16>, Option<String>, Option<String>, Vec<u8>), String> {
    let resolve_entry = match ip {
        IpAddr::V4(v4) => format!("{host}:{port}:{v4}"),
        IpAddr::V6(v6) => format!("{host}:{port}:[{v6}]"),
    };
    let mut child = Command::new("curl")
        .args(["-sS", "--no-progress-meter", "-i"])
        .args(["--max-time", "4", "--connect-timeout", "3"])
        .arg("--max-filesize")
        .arg(MAX_BYTES.to_string())
        .args(["--proto", "=http,https", "-A", USER_AGENT])
        .args([
            "-H",
            "Accept: text/html,application/xhtml+xml;q=0.9,*/*;q=0.1",
        ])
        .args(["--resolve", &resolve_entry, url.as_str()])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("Missing curl stdout")?;
    let mut buf = Vec::with_capacity(16_384);
    let mut chunk = [0u8; 8192];
    while buf.len() < MAX_BYTES {
        match stdout.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let keep = (MAX_BYTES - buf.len()).min(n);
                buf.extend_from_slice(&chunk[..keep]);
                if keep < n {
                    let _ = child.kill().await;
                    break;
                }
            }
        }
    }
    let _ = child.wait().await;
    if buf.is_empty() {
        return Err("Empty response from host".into());
    }
    let (headers, body) = split_headers_body(&buf);
    let (status, location, content_type) = parse_headers(headers);
    Ok((status, location, content_type, body.to_vec()))
}

fn fallback_value(url: &str, final_url: &str, domain: &str, error: String) -> Value {
    json!({
        "url": url, "finalUrl": final_url, "domain": domain,
        "title": Value::Null, "description": Value::Null, "siteName": Value::Null,
        "ok": false, "error": error,
    })
}

/// Safely fetch title, description, and siteName for a public HTTP(S) URL.
pub async fn link_preview(raw_url: String) -> Result<Value, String> {
    let (mut current_url, mut host, mut port) = validate_url(&raw_url)?;
    let cache_key = current_url.as_str().to_owned();
    if let Some(cached) = cache_get(&cache_key) {
        return Ok(cached);
    }

    for _hop in 0..=MAX_REDIRECTS {
        let ip = resolve_public_ip(&host, port).await?;
        let (status, location, content_type, body) =
            match fetch_once(&current_url, &host, port, ip).await {
                Ok(res) => res,
                Err(err) => {
                    let val = fallback_value(&cache_key, current_url.as_str(), &host, err);
                    cache_put(&cache_key, val.clone(), false);
                    return Ok(val);
                }
            };
        if matches!(status, Some(301 | 302 | 303 | 307 | 308)) {
            let Some(loc) = location else { break };
            let next = current_url
                .join(&loc)
                .map_err(|e| format!("Invalid redirect: {e}"))?;
            (current_url, host, port) = validate_url(next.as_str())?;
            continue;
        }
        let final_url = current_url.as_str().to_owned();
        if let Some(code) = status.filter(|&c| c >= 400) {
            let val = fallback_value(&cache_key, &final_url, &host, format!("HTTP {code}"));
            cache_put(&cache_key, val.clone(), false);
            return Ok(val);
        }
        let is_html = content_type
            .as_deref()
            .map(|ct| ct.to_ascii_lowercase().contains("html"))
            .unwrap_or(true);
        if !is_html {
            let val = json!({
                "url": cache_key, "finalUrl": final_url, "domain": host,
                "title": Value::Null, "description": Value::Null, "siteName": Value::Null,
                "ok": true, "nonHtml": true,
            });
            cache_put(&cache_key, val.clone(), true);
            return Ok(val);
        }
        let (title, description, site_name) = parse_html_metadata(&String::from_utf8_lossy(&body));
        let val = json!({
            "url": cache_key, "finalUrl": final_url, "domain": host,
            "title": title, "description": description, "siteName": site_name,
            "ok": true,
        });
        cache_put(&cache_key, val.clone(), true);
        return Ok(val);
    }

    let val = fallback_value(
        &cache_key,
        current_url.as_str(),
        &host,
        "Too many redirects".into(),
    );
    cache_put(&cache_key, val.clone(), false);
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_scheme_userinfo_and_ports() {
        assert!(validate_url("https://example.com/path").is_ok());
        assert!(validate_url("http://example.com:80/a").is_ok());
        assert!(validate_url("file:///etc/passwd").is_err());
        assert!(validate_url("ftp://example.com/a").is_err());
        assert!(validate_url("javascript:alert(1)").is_err());
        assert!(validate_url("https://user:pass@example.com").is_err());
        assert!(validate_url("https://example.com:22/").is_err());
        assert!(validate_url("").is_err());
    }

    #[test]
    fn blocks_private_and_loopback_ips() {
        for blocked in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.0.1",
        ] {
            let ip: IpAddr = blocked.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {ip} to be blocked");
        }
        for allowed in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(!is_blocked_ip(ip), "expected {ip} to be allowed");
        }
    }

    #[test]
    fn parses_html_metadata_and_entities() {
        let html = r#"<html><head>
            <title>Fallback &amp; Title</title>
            <meta content="OG &quot;Headline&quot; &#x2014; Demo" property="og:title">
            <meta name="description" content="Plain desc">
            <meta property="og:description" content="Rich &lt;desc&gt; &#39;here&#39;">
            <meta property="og:site_name" content="Example Site">
        </head><body></body></html>"#;
        let (title, desc, site) = parse_html_metadata(html);
        assert_eq!(title.as_deref(), Some("OG \"Headline\" — Demo"));
        assert_eq!(desc.as_deref(), Some("Rich <desc> 'here'"));
        assert_eq!(site.as_deref(), Some("Example Site"));
    }

    #[tokio::test]
    async fn link_preview_rejects_ssrf_and_invalid_urls() {
        assert!(link_preview("http://127.0.0.1/secret".into())
            .await
            .is_err());
        assert!(
            link_preview("http://169.254.169.254/latest/meta-data/".into())
                .await
                .is_err()
        );
        assert!(link_preview("http://localhost/".into()).await.is_err());
        assert!(link_preview("file:///etc/hosts".into()).await.is_err());
    }
}

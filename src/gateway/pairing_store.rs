//! Durable SQLite store for pairing invites, per-device tokens, and server metadata.
//! Lives in `<workspace_root>/.serve-pairings.sqlite`, separate from `tearoom.sqlite`.
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS invites (
    id TEXT PRIMARY KEY,
    token_hash BLOB UNIQUE NOT NULL,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER
);
CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL,
    token_hash BLOB UNIQUE NOT NULL,
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    revoked_at INTEGER
);
";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRow {
    pub id: String,
    pub label: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
}

pub struct PairingStore {
    conn: Mutex<Connection>,
}

impl PairingStore {
    pub fn open_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
    pub fn open(workspace_root: &Path) -> Result<Self> {
        ensure_private_dir(workspace_root)?;
        let db_path = workspace_root.join(".serve-pairings.sqlite");
        let conn = Connection::open(&db_path)
            .with_context(|| format!("open pairing store {}", db_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&db_path, fs::Permissions::from_mode(0o600));
        }
        conn.busy_timeout(Duration::from_millis(5000))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
    pub fn db_path(workspace_root: &Path) -> PathBuf {
        workspace_root.join(".serve-pairings.sqlite")
    }

    pub fn set_advertise(&self, origin: &str) -> Result<()> {
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        guard.execute(
            "INSERT INTO meta (key, value) VALUES ('advertise', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![origin],
        )?;
        Ok(())
    }

    pub fn get_advertise(&self) -> Result<Option<String>> {
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let val = guard
            .query_row(
                "SELECT value FROM meta WHERE key = 'advertise'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn create_invite(&self, label: &str, ttl_secs: u64) -> Result<(String, String, i64)> {
        self.create_invite_at(label, ttl_secs, now_epoch())
    }

    pub fn create_invite_at(
        &self,
        label: &str,
        ttl_secs: u64,
        now: i64,
    ) -> Result<(String, String, i64)> {
        let ttl = ttl_secs.clamp(10, 3600) as i64;
        let id = random_id("inv")?;
        let raw_token = random_secret()?;
        let token_hash = sha256(&raw_token);
        let expires_at = now.saturating_add(ttl);
        let clean_label = sanitize_label(label, "Device");
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        guard.execute(
            "INSERT INTO invites (id, token_hash, label, created_at, expires_at, used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![id, token_hash.as_slice(), clean_label, now, expires_at],
        )?;
        Ok((id, raw_token, expires_at))
    }

    pub fn redeem_invite(
        &self,
        raw_token: &str,
        device_label: Option<&str>,
    ) -> Result<(String, String)> {
        self.redeem_invite_at(raw_token, device_label, now_epoch())
    }

    pub fn redeem_invite_at(
        &self,
        raw_token: &str,
        device_label: Option<&str>,
        now: i64,
    ) -> Result<(String, String)> {
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            bail!("pairing token is required");
        }
        let token_hash = sha256(trimmed);
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let invite: Option<(String, String, i64, Option<i64>)> = tx
            .query_row(
                "SELECT id, label, expires_at, used_at FROM invites WHERE token_hash = ?1",
                params![token_hash.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((invite_id, invite_label, expires_at, used_at)) = invite else {
            bail!("This pairing link is invalid or has already been used.");
        };
        if used_at.is_some() || now >= expires_at {
            bail!("This pairing link is expired or has already been used.");
        }
        let updated = tx.execute(
            "UPDATE invites SET used_at = ?1 WHERE id = ?2 AND used_at IS NULL",
            params![now, invite_id],
        )?;
        if updated != 1 {
            bail!("This pairing link has already been used.");
        }
        let device_id = random_id("dev")?;
        let raw_device_token = random_secret()?;
        let device_hash = sha256(&raw_device_token);
        let label = device_label
            .map(|l| sanitize_label(l, &invite_label))
            .unwrap_or(invite_label);
        tx.execute(
            "INSERT INTO devices (id, label, token_hash, created_at, last_seen_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?4, NULL)",
            params![device_id, label, device_hash.as_slice(), now],
        )?;
        tx.commit()?;
        Ok((device_id, raw_device_token))
    }

    pub fn authenticate(&self, raw_device_token: &str) -> Result<Option<String>> {
        self.authenticate_at(raw_device_token, now_epoch())
    }

    pub fn authenticate_at(&self, raw_device_token: &str, now: i64) -> Result<Option<String>> {
        let trimmed = raw_device_token.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let token_hash = sha256(trimmed);
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let found: Option<(String, i64)> = guard
            .query_row(
                "SELECT id, last_seen_at FROM devices WHERE token_hash = ?1 AND revoked_at IS NULL",
                params![token_hash.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((id, last_seen_at)) = found else {
            return Ok(None);
        };
        if now.saturating_sub(last_seen_at) >= 60 {
            let _ = guard.execute(
                "UPDATE devices SET last_seen_at = ?1 WHERE id = ?2",
                params![now, id],
            );
        }
        Ok(Some(id))
    }

    pub fn is_device_active(&self, device_id: &str) -> Result<bool> {
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let active: Option<i64> = guard
            .query_row(
                "SELECT 1 FROM devices WHERE id = ?1 AND revoked_at IS NULL",
                params![device_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(active.is_some())
    }

    pub fn list_devices(&self) -> Result<Vec<DeviceRow>> {
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = guard.prepare(
            "SELECT id, label, created_at, last_seen_at, revoked_at
             FROM devices ORDER BY created_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(DeviceRow {
                    id: row.get(0)?,
                    label: row.get(1)?,
                    created_at: row.get(2)?,
                    last_seen_at: row.get(3)?,
                    revoked_at: row.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool> {
        let guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let changed = guard.execute(
            "UPDATE devices SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL",
            params![now_epoch(), device_id],
        )?;
        Ok(changed > 0)
    }
}

fn ensure_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn sanitize_label(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    if cleaned.is_empty() {
        fallback.to_owned()
    } else {
        cleaned
    }
}

pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn sha256(raw: &str) -> [u8; 32] {
    Sha256::digest(raw.as_bytes()).into()
}

fn random_secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("random token failure: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn random_id(prefix: &str) -> Result<String> {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("random id failure: {e}"))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{prefix}_{hex}"))
}

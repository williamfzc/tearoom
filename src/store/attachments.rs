//! Validated attachment bytes and Record references.
//!
//! Attachments stay in the owning Project or Task `files/` directory. Records
//! carry only the small, portable reference returned here; the append boundary
//! checks that every reference still points at the same local file.
use anyhow::{bail, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

pub const MAX_ATTACHMENT_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ATTACHMENT_COUNT: usize = 8;
pub const MAX_ATTACHMENT_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct AttachmentRef {
    pub file: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub sha256: String,
}

/// Decode and persist one browser upload. The generated file name is never
/// derived directly from user input, so the display name cannot escape files/.
pub fn save(directory: &Path, name: &str, mime: &str, encoded: &str) -> Result<AttachmentRef> {
    let name = display_name(name)?;
    let mime = validate_mime(mime)?;
    if encoded.len() > (MAX_ATTACHMENT_BYTES * 4 / 3) + 16 {
        bail!(
            "attachment exceeds {} MiB",
            MAX_ATTACHMENT_BYTES / 1024 / 1024
        );
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .context("attachment data is not valid base64")?;
    if bytes.is_empty() {
        bail!("attachment is empty");
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        bail!(
            "attachment exceeds {} MiB",
            MAX_ATTACHMENT_BYTES / 1024 / 1024
        );
    }
    fs::create_dir_all(directory)?;
    let digest = Sha256::digest(&bytes);
    let sha256 = hex::encode(digest);
    let file = format!("attachment-{}{}", &sha256[..24], safe_extension(&name));
    let path = directory.join(&file);
    if !path.exists() {
        let mut temp = tempfile::NamedTempFile::new_in(directory)
            .with_context(|| format!("cannot create attachment {}", path.display()))?;
        temp.write_all(&bytes)?;
        temp.as_file_mut().flush()?;
        match temp.persist_noclobber(&path) {
            Ok(_) => {}
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.error.into()),
        }
    }
    let stored = read_safe(directory, &file)?;
    if stored != bytes {
        bail!("attachment hash collision or changed file");
    }
    Ok(AttachmentRef {
        file,
        name,
        mime,
        size: bytes.len() as u64,
        sha256,
    })
}

/// Validate references before a Record is appended. This prevents a Record
/// from claiming an absent, redirected, oversized, or mismatched file.
pub fn validate(directory: &Path, refs: &[AttachmentRef]) -> Result<()> {
    if refs.len() > MAX_ATTACHMENT_COUNT {
        bail!("a message may contain at most {MAX_ATTACHMENT_COUNT} attachments");
    }
    let mut total = 0u64;
    let mut seen = std::collections::HashSet::new();
    for attachment in refs {
        if !seen.insert(&attachment.file) {
            bail!("attachment {:?} is listed more than once", attachment.file);
        }
        validate_file_name(&attachment.file)?;
        validate_name(&attachment.name)?;
        validate_mime(&attachment.mime)?;
        if attachment.size == 0 || attachment.size > MAX_ATTACHMENT_BYTES as u64 {
            bail!("attachment {:?} has an invalid size", attachment.name);
        }
        if attachment.sha256.len() != 64
            || !attachment.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            bail!("attachment {:?} has an invalid sha256", attachment.name);
        }
        total = total
            .checked_add(attachment.size)
            .ok_or_else(|| anyhow::anyhow!("attachment size overflow"))?;
        if total > MAX_ATTACHMENT_TOTAL_BYTES {
            bail!(
                "attachments exceed {} MiB total",
                MAX_ATTACHMENT_TOTAL_BYTES / 1024 / 1024
            );
        }
        let bytes = read_safe(directory, &attachment.file)?;
        if bytes.len() as u64 != attachment.size
            || hex::encode(Sha256::digest(&bytes)) != attachment.sha256
        {
            bail!(
                "attachment {:?} no longer matches its message reference",
                attachment.name
            );
        }
    }
    Ok(())
}

/// Read the Record's optional attachment array while keeping old text and old
/// structured Records valid.
pub fn from_content(value: &Value) -> Result<Vec<AttachmentRef>> {
    let Some(raw) = value.get("attachments") else {
        return Ok(Vec::new());
    };
    serde_json::from_value(raw.clone()).context("attachments must be an array of references")
}

/// Parse the compact JSON reference accepted by CLI/Tauri send commands.
pub fn parse_references(raw: &[String]) -> Result<Vec<AttachmentRef>> {
    raw.iter()
        .map(|item| serde_json::from_str(item).context("invalid attachment reference"))
        .collect()
}

fn read_safe(directory: &Path, file: &str) -> Result<Vec<u8>> {
    validate_file_name(file)?;
    let path = directory.join(file);
    let meta = fs::symlink_metadata(&path).with_context(|| format!("missing attachment {file}"))?;
    if !meta.is_file() {
        bail!("attachment {file:?} is not a regular file");
    }
    let root = directory.canonicalize().with_context(|| {
        format!(
            "cannot resolve attachment directory {}",
            directory.display()
        )
    })?;
    let resolved = path
        .canonicalize()
        .with_context(|| format!("cannot resolve attachment {file}"))?;
    if resolved.parent() != Some(root.as_path()) {
        bail!("attachment {file:?} escapes files/");
    }
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_ATTACHMENT_BYTES as u64) as usize);
    fs::File::open(&resolved)?
        .take((MAX_ATTACHMENT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        bail!("attachment {file:?} exceeds the size limit");
    }
    Ok(bytes)
}

fn display_name(raw: &str) -> Result<String> {
    let name = Path::new(raw)
        .file_name()
        .and_then(|part| part.to_str())
        .unwrap_or("")
        .trim();
    validate_name(name)?;
    Ok(name.to_owned())
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 200
        || name.chars().any(|c| c.is_control())
    {
        bail!("attachment name is empty, too long, or contains control characters");
    }
    Ok(())
}

fn validate_file_name(file: &str) -> Result<()> {
    let path = Path::new(file);
    if file.is_empty()
        || !file.starts_with("attachment-")
        || file.contains(['/', '\\', '\0'])
        || !matches!(
            path.components().next(),
            Some(std::path::Component::Normal(_))
        )
        || path.components().count() != 1
    {
        bail!("attachment file must be one generated name inside files/");
    }
    Ok(())
}

fn safe_extension(name: &str) -> String {
    let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) else {
        return String::new();
    };
    if ext.len() <= 12 && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        format!(".{ext}")
    } else {
        String::new()
    }
}

fn validate_mime(mime: &str) -> Result<String> {
    let mime = mime.trim().to_ascii_lowercase();
    if mime.is_empty()
        || mime.len() > 128
        || mime.chars().any(|c| c.is_control() || c == ';')
        || !mime.contains('/')
    {
        bail!("attachment MIME type is invalid");
    }
    Ok(mime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_validates_hash_bound_reference() {
        let dir = tempfile::tempdir().unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(b"hello");
        let reference = save(dir.path(), "../hello.txt", "text/plain", &encoded).unwrap();
        assert_eq!(reference.name, "hello.txt");
        validate(dir.path(), &[reference]).unwrap();
    }

    #[test]
    fn rejects_path_reference() {
        let err = validate_file_name("attachment-a/../../secret").unwrap_err();
        assert!(err.to_string().contains("one generated name"));
    }
}

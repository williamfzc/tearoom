//! Generates an embedded asset lookup table from `app/dist` when built.
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dist = manifest.join("app/dist");
    println!("cargo:rerun-if-changed={}", dist.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let mut out = File::create(out_dir.join("embedded_ui.rs")).expect("create embedded_ui.rs");

    writeln!(
        out,
        "pub fn get(path: &str) -> Option<(&'static str, &'static [u8])> {{"
    )
    .unwrap();

    if dist.join("index.html").is_file() {
        let mut files = Vec::new();
        collect_files(&dist, &dist, &mut files);
        files.sort();
        writeln!(out, "    match path {{").unwrap();
        for (rel, full) in files {
            let mime = mime_for(&rel);
            let abs = full.canonicalize().expect("canonical asset path");
            let abs_str = abs.to_string_lossy();
            writeln!(
                out,
                "        {rel:?} => Some(({mime:?}, include_bytes!({abs_str:?}))),"
            )
            .unwrap();
        }
        writeln!(out, "        _ => None,").unwrap();
        writeln!(out, "    }}").unwrap();
    } else {
        writeln!(out, "    let _ = path;").unwrap();
        writeln!(out, "    None").unwrap();
    }
    writeln!(out, "}}").unwrap();

    let mcp_dist = manifest.join("app/dist-mcp");
    let mcp_index = mcp_dist.join("index.html");
    println!("cargo:rerun-if-changed={}", mcp_dist.display());
    println!("cargo:rerun-if-changed={}", mcp_index.display());
    let mut mcp_out =
        File::create(out_dir.join("embedded_mcp_ui.rs")).expect("create embedded_mcp_ui.rs");
    if mcp_index.is_file() {
        let abs = mcp_index.canonicalize().expect("canonical mcp index path");
        let abs_str = abs.to_string_lossy();
        writeln!(
            mcp_out,
            "pub fn html() -> Option<&'static [u8]> {{ Some(include_bytes!({abs_str:?})) }}"
        )
        .unwrap();
    } else {
        writeln!(mcp_out, "pub fn html() -> Option<&'static [u8]> {{ None }}").unwrap();
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_str, path));
            }
        }
    }
}

fn mime_for(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "json" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

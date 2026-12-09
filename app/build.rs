//! Build script for the Tearoom desktop app: watches `ui/` assets and invokes `tauri_build`.
use std::path::Path;

fn watch_dir(dir: &Path) {
    println!("cargo:rerun-if-changed={}", dir.display());
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                watch_dir(&path);
            } else {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
}

fn main() {
    watch_dir(Path::new("ui"));
    watch_dir(Path::new("dist"));
    tauri_build::build();
}

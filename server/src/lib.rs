//! Headless Tearoom workspace API and HTTP/SSE/WS gateway crate.
//! Keeps core `tearoom` free of async/HTTP crates and `app` a thin Tauri shell.
pub mod gateway;
pub mod workspace;

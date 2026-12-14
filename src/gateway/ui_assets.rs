//! Serves the compiled `app/dist/` bundle (embedded or `--ui-dir` override).
use super::auth::GatewayState;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, Response, StatusCode};
use std::path::{Component, Path as FsPath};

mod embedded_ui {
    include!(concat!(env!("OUT_DIR"), "/embedded_ui.rs"));
}

pub async fn index(State(state): State<GatewayState>) -> Response<Body> {
    serve_path(&state, "index.html")
}

pub async fn asset(State(state): State<GatewayState>, Path(path): Path<String>) -> Response<Body> {
    serve_path(&state, &path)
}

fn serve_path(state: &GatewayState, rel: &str) -> Response<Body> {
    if !is_safe_rel(rel) {
        return not_found();
    }
    if let Some(dir) = &state.ui_dir {
        let candidate = dir.join(rel);
        if let (Ok(canon_root), Ok(canon_file)) = (dir.canonicalize(), candidate.canonicalize()) {
            if canon_file.starts_with(&canon_root) && canon_file.is_file() {
                if let Ok(bytes) = std::fs::read(&canon_file) {
                    return ok_response(mime_for(rel), bytes);
                }
            }
        }
        return not_found();
    }
    match embedded_ui::get(rel) {
        Some((mime, bytes)) => ok_response(mime, bytes.to_vec()),
        None => not_found(),
    }
}

fn is_safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\\')
        && !rel.starts_with('/')
        && FsPath::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

fn ok_response(mime: &str, bytes: Vec<u8>) -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| not_found())
}

fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::from("Not found"))
        .unwrap()
}

fn mime_for(path: &str) -> &'static str {
    match FsPath::new(path)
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

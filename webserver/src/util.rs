//! Common helpers: API errors, running commands, reading files, interface language.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// Error sent to the browser as `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.into())
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError::internal(e.to_string())
    }
}

pub type ApiResult = Result<Json<Value>, ApiError>;

pub fn ok() -> ApiResult {
    Ok(Json(json!({ "ok": true })))
}

/// Runs a command and returns its stdout; error if it fails.
pub async fn run(cmd: &str, args: &[&str]) -> Result<String, ApiError> {
    let out = tokio::process::Command::new(cmd)
        .args(args)
        .output()
        .await
        .map_err(|e| ApiError::internal(format!("{cmd}: {e}")))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() };
        return Err(ApiError::internal(format!("{cmd} {}: {msg}", args.join(" "))));
    }
    Ok(stdout)
}

/// Like `run`, but passes some text on stdin (e.g. chpasswd).
pub async fn run_stdin(cmd: &str, args: &[&str], input: &str) -> Result<String, ApiError> {
    use tokio::io::AsyncWriteExt;
    let mut child = tokio::process::Command::new(cmd)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| ApiError::internal(format!("{cmd}: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).await?;
    }
    let out = child.wait_with_output().await?;
    if !out.status.success() {
        return Err(ApiError::internal(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr).trim())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Content of a file without trailing whitespace ("" if unreadable).
pub fn read(path: &str) -> String {
    std::fs::read_to_string(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn read_num(path: &str) -> Option<f64> {
    read(path).parse().ok()
}

/// Removes ANSI colour codes (iwctl output).
pub fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Splits a table row into columns separated by 2 or more spaces.
pub fn columns(line: &str) -> Vec<String> {
    line.trim().split("  ").map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// Writes a file atomically (temporary file + rename).
pub fn write_atomic(path: impl AsRef<std::path::Path>, content: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let path = path.as_ref();
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    // created with its final mode: a secret is never readable by others, not even for a moment
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&tmp)?;
    f.write_all(content)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode))?;
    std::fs::rename(&tmp, path)
}

/// Changes the owner (numeric uid/gid) of a file.
pub fn chown(path: impl AsRef<std::path::Path>, uid: u32, gid: u32) -> std::io::Result<()> {
    std::os::unix::fs::chown(path, Some(uid), Some(gid))
}

/// Last `n` lines of a text.
pub fn tail(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Valid name for services, users, etc.
pub fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) && !s.starts_with('.')
}

/// Runs a command "after the reply" (reboot, IP change...): in the background, without waiting.
pub fn spawn_later(script: &str) {
    let _ = std::process::Command::new("setsid")
        .args(["sh", "-c", script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

// ------------------------------------------------------------------ interface language

tokio::task_local! {
    /// Language of the request being served: true = Italian. Set by `language_layer`.
    static ITALIAN: bool;
}

/// True if the browser asked for Italian (header `X-Lang: it`). Outside a request: English.
pub fn italian() -> bool {
    ITALIAN.try_with(|it| *it).unwrap_or(false)
}

/// Message in the browser's language: `tr!("English {x}", "Italiano {x}", args...)`.
/// Logs and files always use English: they are written outside requests.
#[macro_export]
macro_rules! tr {
    ($en:literal, $it:literal $(, $arg:expr)* $(,)?) => {
        if $crate::util::italian() { format!($it $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}

/// Middleware: reads the language chosen in the panel and keeps it for the whole request.
pub async fn language_layer(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let it = req.headers().get("x-lang").and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("it"));
    ITALIAN.scope(it, next.run(req)).await
}

/// `spawn_blocking` that keeps the language of the request.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, tokio::task::JoinError> {
    let it = italian();
    tokio::task::spawn_blocking(move || ITALIAN.sync_scope(it, f)).await
}

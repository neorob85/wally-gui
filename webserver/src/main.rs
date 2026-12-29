// wally-web: web panel to configure and update the wall tablets (postmarketOS / Alpine).
//
// A single program: REST API + embedded web pages (web/ folder) + WebSocket terminal.
// It runs as root (OpenRC service wally-web) and listens on the port set in
// /var/lib/wally/config/web.toml (80). The files it uses are listed in gui/src/paths.rs.

mod cameras_api;
mod onvif;
mod composer;
mod gui;
mod nuki;
mod settings;
mod sys;
mod term;
mod update;
mod util;
mod webcam_api;
mod wifi;
// Layout format, discovery parser and file paths: the same files as the display app
#[path = "../../gui/src/cameras.rs"]
mod cameras;
#[path = "../../gui/src/discovery.rs"]
mod discovery;
#[path = "../../gui/src/layout.rs"]
mod layout;
#[path = "../../gui/src/paths.rs"]
mod paths;
#[path = "../../gui/src/webcam.rs"]
mod webcam;

use axum::extract::DefaultBodyLimit;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

/// Web pages embedded in the program at build time.
#[derive(rust_embed::Embed)]
#[folder = "web/"]
struct Assets;

/// Icons and fonts of the display app, used by the composer preview (path `hud/...`).
#[derive(rust_embed::Embed)]
#[folder = "../gui/assets/"]
struct HudAssets;

async fn version() -> Json<serde_json::Value> {
    Json(json!({ "version": update::current_version(), "web": env!("CARGO_PKG_VERSION") }))
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    let hud = path.strip_prefix("hud/").and_then(HudAssets::get);
    match hud.or_else(|| Assets::get(path)).or_else(|| if path.contains('.') { None } else { Assets::get("index.html") }) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            let cache = if path.starts_with("vendor/") { "public, max-age=86400" } else { "no-cache" };
            ([(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())], file.data).into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

#[tokio::main]
async fn main() {
    let cfg = settings::load();
    if !paths::web_config().exists() {
        let _ = settings::save(&cfg);
    }
    if settings::test_root().is_none() {
        tokio::spawn(async {
            sys::repair_ntp().await;
            sys::repair_audio().await;
        });
        tokio::spawn(update::migrate_later());
    }

    let api = Router::new()
        .route("/version", get(version))
        .route("/status", get(sys::status))
        .route("/power", post(sys::power))
        .route("/hostname", get(sys::hostname_get).post(sys::hostname_set))
        .route("/time", get(sys::time_get).post(sys::time_set))
        .route("/display", get(sys::display_get).post(sys::display_set))
        .route("/password", post(sys::password))
        .route("/sshkeys", get(sys::sshkeys_get).post(sys::sshkeys_set))
        .route("/services", get(sys::services))
        .route("/services/{name}/{action}", post(sys::service_action))
        .route("/logs", get(sys::logs))
        .route("/backup", get(sys::backup))
        .route("/restore", post(sys::restore))
        .route("/wifi", get(wifi::status))
        .route("/wifi/scan", post(wifi::scan))
        .route("/wifi/connect", post(wifi::connect))
        .route("/wifi/forget", post(wifi::forget))
        .route("/network/ip", get(wifi::ip_get).post(wifi::ip_set))
        .route("/gui/config", get(gui::config_get).post(gui::config_set))
        .route("/gui/state", get(gui::state))
        .route("/gui/restart", post(gui::restart))
        .route("/gui/layout", get(composer::layout_get).post(composer::layout_set).layer(DefaultBodyLimit::max(4 * 1024 * 1024)))
        .route("/gui/discover", post(composer::discover))
        .route("/gui/listen", post(composer::listen))
        .route("/gui/screenshot", post(composer::screenshot))
        .route("/gui/cameras", get(cameras_api::list).post(cameras_api::save))
        .route("/gui/cameras/onvif", post(cameras_api::onvif))
        .route("/gui/cameras/test", post(cameras_api::test))
        .route("/webcam", get(webcam_api::get).post(webcam_api::save))
        .route("/webcam/picture", post(webcam_api::picture))
        .route("/webcam/ffmpeg", post(webcam_api::install_ffmpeg))
        .route("/nuki", get(nuki::status).post(nuki::command))
        .route("/update", get(update::info))
        .route("/update/settings", post(update::settings_set))
        .route("/update/check", post(update::check))
        .route("/update/install", post(update::install_remote))
        .route("/update/upload", post(update::upload).layer(DefaultBodyLimit::max(128 * 1024 * 1024)))
        .route("/update/rollback", post(update::rollback))
        .route("/terminal", get(term::ws))
        .layer(axum::middleware::from_fn(util::language_layer));

    let app = Router::new().nest("/api", api).fallback(static_handler);

    tokio::spawn(update::auto_loop());
    nuki::start();

    // during tests on a PC only from this computer: the panel has no login and offers a terminal
    let ip = if settings::test_root().is_some() { "127.0.0.1" } else { "0.0.0.0" };
    let addr = format!("{ip}:{}", cfg.port);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| panic!("cannot listen on {addr}: {e}"));
    println!("wally-web {} (firmware {}) on http://{addr}", env!("CARGO_PKG_VERSION"), update::current_version());
    axum::serve(listener, app).await.expect("server stopped");
}

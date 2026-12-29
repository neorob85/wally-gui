//! Webcam: camera and microphone of the tablet as an RTSP stream. Here only the settings: the
//! stream is made by the display app (`gui/src/rtsp.rs`), which writes its state in the run folder.

use crate::cameras_api::ask_picture;
use crate::util::{self, ApiError, ApiResult};
use crate::webcam::Webcam;
use crate::{gui, paths};
use crate::tr;
use axum::Json;
use serde::Deserialize;
use serde_json::{Value, json};

fn read() -> Webcam {
    std::fs::read_to_string(paths::webcam()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn write(w: &Webcam) -> Result<(), ApiError> {
    w.check().map_err(ApiError::bad)?;
    let text = serde_json::to_string_pretty(w).map_err(|e| ApiError::internal(e.to_string()))?;
    gui::write_user_file(paths::webcam(), text.as_bytes())
}

/// Settings without the password, and what the app says of cameras and stream.
pub async fn get() -> ApiResult {
    let w = read();
    let mut config = serde_json::to_value(&w).map_err(|e| ApiError::internal(e.to_string()))?;
    config.as_object_mut().unwrap().remove("password");
    let running = util::run("pidof", &[paths::gui_service()]).await.is_ok();
    // the file of a stopped app is old: it says nothing about now
    let state: Value = std::fs::read_to_string(paths::run_dir().join("webcam.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    Ok(Json(json!({
        "config": config,
        "has_password": !w.password.is_empty(),
        "saved": paths::webcam().exists(),
        "running": running || crate::settings::test_root().is_some(),
        "ffmpeg": std::path::Path::new("/usr/bin/ffmpeg").exists(),
        "state": state,
    })))
}

/// Settings sent by the browser: with `keep_password` the saved one stays.
#[derive(Deserialize)]
pub struct Input {
    #[serde(flatten)]
    config: Webcam,
    #[serde(default)]
    keep_password: bool,
}

impl Input {
    fn complete(self, saved: &Webcam) -> Webcam {
        let mut w = self.config;
        if self.keep_password {
            w.password = saved.password.clone();
        }
        w
    }
}

pub async fn save(Json(r): Json<Input>) -> ApiResult {
    let w = r.complete(&read());
    if w.login && w.password.is_empty() {
        return Err(ApiError::bad(tr!("choose a password, or turn the login off", "scegli una password, oppure disattiva l'accesso con password")));
    }
    write(&w)?;
    get().await
}

/// Picture of the camera with the rotation being chosen; it works also with the webcam off.
pub async fn picture(Json(r): Json<Value>) -> ApiResult {
    let ask = json!({ "camera": r["camera"], "rotation": r["rotation"], "mirror": r["mirror"] });
    ask_picture("webcam.request", &ask.to_string()).await
}

/// Installs the program that compresses audio and video.
pub async fn install_ffmpeg() -> ApiResult {
    util::run("apk", &["add", "ffmpeg"]).await?;
    util::ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_kept_only_if_asked() {
        let saved = Webcam { password: "x".into(), ..Default::default() };
        let ask = |t: &str| serde_json::from_str::<Input>(t).unwrap().complete(&saved);
        assert!(ask(r#"{"user":"a","keep_password":true}"#).password == "x");
        assert!(ask(r#"{"user":"a","password":"y"}"#).password == "y");
        assert!(ask(r#"{"user":"a"}"#).password.is_empty());
    }
}

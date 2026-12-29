//! Cameras: list (passwords are never sent back to the browser) and test from the tablet.

use crate::cameras::{Camera, Cameras};
use crate::util::{self, ApiError, ApiResult};
use crate::{gui, paths};
use crate::tr;
use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// Only one test at a time: it uses files with fixed names.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn read() -> Result<Cameras, ApiError> {
    match std::fs::read_to_string(paths::cameras()) {
        Ok(t) => Cameras::parse(&t).map_err(ApiError::internal),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Cameras::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn write(c: &Cameras) -> Result<(), ApiError> {
    c.check().map_err(ApiError::bad)?;
    let text = serde_json::to_string_pretty(c).map_err(|e| ApiError::internal(e.to_string()))?;
    gui::write_user_file(paths::cameras(), text.as_bytes())
}

fn public(c: &Camera) -> Value {
    json!({ "id": c.id, "name": c.name, "stream": c.stream, "snapshot": c.snapshot, "user": c.user, "onvif": c.onvif, "has_password": !c.password.is_empty() })
}

pub async fn list() -> ApiResult {
    Ok(Json(json!({ "cameras": read()?.cameras.iter().map(public).collect::<Vec<_>>() })))
}

/// Camera sent by the browser: `password` is missing if it was not typed again.
#[derive(Deserialize)]
pub struct Input {
    #[serde(flatten)]
    camera: Camera,
    #[serde(default)]
    keep_password: bool,
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).unwrap_or("").split(['/', '?', ':']).next().unwrap_or("")
}

impl Input {
    /// Takes back the saved password, but only for the same address: otherwise whoever opens the
    /// panel could get it sent somewhere else by changing the destination.
    fn complete(self, saved: &Cameras) -> Result<Camera, ApiError> {
        let mut c = self.camera;
        if self.keep_password {
            let old = saved.get(&c.id).ok_or_else(|| ApiError::bad(tr!("type the password again", "riscrivi la password")))?;
            let same = host(&c.stream) == host(&old.stream) && (c.snapshot.is_empty() || host(&c.snapshot) == host(&old.stream) || host(&c.snapshot) == host(&old.snapshot));
            if !same && !old.password.is_empty() {
                return Err(ApiError::bad(tr!("«{}»: the address changed, type the password again", "«{}»: l'indirizzo è cambiato, riscrivi la password", c.name)));
            }
            c.password = old.password.clone();
        }
        Ok(c)
    }
}

#[derive(Deserialize)]
pub struct SaveReq {
    cameras: Vec<Input>,
}

pub async fn save(Json(r): Json<SaveReq>) -> ApiResult {
    let saved = read()?;
    let cameras = r.cameras.into_iter().map(|c| c.complete(&saved)).collect::<Result<Vec<_>, _>>()?;
    write(&Cameras { cameras })?;
    list().await
}

#[derive(Deserialize)]
pub struct OnvifReq {
    #[serde(default)]
    id: String,
    address: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    keep_password: bool,
}

/// Asks the camera for its streams. Saves nothing.
pub async fn onvif(Json(r): Json<OnvifReq>) -> ApiResult {
    let (host, _) = crate::onvif::parse_address(&r.address).map_err(ApiError::bad)?;
    // same rule as saving: the saved password only goes to the camera it belongs to
    let camera = Camera { id: r.id, name: "camera".into(), stream: format!("rtsp://{host}/"), user: r.user, password: r.password, ..Default::default() };
    let c = Input { camera, keep_password: r.keep_password }.complete(&read()?)?;
    let found = util::blocking(move || crate::onvif::discover(&r.address, &c.user, &c.password)).await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(json!(found)))
}

/// Lets the display app test the camera, i.e. exactly the program that will show it.
pub async fn test(Json(r): Json<Input>) -> ApiResult {
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, tr!("a test is already running", "c'è già una prova in corso")))?;
    let cam = r.complete(&read()?)?;
    cam.check().map_err(ApiError::bad)?;
    // the file contains the password: readable only by the app user, which deletes it at once
    wait_picture("cam.request", &serde_json::to_string(&cam).map_err(|e| ApiError::internal(e.to_string()))?).await
}

/// Asks the display app for a picture through a file of the run folder.
pub async fn ask_picture(request: &str, content: &str) -> ApiResult {
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, tr!("a test is already running", "c'è già una prova in corso")))?;
    wait_picture(request, content).await
}

/// To be called with `BUSY` locked.
async fn wait_picture(request: &str, content: &str) -> ApiResult {
    let dir = paths::run_dir();
    let path = |n: &str| dir.join(n);
    for f in ["cam.png", "cam.json", "cam.error"] {
        let _ = std::fs::remove_file(path(f));
    }
    gui::write_user_file(&path(request), content.as_bytes())?;
    for i in 0..450 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Ok(e) = std::fs::read_to_string(path("cam.error")) {
            let _ = std::fs::remove_file(path("cam.error"));
            return Err(ApiError(StatusCode::BAD_GATEWAY, e));
        }
        if let Ok(t) = std::fs::read_to_string(path("cam.json")) {
            use base64::Engine;
            let mut info: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
            let png = std::fs::read(path("cam.png"))?;
            info["image"] = json!(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)));
            let _ = std::fs::remove_file(path("cam.json"));
            let _ = std::fs::remove_file(path("cam.png"));
            return Ok(Json(info));
        }
        if i == 50 && path(request).exists() {
            break; // nobody read it
        }
    }
    let _ = std::fs::remove_file(path(request));
    Err(ApiError::internal(tr!("the display app does not respond: is it running?", "l'app grafica non risponde: è avviata?")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_only_for_the_same_address() {
        let old = Camera { id: "a".into(), name: "A".into(), stream: "rtsp://xxx.xxx.xxx.xxx:554/sub".into(), password: "x".into(), ..Default::default() };
        let saved = Cameras { cameras: vec![old.clone()] };
        let ask = |stream: &str, snapshot: &str| Input { camera: Camera { stream: stream.into(), snapshot: snapshot.into(), password: String::new(), ..old.clone() }, keep_password: true }.complete(&saved);
        assert!(ask("rtsp://xxx.xxx.xxx.xxx/other", "http://xxx.xxx.xxx.xxx/x").is_ok_and(|c| c.password == "x"));
        assert!(ask("rtsp://yyy.yyy.yyy.yyy/sub", "").is_err());
        assert!(ask("rtsp://xxx.xxx.xxx.xxx/sub", "http://yyy.yyy.yyy.yyy/x").is_err());
    }
}

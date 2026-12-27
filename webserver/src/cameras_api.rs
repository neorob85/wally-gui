//! Telecamere: elenco (con le password mai rimandate al browser) e prova dal tablet.

use crate::cameras::{Camera, Cameras};
use crate::util::{ApiError, ApiResult};
use crate::{gui, settings};
use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// Una sola prova alla volta: usa file con nomi fissi.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn read() -> Result<Cameras, ApiError> {
    match std::fs::read_to_string(settings::file(settings::GUI_CAMERAS)) {
        Ok(t) => Cameras::parse(&t).map_err(ApiError::internal),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Cameras::default()),
        Err(e) => Err(e.into()),
    }
}

pub fn write(c: &Cameras) -> Result<(), ApiError> {
    c.check().map_err(ApiError::bad)?;
    let text = serde_json::to_string_pretty(c).map_err(|e| ApiError::internal(e.to_string()))?;
    gui::write_user_file(&settings::file(settings::GUI_CAMERAS), text.as_bytes())
}

fn public(c: &Camera) -> Value {
    json!({ "id": c.id, "name": c.name, "stream": c.stream, "snapshot": c.snapshot, "user": c.user, "onvif": c.onvif, "has_password": !c.password.is_empty() })
}

pub async fn list() -> ApiResult {
    Ok(Json(json!({ "cameras": read()?.cameras.iter().map(public).collect::<Vec<_>>() })))
}

/// Telecamera mandata dal browser: `password` manca se non è stata riscritta.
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
    /// Riprende la password salvata, ma solo per lo stesso indirizzo: altrimenti chi apre il
    /// pannello potrebbe farsela mandare cambiando la destinazione.
    fn complete(self, saved: &Cameras) -> Result<Camera, ApiError> {
        let mut c = self.camera;
        if self.keep_password {
            let old = saved.get(&c.id).ok_or_else(|| ApiError::bad("riscrivi la password"))?;
            let same = host(&c.stream) == host(&old.stream) && (c.snapshot.is_empty() || host(&c.snapshot) == host(&old.stream) || host(&c.snapshot) == host(&old.snapshot));
            if !same && !old.password.is_empty() {
                return Err(ApiError::bad(format!("«{}»: l'indirizzo è cambiato, riscrivi la password", c.name)));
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

/// Chiede alla telecamera i suoi flussi. Non salva nulla.
pub async fn onvif(Json(r): Json<OnvifReq>) -> ApiResult {
    let (host, _) = crate::onvif::parse_address(&r.address).map_err(ApiError::bad)?;
    // stessa regola del salvataggio: la password salvata va solo alla telecamera a cui appartiene
    let camera = Camera { id: r.id, name: "telecamera".into(), stream: format!("rtsp://{host}/"), user: r.user, password: r.password, ..Default::default() };
    let c = Input { camera, keep_password: r.keep_password }.complete(&read()?)?;
    let found = tokio::task::spawn_blocking(move || crate::onvif::discover(&r.address, &c.user, &c.password)).await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(json!(found)))
}

/// Fa provare la telecamera all'app grafica, cioè proprio a chi dovrà mostrarla.
pub async fn test(Json(r): Json<Input>) -> ApiResult {
    let _guard = BUSY.try_lock().map_err(|_| ApiError(StatusCode::CONFLICT, "c'è già una prova in corso".into()))?;
    let cam = r.complete(&read()?)?;
    cam.check().map_err(ApiError::bad)?;
    let dir = settings::file(settings::GUI_CACHE);
    let path = |n: &str| format!("{dir}/{n}");
    for f in ["cam.png", "cam.json", "cam.error"] {
        let _ = std::fs::remove_file(path(f));
    }
    // il file contiene la password: leggibile solo dall'utente dell'app, che lo elimina subito
    gui::write_user_file(&path("cam.request"), serde_json::to_string(&cam).map_err(|e| ApiError::internal(e.to_string()))?.as_bytes())?;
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
        if i == 50 && std::path::Path::new(&path("cam.request")).exists() {
            break; // nessuno l'ha letta
        }
    }
    let _ = std::fs::remove_file(path("cam.request"));
    Err(ApiError::internal("l'app grafica non risponde: è avviata?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_solo_allo_stesso_indirizzo() {
        let old = Camera { id: "a".into(), name: "A".into(), stream: "rtsp://xxx.xxx.xxx.xxx:554/sub".into(), password: "x".into(), ..Default::default() };
        let saved = Cameras { cameras: vec![old.clone()] };
        let ask = |stream: &str, snapshot: &str| Input { camera: Camera { stream: stream.into(), snapshot: snapshot.into(), password: String::new(), ..old.clone() }, keep_password: true }.complete(&saved);
        assert!(ask("rtsp://xxx.xxx.xxx.xxx/altro", "http://xxx.xxx.xxx.xxx/x").is_ok_and(|c| c.password == "x"));
        assert!(ask("rtsp://yyy.yyy.yyy.yyy/sub", "").is_err());
        assert!(ask("rtsp://xxx.xxx.xxx.xxx/sub", "http://yyy.yyy.yyy.yyy/x").is_err());
    }
}

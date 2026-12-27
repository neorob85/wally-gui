//! Configurazione dell'app grafica (tab3-gui).
//!
//! La configurazione è un file TOML di proprietà dell'utente `user`; il browser la riceve e
//! la rimanda come JSON. Dopo il salvataggio l'app viene riavviata.

use crate::settings;
use crate::util::{self, ok, run, ApiError, ApiResult};
use axum::Json;
use serde_json::{json, Value};

pub fn write_config_text(text: &str) -> Result<(), ApiError> {
    // deve essere TOML valido con almeno il broker MQTT
    let v: toml::Value = toml::from_str(text).map_err(|e| ApiError::bad(format!("configurazione non valida: {e}")))?;
    if v.get("mqtt").and_then(|m| m.get("host")).and_then(|h| h.as_str()).is_none_or(|h| h.trim().is_empty()) {
        return Err(ApiError::bad("manca l'indirizzo del broker MQTT"));
    }
    write_user_file(&settings::file(settings::GUI_CONFIG), text.as_bytes())
}

/// Scrive un file dell'utente dell'app (il pannello gira come root).
pub fn write_user_file(path: &str, data: &[u8]) -> Result<(), ApiError> {
    let (uid, gid) = settings::gui_uid_gid();
    let chown = |p: &str| if settings::test_root().is_some() { Ok(()) } else { util::chown(p, uid, gid) };
    let dir = std::path::Path::new(path).parent().unwrap();
    std::fs::create_dir_all(dir)?;
    chown(&dir.to_string_lossy())?;
    util::write_atomic(path, data, 0o600)?;
    chown(path)?;
    Ok(())
}

pub async fn config_get() -> ApiResult {
    let text = std::fs::read_to_string(settings::file(settings::GUI_CONFIG)).unwrap_or_default();
    let v: toml::Value = toml::from_str(&text).unwrap_or(toml::Value::Table(Default::default()));
    let json = serde_json::to_value(v).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "config": json })))
}

/// Toglie i null (TOML non li ammette).
fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, strip_nulls(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().filter(|v| !v.is_null()).map(strip_nulls).collect()),
        other => other,
    }
}

pub async fn config_set(Json(body): Json<Value>) -> ApiResult {
    let cfg = strip_nulls(body.get("config").cloned().ok_or_else(|| ApiError::bad("manca 'config'"))?);
    let tv: toml::Value = toml::Value::try_from(cfg).map_err(|e| ApiError::bad(e.to_string()))?;
    let text = format!("# Configurazione di tab3-gui (scritta dal pannello web)\n\n{}", toml::to_string_pretty(&tv).map_err(|e| ApiError::internal(e.to_string()))?);
    write_config_text(&text)?;
    if body.get("restart").and_then(|r| r.as_bool()).unwrap_or(true) {
        run("rc-service", &["tab3-gui", "restart"]).await?;
    }
    ok()
}

/// Stato della connessione MQTT, dello schermo e del layout (file scritto dall'app).
pub async fn state() -> ApiResult {
    let state: Value = std::fs::read_to_string(settings::file(settings::GUI_STATE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let running = run("pidof", &["tab3-gui"]).await.is_ok();
    Ok(Json(json!({ "running": running, "state": state })))
}

pub async fn restart() -> ApiResult {
    run("rc-service", &["tab3-gui", "restart"]).await?;
    ok()
}

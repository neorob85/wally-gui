//! Configuration of the display app (wally-gui).
//!
//! The configuration is a TOML file that the app user can read; the browser receives it and
//! sends it back as JSON. After saving, the app is restarted.

use crate::paths;
use crate::settings;
use crate::tr;
use crate::util::{self, ok, run, ApiError, ApiResult};
use axum::Json;
use serde_json::{json, Value};
use std::path::Path;

pub fn write_config_text(text: &str) -> Result<(), ApiError> {
    // it must be valid TOML with at least the MQTT broker
    let v: toml::Value = toml::from_str(text).map_err(|e| ApiError::bad(tr!("invalid configuration: {e}", "configurazione non valida: {e}")))?;
    if v.get("mqtt").and_then(|m| m.get("host")).and_then(|h| h.as_str()).is_none_or(|h| h.trim().is_empty()) {
        return Err(ApiError::bad(tr!("the address of the MQTT broker is missing", "manca l'indirizzo del broker MQTT")));
    }
    write_user_file(paths::gui_config(), text.as_bytes())
}

/// Writes a file that the app must read (the panel runs as root).
///
/// New layout: owner root, group `wally`, mode 0640: the app can read it but not change it.
/// Legacy layout ("tab3"): owner `user`, mode 0600, as before.
pub fn write_user_file(path: impl AsRef<Path>, data: &[u8]) -> Result<(), ApiError> {
    use std::os::unix::fs::PermissionsExt;
    let path = path.as_ref();
    let test = settings::test_root().is_some();
    let (uid, gid) = settings::user_ids(paths::gui_user());
    let (owner, mode) = if paths::legacy() { (uid, 0o600) } else { (0, 0o640) };
    let dir = path.parent().unwrap();
    if !dir.exists() {
        std::fs::create_dir_all(dir)?;
        if !test {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o750))?;
            util::chown(dir, owner, gid)?;
        }
    }
    util::write_atomic(path, data, mode)?;
    if !test {
        util::chown(path, owner, gid)?;
    }
    Ok(())
}

pub async fn config_get() -> ApiResult {
    let text = std::fs::read_to_string(paths::gui_config()).unwrap_or_default();
    let v: toml::Value = toml::from_str(&text).unwrap_or(toml::Value::Table(Default::default()));
    let json = serde_json::to_value(v).map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({ "config": json })))
}

/// Removes the nulls (TOML does not allow them).
fn strip_nulls(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, strip_nulls(v))).collect()),
        Value::Array(a) => Value::Array(a.into_iter().filter(|v| !v.is_null()).map(strip_nulls).collect()),
        other => other,
    }
}

pub async fn config_set(Json(body): Json<Value>) -> ApiResult {
    let cfg = strip_nulls(body.get("config").cloned().ok_or_else(|| ApiError::bad(tr!("'config' is missing", "manca 'config'")))?);
    let tv: toml::Value = toml::Value::try_from(cfg).map_err(|e| ApiError::bad(e.to_string()))?;
    let text = format!("# Configuration of wally-gui (written by the web panel)\n\n{}", toml::to_string_pretty(&tv).map_err(|e| ApiError::internal(e.to_string()))?);
    write_config_text(&text)?;
    if body.get("restart").and_then(|r| r.as_bool()).unwrap_or(true) {
        run("rc-service", &[paths::gui_service(), "restart"]).await?;
    }
    ok()
}

/// State of the MQTT connection, of the screen and of the layout (file written by the app).
pub async fn state() -> ApiResult {
    let state: Value = std::fs::read_to_string(paths::gui_state()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let running = run("pidof", &[paths::gui_service()]).await.is_ok();
    Ok(Json(json!({ "running": running, "state": state })))
}

pub async fn restart() -> ApiResult {
    run("rc-service", &[paths::gui_service(), "restart"]).await?;
    ok()
}

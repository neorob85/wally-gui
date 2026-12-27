//! Terminale web: una shell (root) su uno pseudo-terminale, collegata al browser via WebSocket.
//!
//! Protocollo: il browser invia JSON `{"t":"i","d":"testo"}` (tasti) o `{"t":"r","c":colonne,"r":righe}`
//! (ridimensionamento); il server invia l'output della shell come messaggi binari.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub async fn ws(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|socket| async move {
        if let Err(e) = session(socket).await {
            eprintln!("terminale: {e}");
        }
    })
}

async fn session(socket: WebSocket) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let (pty, pts) = pty_process::open()?;
    pty.resize(pty_process::Size::new(24, 80))?;
    let mut child = pty_process::Command::new("/bin/ash")
        .arg("-l")
        .env("TERM", "xterm-256color")
        .env("HOME", "/root")
        .env("LANG", "C.UTF-8")
        .current_dir("/root")
        .kill_on_drop(true)
        .spawn(pts)?;
    let (mut reader, mut writer) = pty.into_split();
    let (mut ws_tx, mut ws_rx) = socket.split();

    // shell → browser
    let out = tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match reader.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if ws_tx.send(Message::Binary(buf[..n].to_vec().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
        let _ = ws_tx.send(Message::Close(None)).await;
    });

    // browser → shell
    while let Some(Ok(msg)) = ws_rx.next().await {
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        match v["t"].as_str() {
            Some("i") => {
                if let Some(d) = v["d"].as_str() {
                    if writer.write_all(d.as_bytes()).await.is_err() {
                        break;
                    }
                }
            }
            Some("r") => {
                let c = v["c"].as_u64().unwrap_or(80).clamp(10, 500) as u16;
                let r = v["r"].as_u64().unwrap_or(24).clamp(5, 300) as u16;
                let _ = writer.resize(pty_process::Size::new(r, c));
            }
            _ => {}
        }
        if out.is_finished() {
            break;
        }
    }
    out.abort();
    let _ = child.kill().await;
    Ok(())
}

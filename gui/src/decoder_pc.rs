//! Decoder per le prove sul PC (feature `desktop`): passa i dati a ffmpeg. Stesse funzioni di `mfc`.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8> }

pub struct Decoder { child: Child, stdin: ChildStdin, rx: Receiver<Frame> }

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        let mut child = Command::new("ffmpeg")
            .args("-v error -probesize 32 -flags low_delay -f h264 -i pipe: -f image2pipe -fps_mode passthrough -c:v ppm pipe:".split(' '))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || loop {
            let mut line = || { let mut s = String::new(); out.read_line(&mut s).ok().filter(|n| *n > 0)?; Some(s) };
            let (Some(_), Some(size), Some(_)) = (line(), line(), line()) else { return };
            let v: Vec<u32> = size.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            let mut rgb = vec![0; (v[0] * v[1] * 3) as usize];
            if out.read_exact(&mut rgb).is_err() || tx.send(Frame { width: v[0], height: v[1], rgba: rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect() }).is_err() {
                return;
            }
        });
        Ok(Decoder { child, stdin, rx })
    }

    pub fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.stdin.write_all(data).map_err(|e| e.to_string())
    }

    pub fn receive(&mut self, wait_ms: i32, _latest: bool) -> Result<Option<Frame>, String> {
        let first = self.rx.recv_timeout(Duration::from_millis(wait_ms as u64)).ok();
        Ok(self.rx.try_iter().last().or(first))
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

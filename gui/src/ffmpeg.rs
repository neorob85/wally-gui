//! Decodifica H.264 con la CPU, tramite il programma `ffmpeg` (pacchetto `ffmpeg`): sul PC e sui
//! tablet senza decoder hardware utilizzabile, come il Lenovo TB-7305X. Stesse funzioni di `mfc`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Immagine decodificata, RGBA 8 bit.
pub struct Frame { pub width: u32, pub height: u32, pub rgba: Vec<u8> }

pub struct Decoder { child: Child, stdin: ChildStdin, rx: Receiver<Frame> }

/// Le immagini più larghe si rimpiccioliscono: lo schermo non le mostrerebbe comunque per intero.
const ARGS: &str = "-v error -probesize 32 -analyzeduration 0 -fflags nobuffer -flags low_delay -thread_type slice \
    -f h264 -i pipe:0 -an -vf scale=w=min(iw\\,1280):h=-2:flags=fast_bilinear -fps_mode passthrough -c:v pam -pix_fmt rgba -flush_packets 1 -f image2pipe pipe:1";

/// «Access unit delimiter»: chiude il fotogramma. Senza, ffmpeg aspetterebbe l'inizio del successivo.
const AUD: [u8; 6] = [0, 0, 0, 1, 9, 0xF0];

impl Decoder {
    pub fn new() -> Result<Decoder, String> {
        let mut child = Command::new("ffmpeg").args(ARGS.split_whitespace())
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => "questo tablet non ha un decodificatore video H.264: installa il pacchetto ffmpeg".to_string(),
                _ => format!("ffmpeg: {e}"),
            })?;
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            while let Some(f) = read_pam(&mut out) {
                if tx.send(f).is_err() {
                    return;
                }
            }
        });
        println!("decoder video: ffmpeg (CPU)");
        Ok(Decoder { child, stdin, rx })
    }

    /// Manda un fotogramma (formato Annex B). Il primo dev'essere SPS+PPS da soli.
    pub fn send(&mut self, data: &[u8]) -> Result<(), String> {
        // SPS (7) e PPS (8) da soli non sono un fotogramma: il delimitatore va dopo le immagini
        let first = data.windows(4).position(|w| w[..3] == [0, 0, 1]).map(|i| data[i + 3] & 0x1F);
        let header = first == Some(7) && !data.windows(4).any(|w| w[..3] == [0, 0, 1] && matches!(w[3] & 0x1F, 1 | 5));
        self.stdin.write_all(data).and_then(|_| if header { Ok(()) } else { self.stdin.write_all(&AUD) })
            .map_err(|e| format!("decoder video (ffmpeg): {e}"))
    }

    /// Prossima immagine pronta, aspettando al massimo `wait_ms`; con `latest` solo l'ultima.
    pub fn receive(&mut self, wait_ms: i32, latest: bool) -> Result<Option<Frame>, String> {
        let first = self.rx.recv_timeout(Duration::from_millis(wait_ms.max(0) as u64)).ok();
        Ok(if latest { self.rx.try_iter().last().or(first) } else { first })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Un'immagine PAM: righe «NOME valore» fino a ENDHDR, poi i punti RGBA. `None` = fine o errore.
fn read_pam(r: &mut impl BufRead) -> Option<Frame> {
    let (mut width, mut height) = (0u32, 0u32);
    loop {
        let mut line = String::new();
        r.read_line(&mut line).ok().filter(|n| *n > 0)?;
        match line.trim().split_once(' ') {
            Some(("WIDTH", v)) => width = v.parse().ok()?,
            Some(("HEIGHT", v)) => height = v.parse().ok()?,
            Some(("DEPTH", v)) if v != "4" => return None,
            None if line.trim() == "ENDHDR" => break,
            _ => {}
        }
    }
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
        return None;
    }
    let mut rgba = vec![0; width as usize * height as usize * 4];
    r.read_exact(&mut rgba).ok()?;
    Some(Frame { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pam() {
        let mut d = b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n".to_vec();
        d.extend([1, 2, 3, 255, 10, 13, 0, 255]);
        let two = [d.clone(), d].concat();
        let mut r = &two[..];
        for _ in 0..2 {
            let f = read_pam(&mut r).unwrap();
            assert_eq!((f.width, f.height, &f.rgba[..]), (2, 1, &[1, 2, 3, 255, 10, 13, 0, 255][..]));
        }
        assert!(read_pam(&mut r).is_none());
    }

    /// Sul tablet: `H264=/tmp/v.h264 <programma> ritardo --ignored --nocapture` (una fetta per
    /// immagine, senza immagini B). A 15 immagini al secondo ognuna deve uscire prima della successiva.
    #[test]
    #[ignore]
    fn ritardo() {
        let data = std::fs::read(std::env::var("H264").unwrap()).unwrap();
        let mut nals: Vec<usize> = data.windows(4).enumerate().filter(|(_, w)| w[..3] == [0, 0, 1]).map(|(i, _)| if i > 0 && data[i - 1] == 0 { i - 1 } else { i }).collect();
        nals.push(data.len());
        let (mut frames, mut head, mut cur) = (vec![], vec![], vec![]);
        for w in nals.windows(2) {
            let n = &data[w[0]..w[1]];
            let kind = n[n.iter().position(|b| *b == 1).unwrap() + 1] & 0x1F;
            if matches!(kind, 7 | 8) && frames.is_empty() { head.extend_from_slice(n) } else { cur.extend_from_slice(n) }
            if matches!(kind, 1 | 5) { frames.push(std::mem::take(&mut cur)) }
        }
        let mut d = Decoder::new().unwrap();
        d.send(&head).unwrap();
        let (mut ms, mut late) = (vec![], 0);
        for (i, f) in frames.iter().take(150).enumerate() {
            let t = std::time::Instant::now();
            d.send(f).unwrap();
            let got = d.receive(60, true).unwrap().is_some();
            if i >= 20 { // il primo secondo serve ad avviare ffmpeg
                if got { ms.push(t.elapsed().as_millis()) } else { late += 1 }
            }
            std::thread::sleep(Duration::from_millis(66).saturating_sub(t.elapsed()));
        }
        ms.sort();
        println!("{} immagini in tempo, {late} in ritardo; mediana {} ms, massimo {} ms", ms.len(), ms[ms.len() / 2], ms[ms.len() - 1]);
        assert_eq!(late, 0);
    }
}

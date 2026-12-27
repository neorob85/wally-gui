//! Retroilluminazione e attività dell'utente.
//!
//! - I tocchi e il tasto di accensione si leggono direttamente da /dev/input/event*
//!   (in parallelo a libinput, senza "catturare" il dispositivo).
//! - La luminosità si scrive in /sys/class/backlight/*/ (permessi dati dalla regola udev
//!   /etc/udev/rules.d/71-backlight.rules: gruppo video, scrivibile).

use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub enum Input {
    /// Tocco o tasto qualsiasi
    Activity,
    /// Pressione del tasto di accensione
    PowerKey,
}

const EV_KEY: u16 = 1;
const KEY_POWER: u16 = 116;

const KEY_VOLUMEDOWN: u16 = 114;
const KEY_VOLUMEUP: u16 = 115;
const ABS_MT_POSITION_X: u16 = 0x35;

/// Bit `n` di una maschera di /sys/class/input/*/device/capabilities: parole esadecimali grandi
/// quanto un `long` (del processo, non del kernel), la più significativa per prima.
fn has_bit(mask: &str, n: u16) -> bool {
    let (word, bit) = (n as usize / usize::BITS as usize, n as usize % usize::BITS as usize);
    mask.split_whitespace().rev().nth(word).and_then(|w| usize::from_str_radix(w, 16).ok()).is_some_and(|w| w >> bit & 1 == 1)
}

/// Touchscreen e tasti del tablet, riconosciuti da ciò che sanno fare: il nome cambia da un
/// modello all'altro («generic ft5x06 (82)» e «mtk-pmic-keys» sul Lenovo TB-7305X).
fn is_user_input(name: &str, abs: &str, key: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("touch")
        || name.contains("gpio-keys")
        || has_bit(abs, ABS_MT_POSITION_X)
        || [KEY_POWER, KEY_VOLUMEDOWN, KEY_VOLUMEUP].iter().any(|k| has_bit(key, *k))
}

/// Avvia un thread per ogni touchscreen/tastiera trovato.
pub fn watch_input(tx: Sender<Input>) {
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else { return };
    for d in dir.flatten() {
        let name = d.file_name().to_string_lossy().into_owned();
        if !name.starts_with("event") {
            continue;
        }
        let dev_name = std::fs::read_to_string(d.path().join("device/name")).unwrap_or_default();
        let caps = |f: &str| std::fs::read_to_string(d.path().join("device/capabilities").join(f)).unwrap_or_default();
        if !is_user_input(&dev_name, &caps("abs"), &caps("key")) {
            continue;
        }
        let path = format!("/dev/input/{name}");
        let tx = tx.clone();
        println!("input: {path} ({})", dev_name.trim());
        let _ = std::thread::Builder::new().name(format!("input-{name}")).spawn(move || {
            let Ok(mut f) = std::fs::File::open(&path) else {
                eprintln!("impossibile leggere {path}");
                return;
            };
            // struct input_event su ARM 32 bit: 2×u32 tempo, u16 tipo, u16 codice, i32 valore = 16 byte
            let mut buf = [0u8; 16 * 32];
            loop {
                let Ok(n) = f.read(&mut buf) else { return };
                if n == 0 {
                    return;
                }
                let mut activity = false;
                for ev in buf[..n].chunks_exact(16) {
                    let kind = u16::from_ne_bytes([ev[8], ev[9]]);
                    let code = u16::from_ne_bytes([ev[10], ev[11]]);
                    let value = i32::from_ne_bytes([ev[12], ev[13], ev[14], ev[15]]);
                    if kind == EV_KEY && code == KEY_POWER {
                        if value == 1 {
                            let _ = tx.send(Input::PowerKey);
                        }
                    } else if kind != 0 {
                        activity = true;
                    }
                }
                if activity && tx.send(Input::Activity).is_err() {
                    return;
                }
            }
        });
    }
}

pub struct Backlight {
    dir: Option<PathBuf>,
    pub max: u32,
}

impl Backlight {
    pub fn find() -> Backlight {
        let dir = std::fs::read_dir("/sys/class/backlight").ok().and_then(|mut d| d.next()).and_then(|e| e.ok()).map(|e| e.path());
        let max = dir
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join("max_brightness")).ok())
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(255);
        Backlight { dir, max }
    }

    /// Nessuna retroilluminazione da comandare (prove sul PC).
    pub fn none() -> Backlight {
        Backlight { dir: None, max: 255 }
    }

    fn write(&self, file: &str, value: u32) {
        if let Some(d) = &self.dir {
            if let Err(e) = std::fs::write(d.join(file), value.to_string()) {
                eprintln!("retroilluminazione {file}: {e}");
            }
        }
    }

    pub fn on(&self, brightness: u32) {
        self.write("bl_power", 0);
        self.write("brightness", brightness.clamp(1, self.max));
    }

    pub fn off(&self) {
        // Il driver lp855x (TI LP8556 del SM-T310) ignora bl_power: per spegnere davvero
        // i LED serve luminosità 0. bl_power si imposta comunque per gli altri driver.
        // Si passa prima da 1: saltando dal massimo (255, PWM al 100%) direttamente a 0 il PWM
        // dell'Exynos si ferma con l'uscita alta e i LED restano accesi al massimo.
        self.write("brightness", 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        self.write("brightness", 0);
        self.write("bl_power", 4); // FB_BLANK_POWERDOWN
    }
}

/// Matrice di calibrazione libinput (coordinate normalizzate 0..1) che riporta il touch nel
/// sistema di coordinate dell'interfaccia ruotata da Slint (SLINT_KMS_ROTATION).
///
/// Slint con rotazione 90° disegna il punto logico (lx, ly) nel punto fisico (W − ly, lx):
/// quindi lx = sy e ly = W − sx  →  x' = y, y' = 1 − x  →  [0 1 0; −1 0 1].
#[cfg_attr(not(feature = "kms"), allow(dead_code))]
pub fn touch_matrix(rotation: u32) -> Option<[f32; 6]> {
    match rotation {
        90 => Some([0.0, 1.0, 0.0, -1.0, 0.0, 1.0]),
        180 => Some([-1.0, 0.0, 1.0, 0.0, -1.0, 1.0]),
        270 => Some([0.0, -1.0, 1.0, 1.0, 0.0, 0.0]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Valori letti sul Lenovo TB-7305X da un processo a 32 bit.
    #[test]
    #[cfg(target_pointer_width = "32")]
    fn ingressi_tb7305x() {
        assert!(is_user_input("generic ft5x06 (82)", "2608000 3", "400 0 0 0 0 0 0 0 0 0 0"));
        assert!(is_user_input("mtk-pmic-keys", "0", "100000 0 0 0"));
        assert!(is_user_input("mt6779-keypad", "0", "c0000 0 0 0"));
    }

    #[test]
    fn altri_ingressi() {
        assert!(is_user_input("gpio-keys", "", ""));
        assert!(is_user_input("MELFAS MMS114 Touchscreen", "", ""));
        assert!(!is_user_input("Headset Jack", "0", "0")); // nessun tasto
        assert!(!is_user_input("accelerometro", "7", "0")); // solo ABS_X/Y/Z
    }
}

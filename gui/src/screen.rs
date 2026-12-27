//! Backlight and user activity.
//!
//! - Touches and the power key are read directly from /dev/input/event*
//!   (alongside libinput, without "grabbing" the device).
//! - Brightness is written in /sys/class/backlight/*/ (permissions given by the udev rule
//!   /etc/udev/rules.d/71-backlight.rules: group video, writable).

use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub enum Input {
    /// Any touch or key
    Activity,
    /// Press of the power key
    PowerKey,
}

const EV_KEY: u16 = 1;
const KEY_POWER: u16 = 116;

const KEY_VOLUMEDOWN: u16 = 114;
const KEY_VOLUMEUP: u16 = 115;
const ABS_MT_POSITION_X: u16 = 0x35;

/// Bit `n` of a mask of /sys/class/input/*/device/capabilities: hexadecimal words as large
/// as a `long` (of the process, not of the kernel), the most significant first.
fn has_bit(mask: &str, n: u16) -> bool {
    let (word, bit) = (n as usize / usize::BITS as usize, n as usize % usize::BITS as usize);
    mask.split_whitespace().rev().nth(word).and_then(|w| usize::from_str_radix(w, 16).ok()).is_some_and(|w| w >> bit & 1 == 1)
}

/// Touch screen and keys of the tablet, recognised by what they can do: the name changes from
/// one model to another («generic ft5x06 (82)» and «mtk-pmic-keys» on the Lenovo TB-7305X).
fn is_user_input(name: &str, abs: &str, key: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("touch")
        || name.contains("gpio-keys")
        || has_bit(abs, ABS_MT_POSITION_X)
        || [KEY_POWER, KEY_VOLUMEDOWN, KEY_VOLUMEUP].iter().any(|k| has_bit(key, *k))
}

/// Starts a thread for every touch screen/keyboard found.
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
                eprintln!("cannot read {path}");
                return;
            };
            // struct input_event on 32-bit ARM: 2×u32 time, u16 type, u16 code, i32 value = 16 bytes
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

    /// No backlight to drive (tests on a PC).
    pub fn none() -> Backlight {
        Backlight { dir: None, max: 255 }
    }

    fn write(&self, file: &str, value: u32) {
        if let Some(d) = &self.dir {
            if let Err(e) = std::fs::write(d.join(file), value.to_string()) {
                eprintln!("backlight {file}: {e}");
            }
        }
    }

    pub fn on(&self, brightness: u32) {
        self.write("bl_power", 0);
        self.write("brightness", brightness.clamp(1, self.max));
    }

    pub fn off(&self) {
        // The lp855x driver (TI LP8556 of the SM-T310) ignores bl_power: to really turn the LEDs
        // off brightness 0 is needed. bl_power is set anyway for the other drivers.
        // It goes through 1 first: jumping from the maximum (255, PWM at 100%) straight to 0 the
        // Exynos PWM stops with the output high and the LEDs stay on at full brightness.
        self.write("brightness", 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        self.write("brightness", 0);
        self.write("bl_power", 4); // FB_BLANK_POWERDOWN
    }
}

/// libinput calibration matrix (normalised coordinates 0..1) that brings the touch back into
/// the coordinate system of the interface rotated by Slint (SLINT_KMS_ROTATION).
///
/// Slint with a 90° rotation draws the logical point (lx, ly) at the physical point (W − ly, lx):
/// so lx = sy and ly = W − sx  →  x' = y, y' = 1 − x  →  [0 1 0; −1 0 1].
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

    /// Values read on the Lenovo TB-7305X by a 32-bit process.
    #[test]
    #[cfg(target_pointer_width = "32")]
    fn inputs_tb7305x() {
        assert!(is_user_input("generic ft5x06 (82)", "2608000 3", "400 0 0 0 0 0 0 0 0 0 0"));
        assert!(is_user_input("mtk-pmic-keys", "0", "100000 0 0 0"));
        assert!(is_user_input("mt6779-keypad", "0", "c0000 0 0 0"));
    }

    #[test]
    fn other_inputs() {
        assert!(is_user_input("gpio-keys", "", ""));
        assert!(is_user_input("MELFAS MMS114 Touchscreen", "", ""));
        assert!(!is_user_input("Headset Jack", "0", "0")); // no keys
        assert!(!is_user_input("accelerometer", "7", "0")); // only ABS_X/Y/Z
    }
}

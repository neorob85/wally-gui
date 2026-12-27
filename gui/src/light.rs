//! Automatic brightness with the light sensor (IIO, e.g. Capella CM3323 of the SM-T310).
//!
//! The sensor gives a raw number, not lux: two reference readings («dark» and «full light»)
//! say where the minimum and maximum brightness start and end. In between it goes by ratios
//! and not by differences, because that is how the eye perceives both the light and the screen.

use crate::config::DisplayConfig;
use std::path::PathBuf;

pub struct Sensor(Option<PathBuf>);

impl Sensor {
    pub fn find() -> Sensor {
        // «illuminance» is the name used by the sensors of other tablets
        let names = ["in_illuminance_input", "in_illuminance_raw", "in_intensity_clear_raw", "in_intensity_both_raw"];
        let devices: Vec<PathBuf> = std::fs::read_dir("/sys/bus/iio/devices").map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        Sensor(devices.iter().find_map(|d| names.iter().map(|n| d.join(n)).find(|p| p.exists())))
    }

    pub fn none() -> Sensor {
        Sensor(None)
    }

    pub fn read(&self) -> Option<f32> {
        std::fs::read_to_string(self.0.as_ref()?).ok()?.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v >= 0.0)
    }
}

/// Screen brightness for a given light, expressed as ln(reading + 1).
fn wanted(light: f32, c: &DisplayConfig) -> f32 {
    let min = c.auto_min.max(1) as f32;
    let max = (c.auto_max as f32).max(min);
    let dark = (c.light_dark.max(0.0) + 1.0).ln();
    let bright = (c.light_bright.max(0.0) + 1.0).ln().max(dark + 0.1);
    min * (max / min).powf(((light - dark) / (bright - dark)).clamp(0.0, 1.0))
}

/// Follows the light of the room without jumps: average of about one second (a passing hand does
/// not count), small changes ignored, gradual move to the new value.
#[derive(Default)]
pub struct Dimmer {
    light: f32,
    target: f32,
    current: f32,
}

impl Dimmer {
    /// At once to the right value: when the screen turns on or when the settings change.
    pub fn jump(&mut self, raw: f32, c: &DisplayConfig) -> u32 {
        self.light = (raw + 1.0).ln();
        self.target = wanted(self.light, c);
        self.current = self.target;
        self.current.round() as u32
    }

    /// New sensor reading, every 300 ms.
    pub fn sample(&mut self, raw: f32, c: &DisplayConfig) {
        self.light += ((raw + 1.0).ln() - self.light) * 0.3;
        let w = wanted(self.light, c);
        // the extremes are always reached completely
        let edge = w <= c.auto_min.max(1) as f32 || w >= c.auto_max as f32;
        if edge || (w / self.target).ln().abs() > 0.1 {
            self.target = w;
        }
    }

    /// One step towards the value to reach (every 150 ms); Some if there is something to write.
    pub fn step(&mut self) -> Option<u32> {
        if self.target < 1.0 {
            return None; // sensor never read
        }
        let before = self.current.round() as u32;
        self.current = self.current.max(1.0);
        let ratio = (self.target / self.current).clamp(1.0 / 1.1, 1.1);
        self.current *= ratio;
        let now = self.current.round() as u32;
        (now != before).then_some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> DisplayConfig {
        DisplayConfig { auto_brightness: true, auto_min: 20, auto_max: 200, light_dark: 5.0, light_bright: 300.0, ..Default::default() }
    }

    fn run(d: &mut Dimmer, raw: f32, samples: u32, c: &DisplayConfig) -> Vec<u32> {
        (0..samples).flat_map(|_| { d.sample(raw, c); (0..2).filter_map(|_| d.step()).collect::<Vec<_>>() }).collect()
    }

    #[test]
    fn limits_and_growth() {
        let (c, mut d) = (cfg(), Dimmer::default());
        assert_eq!((d.jump(0.0, &c), d.jump(5.0, &c), d.jump(300.0, &c), d.jump(60000.0, &c)), (20, 20, 200, 200));
        let mid = d.jump(40.0, &c);
        assert!(mid > 40 && mid < 100, "{mid}");
    }

    #[test]
    fn gradual_and_complete() {
        let (c, mut d) = (cfg(), Dimmer::default());
        d.jump(300.0, &c);
        let v = run(&mut d, 0.0, 40, &c);
        assert!(v.windows(2).all(|w| w[1] < w[0] && w[0] - w[1] <= 20), "{v:?}");
        assert_eq!(v.last(), Some(&20));
        assert_eq!(run(&mut d, 5000.0, 40, &c).last(), Some(&200));
    }

    /// Lamp turned off (from 1130 to 98): almost all the change within 3 seconds, but half a second
    /// of shadow must not lower the screen by more than a third.
    #[test]
    fn quick_but_calm() {
        let c = DisplayConfig { auto_max: 255, light_bright: 1100.0, ..cfg() };
        let mut d = Dimmer::default();
        let end = d.jump(98.0, &c) as f32;
        d.jump(1130.0, &c);
        let v = *run(&mut d, 98.0, 10, &c).last().unwrap() as f32;
        assert!(v < end * 1.15, "{v} instead of {end}");
        d.jump(1130.0, &c);
        let v = run(&mut d, 98.0, 2, &c);
        assert!(v.last().is_none_or(|v| *v > 170), "{v:?}");
    }

    #[test]
    fn flicker_ignored() {
        let (c, mut d) = (cfg(), Dimmer::default());
        d.jump(60.0, &c);
        for i in 0..60 {
            assert!(run(&mut d, 60.0 + (i % 3) as f32 * 2.0, 1, &c).is_empty());
        }
    }

    #[test]
    fn sensor_silent_at_start() {
        let (c, mut d) = (cfg(), Dimmer::default());
        assert_eq!(d.step(), None);
        assert_eq!(run(&mut d, 5000.0, 60, &c).last(), Some(&200));
    }

    #[test]
    fn absurd_settings() {
        let mut d = Dimmer::default();
        let c = DisplayConfig { auto_min: 0, auto_max: 0, light_dark: 50.0, light_bright: 10.0, ..cfg() };
        assert_eq!(d.jump(20.0, &c), 1);
        assert!(run(&mut d, 9000.0, 5, &c).is_empty());
    }
}

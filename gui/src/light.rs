//! Luminosità automatica con il sensore di luce (IIO, es. Capella CM3323 dell'SM-T310).
//!
//! Il sensore dà un numero grezzo, non lux: due letture di riferimento («buio» e «piena luce»)
//! dicono dove cominciano e finiscono la luminosità minima e la massima. In mezzo si procede per
//! rapporti e non per differenze, perché l'occhio percepisce così sia la luce sia lo schermo.

use crate::config::DisplayConfig;
use std::path::PathBuf;

pub struct Sensor(Option<PathBuf>);

impl Sensor {
    pub fn find() -> Sensor {
        // «illuminance» è il nome usato dai sensori di altri tablet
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

/// Luminosità dello schermo per una certa luce, espressa come ln(lettura + 1).
fn wanted(light: f32, c: &DisplayConfig) -> f32 {
    let min = c.auto_min.max(1) as f32;
    let max = (c.auto_max as f32).max(min);
    let dark = (c.light_dark.max(0.0) + 1.0).ln();
    let bright = (c.light_bright.max(0.0) + 1.0).ln().max(dark + 0.1);
    min * (max / min).powf(((light - dark) / (bright - dark)).clamp(0.0, 1.0))
}

/// Segue la luce della stanza senza sbalzi: media di circa un secondo (una mano che passa non
/// conta), piccole variazioni ignorate, passaggio graduale al nuovo valore.
#[derive(Default)]
pub struct Dimmer {
    light: f32,
    target: f32,
    current: f32,
}

impl Dimmer {
    /// Subito al valore giusto: all'accensione dello schermo o quando cambiano le impostazioni.
    pub fn jump(&mut self, raw: f32, c: &DisplayConfig) -> u32 {
        self.light = (raw + 1.0).ln();
        self.target = wanted(self.light, c);
        self.current = self.target;
        self.current.round() as u32
    }

    /// Nuova lettura del sensore, ogni 300 ms.
    pub fn sample(&mut self, raw: f32, c: &DisplayConfig) {
        self.light += ((raw + 1.0).ln() - self.light) * 0.3;
        let w = wanted(self.light, c);
        // agli estremi si arriva sempre fino in fondo
        let edge = w <= c.auto_min.max(1) as f32 || w >= c.auto_max as f32;
        if edge || (w / self.target).ln().abs() > 0.1 {
            self.target = w;
        }
    }

    /// Un passo verso il valore da raggiungere (ogni 150 ms); Some se c'è da scriverlo.
    pub fn step(&mut self) -> Option<u32> {
        if self.target < 1.0 {
            return None; // sensore mai letto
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
    fn limiti_e_crescita() {
        let (c, mut d) = (cfg(), Dimmer::default());
        assert_eq!((d.jump(0.0, &c), d.jump(5.0, &c), d.jump(300.0, &c), d.jump(60000.0, &c)), (20, 20, 200, 200));
        let mid = d.jump(40.0, &c);
        assert!(mid > 40 && mid < 100, "{mid}");
    }

    #[test]
    fn graduale_e_completo() {
        let (c, mut d) = (cfg(), Dimmer::default());
        d.jump(300.0, &c);
        let v = run(&mut d, 0.0, 40, &c);
        assert!(v.windows(2).all(|w| w[1] < w[0] && w[0] - w[1] <= 20), "{v:?}");
        assert_eq!(v.last(), Some(&20));
        assert_eq!(run(&mut d, 5000.0, 40, &c).last(), Some(&200));
    }

    /// Lampada spenta (da 1130 a 98): quasi tutto il cambio entro 3 secondi, ma mezzo secondo
    /// d'ombra non deve abbassare lo schermo più di un terzo.
    #[test]
    fn pronto_ma_non_nervoso() {
        let c = DisplayConfig { auto_max: 255, light_bright: 1100.0, ..cfg() };
        let mut d = Dimmer::default();
        let end = d.jump(98.0, &c) as f32;
        d.jump(1130.0, &c);
        let v = *run(&mut d, 98.0, 10, &c).last().unwrap() as f32;
        assert!(v < end * 1.15, "{v} invece di {end}");
        d.jump(1130.0, &c);
        let v = run(&mut d, 98.0, 2, &c);
        assert!(v.last().is_none_or(|v| *v > 170), "{v:?}");
    }

    #[test]
    fn tremolii_ignorati() {
        let (c, mut d) = (cfg(), Dimmer::default());
        d.jump(60.0, &c);
        for i in 0..60 {
            assert!(run(&mut d, 60.0 + (i % 3) as f32 * 2.0, 1, &c).is_empty());
        }
    }

    #[test]
    fn sensore_muto_all_inizio() {
        let (c, mut d) = (cfg(), Dimmer::default());
        assert_eq!(d.step(), None);
        assert_eq!(run(&mut d, 5000.0, 60, &c).last(), Some(&200));
    }

    #[test]
    fn impostazioni_assurde() {
        let mut d = Dimmer::default();
        let c = DisplayConfig { auto_min: 0, auto_max: 0, light_dark: 50.0, light_bright: 10.0, ..cfg() };
        assert_eq!(d.jump(20.0, &c), 1);
        assert!(run(&mut d, 9000.0, 5, &c).is_empty());
    }
}

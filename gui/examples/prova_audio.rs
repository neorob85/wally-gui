//! Prova dell'altoparlante: prova_audio [secondi] [volume 0-100] [frequenza Hz]
#[path = "../src/audio.rs"]
#[allow(dead_code)]
mod audio;

fn main() {
    let a: Vec<f64> = std::env::args().skip(1).filter_map(|x| x.parse().ok()).collect();
    let (secs, vol, hz) = (a.first().copied().unwrap_or(2.0), a.get(1).copied().unwrap_or(20.0), a.get(2).copied().unwrap_or(660.0));
    let p = audio::Player::start().unwrap();
    audio::dump_mixer();
    for i in 0..(secs * 20.0) as usize {
        let block: Vec<i16> = (0..2400).flat_map(|k| {
            let v = (((i * 2400 + k) as f64 / 48000.0 * hz * std::f64::consts::TAU).sin() * 327.0 * vol) as i16;
            [v, v]
        }).collect();
        if !p.play(block) { println!("riproduzione interrotta"); return; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("fine");
}

//! Hardware decoder test: prova_mfc video.h264 [fps [all.rgba]]   (fps 0 = as fast as possible)
//! Prints times and CPU and saves the 50th picture in /tmp/prova_mfc.ppm; with the third argument
//! it writes all the pictures (RGBA, one after the other) to compare them with another decoder.
#[path = "../src/mfc.rs"]
#[allow(dead_code)]
mod mfc;
#[path = "../src/ffmpeg.rs"]
#[allow(dead_code)]
mod ffmpeg;
#[path = "../src/h264.rs"]
#[allow(dead_code)]
mod h264;
use std::time::{Duration, Instant};

fn cpu() -> f64 {
    let t = std::fs::read_to_string("/proc/self/stat").unwrap();
    let f: Vec<&str> = t.rsplit(')').next().unwrap().split_whitespace().collect();
    (f[11].parse::<f64>().unwrap() + f[12].parse::<f64>().unwrap()) / 100.0
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let data = std::fs::read(&a[1]).unwrap();
    let fps: f64 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(0.0);
    // splits into NALs (start code 00 00 01) and groups them by frame
    let starts: Vec<usize> = (0..data.len() - 3).filter(|&i| data[i..i + 3] == [0, 0, 1]).collect();
    let (mut head, mut frames) = (vec![], vec![]);
    for (k, &s) in starts.iter().enumerate() {
        let nal = &data[s + 3..starts.get(k + 1).copied().unwrap_or(data.len())];
        let dst = match nal[0] & 31 {
            7 | 8 if frames.is_empty() => &mut head,
            // new picture at the slice with first_mb_in_slice = 0 (first bit at 1)
            1 | 5 if nal[1] & 0x80 != 0 || frames.is_empty() => { frames.push(vec![]); frames.last_mut().unwrap() }
            1 | 5 => frames.last_mut().unwrap(),
            _ => continue,
        };
        dst.extend_from_slice(&[0, 0, 0, 1]);
        dst.extend_from_slice(nal);
    }
    let mut all = a.get(3).map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
    let mut d = mfc::Decoder::new().unwrap();
    d.send(&head).unwrap();
    let (t0, c0, mut n, mut delay) = (Instant::now(), cpu(), 0, vec![]);
    for (i, f) in frames.iter().enumerate() {
        if fps > 0.0 {
            std::thread::sleep((t0 + Duration::from_secs_f64(i as f64 / fps)).saturating_duration_since(Instant::now()));
        }
        let t = Instant::now();
        d.send(f).unwrap();
        while let Some(img) = d.receive(if fps > 0.0 { 40 } else { 0 }, false).unwrap() {
            n += 1;
            delay.push(t.elapsed().as_secs_f64() * 1000.0);
            if let Some(w) = all.as_mut() {
                use std::io::Write;
                w.write_all(&img.rgba).unwrap();
            }
            if n == 50 {
                let mut o = format!("P6 {} {} 255\n", img.width, img.height).into_bytes();
                o.extend(img.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
                std::fs::write("/tmp/prova_mfc.ppm", o).unwrap();
            }
            if fps > 0.0 { break; }
        }
    }
    let s = t0.elapsed().as_secs_f64();
    delay.sort_by(|a, b| a.total_cmp(b));
    println!("{} frames sent, {n} received in {s:.2} s = {:.1}/s; CPU {:.0}% of one core; median time {:.1} ms", frames.len(), n as f64 / s, (cpu() - c0) / s * 100.0, delay.get(delay.len() / 2).unwrap_or(&0.0));
}

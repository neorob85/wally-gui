//! Where the delay of live video comes from: prova_ritardo cameras.json [seconds] [order|level]
//! For the first camera it measures, every second:
//! - how many frames the decoder keeps pending (sent minus received);
//! - how late they arrive compared to the most punctual one (queues in the network or in the camera);
//! - the age of the frames on arrival according to the camera clock (RTCP), to be compared
//!   with the difference between the two clocks, read from the camera with ONVIF.
#[path = "../src/mfc.rs"]
#[allow(dead_code)]
mod mfc;
#[path = "../src/ffmpeg.rs"]
#[allow(dead_code)]
mod ffmpeg;
#[path = "../src/h264.rs"]
#[allow(dead_code)]
mod h264;
use futures_util::StreamExt;
use retina::client::*;
use retina::codec::{CodecItem, FrameFormat, ParameterSetInsertion, ParametersRef, aac, h26x};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64() }

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
    let secs: f64 = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(20.0);
    let c = &v["cameras"][0];
    let t = |k: &str| c[k].as_str().unwrap_or("").to_string();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let creds = Credentials { username: t("user"), password: t("password") };
        let t0 = Instant::now();
        let mut s = Session::describe(url::Url::parse(&t("stream")).unwrap(), SessionOptions::default().creds(Some(creds))).await.expect("describe");
        let i = s.streams().iter().position(|s| s.media() == "video").unwrap();
        println!("video: {} {:?} fps {:?}", s.streams()[i].encoding_name(), s.streams()[i].parameters().map(|p| match p { ParametersRef::Video(v) => format!("{} {:?}", v.rfc6381_codec(), v.pixel_dimensions()), _ => String::new() }), s.streams()[i].framerate());
        let f = FrameFormat { h26x_framing: h26x::Framing::AnnexB, parameter_set_insertion: ParameterSetInsertion::Never, aac_framing: aac::Framing::Raw };
        s.setup(i, SetupOptions::default().transport(Transport::Tcp(TcpTransportOptions::default())).frame_format(f)).await.expect("setup");
        let mut s = s.play(PlayOptions::default()).await.expect("play").demuxed().expect("demuxed");
        println!("connected in {:.2} s", t0.elapsed().as_secs_f64());
        let mut dec: Option<mfc::Decoder> = None;
        let (mut sent, mut got, mut best, mut ntp) = (0, 0, f64::MAX, None);
        let (mut late, mut n, mut age, mut work, mut last) = (0f64, 0, 0f64, 0f64, Instant::now());
        while t0.elapsed().as_secs_f64() < secs {
            match s.next().await.unwrap().unwrap() {
                CodecItem::Rtcp(r) => for p in r.pkts() {
                    if let Ok(Some(sr)) = p.as_sender_report() {
                        let u = sr.ntp_timestamp().0;
                        ntp = Some(((u >> 32) as f64 - 2208988800.0 + (u & 0xffff_ffff) as f64 / 4294967296.0, sr.rtp_timestamp()));
                    }
                },
                CodecItem::VideoFrame(f) => {
                    let at = now();
                    let ts = f.timestamp().elapsed_secs();
                    best = best.min(at - ts);
                    late = late.max(at - ts - best);
                    n += 1;
                    if let Some((w, r)) = ntp {
                        age = at - (w + (f.timestamp().timestamp() as u32).wrapping_sub(r) as i32 as f64 / 90000.0);
                    }
                    let w = Instant::now();
                    if dec.is_none() && f.is_random_access_point() {
                        let Some(ParametersRef::Video(p)) = s.streams()[i].parameters() else { continue };
                        println!("first complete frame after {:.2} s; header {:02x?}", t0.elapsed().as_secs_f64(), p.extra_data());
                        let mut d = mfc::Decoder::new().unwrap();
                        let mut head = p.extra_data().to_vec();
                        match a.get(3).map(String::as_str) {
                            Some("order") => head = h264::low_delay(&head).expect("already in order"),
                            Some("level") => head[7] = 12,
                            _ => {}
                        }
                        d.send(&head).unwrap();
                        dec = Some(d);
                    }
                    if h264::has_b(f.data()) { println!("B picture") }
                    if let Some(d) = dec.as_mut() {
                        d.send(f.data()).unwrap();
                        sent += 1;
                        let mut wait = 60;
                        while d.receive(wait, false).unwrap().is_some() { got += 1; wait = 0; }
                    }
                    work += w.elapsed().as_secs_f64();
                    if last.elapsed().as_secs_f64() >= 1.0 {
                        println!("{:5.1} s: {n} frames, pending {}, max arrival delay {:.0} ms, age (camera clock) {age:.2} s, decoding {:.0} ms", t0.elapsed().as_secs_f64(), sent - got, late * 1000.0, work * 1000.0 / n as f64);
                        (n, late, work, last) = (0, 0.0, 0.0, Instant::now());
                    }
                }
                _ => {}
            }
        }
    });
}

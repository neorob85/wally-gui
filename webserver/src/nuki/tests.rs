//! Tests with a fake lock, which answers as described by the Nuki Smart Lock API.

use super::super::{keypad_command, session, Cmd, Job, Need, Pin, Status, ALL};
use super::*;
use std::collections::VecDeque;
use tokio::sync::{oneshot, watch};

fn hex<const N: usize>(s: &str) -> [u8; N] {
    let v: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
    v.try_into().unwrap()
}

/// Reference values, not computed with this code.
#[test]
fn reference_values() {
    assert_eq!(crc(b"123456789"), 0x29b1);
    assert_eq!(plain(cmd::REQUEST_DATA, &cmd::PUBLIC_KEY.to_le_bytes()), [0x01, 0x00, 0x03, 0x00, 0x27, 0xa7]);
    // HSalsa20 of the NaCl tests («firstkey»)
    let dh: [u8; 32] = hex("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742");
    let key: [u8; 32] = salsa20::hsalsa::<salsa20::cipher::consts::U10>(&dh.into(), &Default::default()).into();
    assert_eq!(key, hex("1b27556473e985d462cd51197a9a46c76009549eac6474f206c4ee0844f68389"));
    // X25519 + HSalsa20, computed with an independent program
    let secret = hex("77076d0a7318a57d3c16c17251b26645df4c2f92ebc0992ac177fba51db92c2a");
    let public = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
    assert_eq!(shared_key(secret, public), hex("168baf85de4313ede688b2aabf410e2fc00a0f2307ff221907434ccc24484a17"));
}

/// The lock works in UTC, the page in local time, summer time included.
#[test]
fn dates() {
    for (local, utc) in [("2026-12-28 00:30:00", [0xea, 0x07, 12, 27, 23, 30, 0]), ("2026-07-01 08:00:00", [0xea, 0x07, 7, 1, 6, 0, 0])] {
        assert_eq!(time_bytes(local), Some(utc));
        assert_eq!(time_at(&utc, 0), local);
    }
    assert_eq!(time_bytes("2026-07-01T08:00"), Some([0xea, 0x07, 7, 1, 6, 0, 0]));
    assert_eq!((time_bytes(""), time_at(&[0; 7], 0).as_str()), (Some([0; 7]), ""));
    for bad in ["2026-13-01 08:00", "2026-02-30 08:00", "tomorrow"] {
        assert_eq!(time_bytes(bad), None, "{bad}");
    }
}

struct Fake {
    ultra: bool,
    pin: u32,
    secret: [u8; 32],
    theirs: [u8; 32],
    key: [u8; 32],
    challenge: [u8; 32],
    nonce: [u8; 32],
    paired: bool,
    lock: u8,
    config: Vec<u8>,
    advanced: Vec<u8>,
    codes: Vec<Vec<u8>>,
    out: VecDeque<Vec<u8>>,
    /// Door commands received
    moves: Vec<u8>,
    /// Loses the answers to the door commands
    mute: bool,
}

const AUTH_ID: u32 = 0x11223344;

impl Fake {
    fn new(ultra: bool, pin: u32) -> Self {
        let mut config = vec![0u8; 79];
        config[..4].copy_from_slice(&0x5041340fu32.to_le_bytes());
        config[4..9].copy_from_slice(b"Porta");
        // recognisable values, to see that nothing moves when it is written back
        (36..79).for_each(|i| config[i] = i as u8);
        config[65] = 1; // keypad
        config[76] = 0;
        Fake {
            ultra, pin, config, advanced: (0..33).map(|i| 100 + i).collect(),
            secret: random(), theirs: [0; 32], key: [0; 32], challenge: [0; 32], nonce: [0; 32],
            paired: false, lock: 1, codes: vec![], out: VecDeque::new(), moves: vec![], mute: false,
        }
    }
    fn clear(&mut self, c: u16, p: &[u8]) {
        self.out.push_back(plain(c, p));
    }
    fn say(&mut self, c: u16, p: &[u8]) {
        self.out.push_back(seal(&self.key, AUTH_ID, c, p));
    }
    fn new_challenge(&mut self) -> [u8; 32] {
        self.challenge = random();
        self.challenge
    }
    fn state(&self) -> Vec<u8> {
        vec![2, self.lock, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0b1010_0000, 1, 0, 2, 0, 0, 2, 0, 1]
    }

    fn pairing(&mut self, c: u16, p: &[u8]) {
        match c {
            cmd::REQUEST_DATA => {
                assert_eq!(p, cmd::PUBLIC_KEY.to_le_bytes());
                let public = x25519_dalek::x25519(self.secret, x25519_dalek::X25519_BASEPOINT_BYTES);
                self.clear(cmd::PUBLIC_KEY, &public);
            }
            cmd::PUBLIC_KEY => {
                self.theirs = p.try_into().unwrap();
                self.key = shared_key(self.secret, self.theirs);
                let n = self.new_challenge();
                self.clear(cmd::CHALLENGE, &n);
            }
            cmd::AUTH_AUTHENTICATOR => {
                let public = x25519_dalek::x25519(self.secret, x25519_dalek::X25519_BASEPOINT_BYTES);
                assert_eq!(p, hmac(&self.key, &[&self.theirs, &public, &self.challenge]));
                if self.ultra {
                    self.clear(cmd::AUTH_INFO, &[1]);
                } else {
                    let n = self.new_challenge();
                    self.clear(cmd::CHALLENGE, &n);
                }
            }
            cmd::AUTH_DATA => {
                assert_eq!(p.len(), 101);
                assert_eq!(p[..32], hmac(&self.key, &[&p[32..], &self.challenge]));
                assert_eq!(p[32], 1, "registered as a bridge");
                assert_eq!(text(&p[37..69]), "Wally test");
                self.nonce = p[69..].try_into().unwrap();
                let mut body = AUTH_ID.to_le_bytes().to_vec();
                body.extend([7; 16]);
                body.extend(self.new_challenge());
                let auth = hmac(&self.key, &[&body, &self.nonce]);
                self.clear(cmd::AUTH_ID, &[&auth[..], &body].concat());
            }
            cmd::AUTH_ID_CONFIRM => {
                assert_eq!(p, [&hmac(&self.key, &[&AUTH_ID.to_le_bytes(), &self.challenge])[..], &AUTH_ID.to_le_bytes()].concat());
                self.clear(cmd::STATUS, &[0]);
                self.paired = true;
            }
            _ => panic!("unexpected {c:#x}"),
        }
    }

    fn command(&mut self, c: u16, p: &[u8]) {
        if c == cmd::REQUEST_DATA {
            return match u16_at(p, 0) {
                cmd::CHALLENGE => {
                    let n = self.new_challenge();
                    self.say(cmd::CHALLENGE, &n)
                }
                cmd::STATES => self.say(cmd::STATES, &self.state()),
                cmd::BATTERY => self.say(cmd::BATTERY, &[0, 0, 0x7c, 0x15, 0, 0, 0, 0]),
                other => panic!("unexpected read {other:#x}"),
            };
        }
        // every other command ends with the challenge, which is good only once, and maybe with the PIN
        let with_pin = !matches!(c, cmd::LOCK_ACTION | cmd::REQUEST_CONFIG | cmd::REQUEST_ADVANCED | cmd::REQUEST_KEYPAD);
        let pin_len = match (with_pin, self.ultra) { (false, _) => 0, (_, true) => 4, _ => 2 };
        let (p, pin) = p.split_at(p.len() - pin_len);
        let (p, challenge) = p.split_at(p.len() - 32);
        if challenge != std::mem::replace(&mut self.challenge, random()) {
            return self.say(cmd::ERROR, &[0x22, c as u8, 0]);
        }
        if with_pin && pin != &self.pin.to_le_bytes()[..pin_len] {
            return self.say(cmd::ERROR, &[0x21, c as u8, 0]);
        }
        match c {
            cmd::LOCK_ACTION => {
                assert_eq!(p.len(), 6);
                self.moves.push(p[0]);
                if self.mute {
                    return;
                }
                self.say(cmd::STATUS, &[1]);
                for s in if p[0] == 2 { [4, 1] } else { [2, 3] } {
                    self.lock = s;
                    self.say(cmd::STATES, &self.state());
                }
            }
            cmd::REQUEST_CONFIG => return self.say(cmd::CONFIG, &self.config.clone()),
            cmd::REQUEST_ADVANCED => return self.say(cmd::ADVANCED, &self.advanced.clone()),
            cmd::SET_CONFIG => {
                assert_eq!(p.len(), 55);
                self.config[4..49].copy_from_slice(&p[..45]);
                self.config[56..59].copy_from_slice(&p[45..48]);
                self.config[60..65].copy_from_slice(&p[48..53]);
                self.config[72..74].copy_from_slice(&p[53..]);
            }
            cmd::SET_ADVANCED => {
                assert_eq!(p.len(), if self.ultra { 31 } else { 29 });
                self.advanced[2..2 + p.len()].copy_from_slice(p);
            }
            cmd::REQUEST_CODES => {
                self.say(cmd::CODE_COUNT, &(self.codes.len() as u16).to_le_bytes());
                self.codes.clone().iter().for_each(|b| self.say(cmd::CODE, b));
            }
            cmd::ADD_CODE => {
                assert_eq!(p.len(), 44);
                let id = self.codes.len() as u16 + 1;
                self.codes.push([&id.to_le_bytes()[..], &p[..24], &[1], &[0; 14], &[3, 0], &p[24..]].concat());
                self.say(cmd::CODE_ID, &id.to_le_bytes());
            }
            cmd::UPDATE_CODE => {
                assert_eq!(p.len(), 47);
                let b = self.codes.iter_mut().find(|b| b[..2] == p[..2]).unwrap();
                b[..27].copy_from_slice(&p[..27]);
                b[43..].copy_from_slice(&p[27..]);
            }
            cmd::REMOVE_CODE => self.codes.retain(|b| b[..2] != p[..2]),
            cmd::REQUEST_LOG => {
                assert_eq!(p, [0, 0, 0, 0, 20, 0, 1, 0]);
                let mut e = vec![9, 0, 0, 0, 0xea, 0x07, 12, 28, 10, 15, 0, 1, 0, 0, 0];
                e.extend(padded::<32>("Nonna"));
                e.extend([5, 1, 1, 0, 1, 0]);
                self.say(cmd::LOG_ENTRY, &e);
            }
            cmd::VERIFY_PIN => {}
            _ => panic!("unexpected {c:#x}"),
        }
        self.say(cmd::STATUS, &[0]);
    }
}

impl Link for Fake {
    async fn send(&mut self, m: &[u8]) -> Result<()> {
        if self.paired {
            let (c, p) = open(&self.key, m)?;
            assert_eq!(u32_at(m, 24), AUTH_ID);
            self.command(c, &p);
        } else if let Ok((c, p)) = open_plain(m) {
            self.pairing(c, &p);
        } else {
            // Ultra: the authorisation data are encrypted
            let (c, p) = open(&self.key, m)?;
            assert_eq!((c, p.len()), (cmd::AUTH_DATA, 40));
            if u32_at(&p, 36) != self.pin {
                return Ok(());
            }
            self.say(cmd::AUTH_ID, &[&AUTH_ID.to_le_bytes()[..], &[7; 16]].concat());
            self.paired = true;
        }
        Ok(())
    }
    async fn recv(&mut self, _: Duration) -> Result<Vec<u8>> {
        self.out.pop_front().ok_or(Error::Timeout)
    }
}

async fn paired(ultra: bool, pin: u32) -> (Fake, Creds) {
    let mut lock = Fake::new(ultra, pin);
    let creds = pair(&mut lock, "54:D2:72:00:00:01", 77, true, ultra.then_some(pin), "Wally test").await.unwrap();
    assert_eq!((creds.auth_id, creds.key, creds.ultra), (AUTH_ID, lock.key, ultra));
    (lock, creds)
}

#[tokio::test]
async fn pairing_and_first_read() {
    for (ultra, pin) in [(false, 1234), (true, 123456)] {
        let (mut lock, creds) = paired(ultra, pin).await;
        lock.codes.clear();
        let status = watch::Sender::new(Status::default());
        let mut c = Client { link: &mut lock, creds: &creds, pin: Some(pin) };
        c.add_code(&Code { code: 345678, name: "Nonna".into(), ..Default::default() }).await.unwrap();
        session(&mut c, None, ALL, &status).await.unwrap();
        let s = status.borrow();
        assert_eq!(s.state.as_ref().map(|s| (s.ha(), s.battery, s.keypad_battery_critical)), Some(("locked", Some(80), Some(false))));
        assert_eq!(s.config.as_ref().map(|c| c.name()).as_deref(), Some("Porta"));
        assert_eq!(s.voltage, Some(5.5));
        assert_eq!(s.codes.as_ref().unwrap()[0].name, "Nonna");
        assert_eq!((s.log[0].name.as_str(), s.log[0].source, s.log[0].code_id, s.log[0].time.as_str()), ("Nonna", "code", Some(1), "2026-12-28 11:15:00"));
    }
}

#[tokio::test]
async fn refused_pairing() {
    // not in pairing mode
    let mut lock = Fake::new(false, 1);
    lock.clear(cmd::ERROR, &[0x10, 1, 0]);
    assert_eq!(pair(&mut lock, "x", 77, true, None, "Wally test").await, Err(Error::Lock(0x10)));
    // wrong PIN and a silent lock: final, `Refused` is not tried again
    let mut lock = Fake::new(true, 123456);
    assert!(matches!(pair(&mut lock, "x", 77, true, Some(654321), "Wally test").await, Err(Error::Refused(..))));
}

fn job(cmd: Cmd) -> (Job, oneshot::Receiver<Result<()>>) {
    let (tx, rx) = oneshot::channel();
    (Job::new(cmd, Some(tx)), rx)
}

#[tokio::test]
async fn door() {
    let (mut lock, creds) = paired(false, 1234).await;
    let status = watch::Sender::new(Status::default());
    let mut c = Client { link: &mut lock, creds: &creds, pin: None };
    let (mut j, rx) = job(Cmd::Door(1));
    session(&mut c, Some(&mut j), Need::default(), &status).await.unwrap();
    assert_eq!(rx.await.unwrap(), Ok(()));
    assert_eq!(status.borrow().state.as_ref().unwrap().ha(), "unlocked");

    // no answer after the command was sent: it must not be sent twice
    c.link.mute = true;
    let (mut j, rx) = job(Cmd::Door(3));
    let _ = session(&mut c, Some(&mut j), Need::default(), &status).await;
    assert_eq!(rx.await.unwrap(), Err(Error::Timeout));
    assert_eq!(c.link.moves, [1, 3]);

    // waited too long in the queue: dropped
    c.link.mute = false;
    let (mut j, rx) = job(Cmd::Door(3));
    j.end = Instant::now() - Duration::from_secs(1);
    let _ = session(&mut c, Some(&mut j), Need::default(), &status).await;
    assert!(rx.await.unwrap().is_err());
    assert_eq!(c.link.moves, [1, 3]);
}

#[tokio::test]
async fn settings_change_only_one_byte() {
    for (ultra, pin) in [(false, 1234), (true, 123456)] {
        let (mut lock, creds) = paired(ultra, pin).await;
        lock.config[48] = 1;
        lock.advanced[28] = 0;
        let (config, advanced) = (lock.config.clone(), lock.advanced.clone());
        let mut c = Client { link: &mut lock, creds: &creds, pin: Some(pin) };
        c.set("led_brightness", 4).await.unwrap();
        c.set("auto_lock", 1).await.unwrap();
        c.set("auto_lock_timeout", 300).await.unwrap();
        assert_eq!(c.set("led_brightness", 9).await, Err(BAD_VALUE));
        assert_eq!(c.set("latitude", 1).await, Err(BAD_VALUE));
        let diff = |a: &[u8], b: &[u8]| (0..a.len()).filter(|i| a[*i] != b[*i]).map(|i| (i, b[i])).collect::<Vec<_>>();
        assert_eq!(diff(&config, &lock.config), [(48, 4)]);
        assert_eq!(diff(&advanced, &lock.advanced), [(17, 44), (18, 1), (28, 1)]);
    }
}

#[tokio::test]
async fn keypad_codes() {
    let (mut lock, creds) = paired(false, 1234).await;
    let status = watch::Sender::new(Status::default());
    let mut c = Client { link: &mut lock, creds: &creds, pin: Some(1234) };
    let new = Code {
        code: 987654, name: "Idraulico".into(), limited: true, from: "2026-12-28 08:00".into(), until: "2027-01-05T18:30".into(),
        weekdays: 0b1111100, from_time: [8, 0], until_time: [18, 30], ..Default::default()
    };
    keypad_command(&mut c, &Cmd::CodeAdd(new.clone()), &status).await.unwrap();
    let read = c.codes().await.unwrap().remove(0);
    assert_eq!((read.id, read.code, read.enabled, read.count), (1, 987654, true, 3));
    assert_eq!((read.from.as_str(), read.until.as_str(), read.weekdays, read.until_time), ("2026-12-28 08:00:00", "2027-01-05 18:30:00", 0b1111100, [18, 30]));

    // turned off, everything else as before
    keypad_command(&mut c, &Cmd::CodeEnable(1, false), &status).await.unwrap();
    assert_eq!(c.codes().await.unwrap(), [Code { enabled: false, ..read.clone() }]);
    // renamed without typing the digits again
    keypad_command(&mut c, &Cmd::CodeUpdate(Code { code: 0, name: "Rossi".into(), ..read.clone() }), &status).await.unwrap();
    assert_eq!(c.codes().await.unwrap(), [Code { name: "Rossi".into(), ..read.clone() }]);
    keypad_command(&mut c, &Cmd::CodeDelete(1), &status).await.unwrap();
    assert!(c.codes().await.unwrap().is_empty());
    assert!(keypad_command(&mut c, &Cmd::CodeEnable(1, true), &status).await.is_err());

    for bad in [123456, 102030, 12345, 0] {
        assert!(Code { code: bad, ..new.clone() }.check().is_err(), "{bad}");
    }
    // the digits do not go to the browser
    assert!(!serde_json::to_string(&new).unwrap().contains("987654"));
}

#[tokio::test]
async fn wrong_pin_is_not_tried_again() {
    let (mut lock, creds) = paired(false, 1234).await;
    let status = watch::Sender::new(Status { pin: Pin::Ok, ..Default::default() });
    let mut c = Client { link: &mut lock, creds: &creds, pin: Some(1111) };
    let (mut j, rx) = job(Cmd::Setting("led_brightness".into(), 2));
    session(&mut c, Some(&mut j), ALL, &status).await.unwrap();
    assert_eq!(rx.await.unwrap(), Err(Error::Lock(0x21)));
    assert!(status.borrow().pin == Pin::Wrong);
    assert_eq!(c.pin, None);
}

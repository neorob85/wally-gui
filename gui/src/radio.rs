//! Wi-Fi signal and Bluetooth connections, for the icons of the top bar.
//!
//! Both are read directly from the kernel, without extra packages or permissions:
//!  - Wi-Fi: nl80211, the same interface used by iwd (the RSSI of the access point);
//!  - Bluetooth: /sys/class/bluetooth, where the kernel lists the adapters (`hci0`) and, while they
//!    last, the connections opened by BlueZ (`hci0:11`).
//!
//! They are read in a separate thread: some Wi-Fi drivers ask the chip for the signal, and a slow
//! answer must not stop the interface.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Status {
    /// -1 = no Wi-Fi adapter, 0 = not connected, 1–4 = signal
    pub wifi: i32,
    /// at least one device connected
    pub bluetooth: bool,
}

/// Starts the thread; the returned value always holds the last reading.
pub fn watch(every: Duration) -> Arc<Mutex<Status>> {
    let last = Arc::new(Mutex::new(read()));
    let shared = last.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(every);
            let now = read(); // before taking the lock: it can be slow
            *shared.lock().unwrap() = now;
        }
    });
    last
}

fn read() -> Status {
    Status { wifi: wifi_level(), bluetooth: bluetooth_connected(Path::new("/sys/class/bluetooth")) }
}

fn bluetooth_connected(class: &Path) -> bool {
    std::fs::read_dir(class).is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().contains(':')))
}

fn wifi_level() -> i32 {
    // the adapters handled by nl80211 have the link «phy80211»
    let Ok(dir) = std::fs::read_dir("/sys/class/net") else { return -1 };
    let mut best = -1;
    for path in dir.flatten().map(|e| e.path()).filter(|p| p.join("phy80211").exists()) {
        let read = |f: &str| std::fs::read_to_string(path.join(f)).unwrap_or_default().trim().to_string();
        let signal = read("ifindex").parse().ok().and_then(|i| nl80211::signal(i).ok().flatten());
        // connected (carrier = 1) but signal unknown: weakest step, never «not connected»
        best = best.max(signal.map_or((read("carrier") == "1") as i32, level));
    }
    best
}

/// Same steps as the web panel (`rssiBars` in app.js).
fn level(dbm: i8) -> i32 {
    match dbm {
        -55.. => 4,
        -65.. => 3,
        -75.. => 2,
        _ => 1,
    }
}

/// The few netlink messages needed to ask for the signal (linux/genetlink.h, linux/nl80211.h).
mod nl80211 {
    use std::io::{Error, ErrorKind, Read, Result, Write};
    use std::os::fd::FromRawFd;

    const HEADERS: usize = 16 + 4; // nlmsghdr + genlmsghdr
    const REQUEST: u16 = 0x1;
    const DUMP: u16 = 0x300;
    const MSG_ERROR: u16 = 2;
    const MSG_DONE: u16 = 3;
    const GENL_CTRL: u16 = 0x10;
    const CTRL_GET_FAMILY: u8 = 3;
    const CTRL_FAMILY_ID: u16 = 1;
    const CTRL_FAMILY_NAME: u16 = 2;
    const GET_STATION: u8 = 17;
    const GET_SCAN: u8 = 32;
    const ATTR_IFINDEX: u16 = 3;
    const ATTR_MAC: u16 = 6;
    const ATTR_STA_INFO: u16 = 21;
    const ATTR_BSS: u16 = 47;
    const BSS_BSSID: u16 = 1;
    const BSS_SIGNAL_MBM: u16 = 7;
    const BSS_STATUS: u16 = 9;
    const BSS_ASSOCIATED: u32 = 1;
    const STA_SIGNAL: u16 = 7;

    fn align(n: usize) -> usize {
        (n + 3) & !3
    }

    /// Request with its attributes (number, value).
    pub fn request(family: u16, flags: u16, command: u8, attrs: &[(u16, &[u8])]) -> Vec<u8> {
        let len = HEADERS + attrs.iter().map(|(_, v)| align(4 + v.len())).sum::<usize>();
        let mut m = Vec::with_capacity(len);
        m.extend((len as u32).to_ne_bytes());
        m.extend(family.to_ne_bytes());
        m.extend((REQUEST | flags).to_ne_bytes());
        m.extend([0; 8]); // sequence and port: one request at a time, not needed
        m.extend([command, 1, 0, 0]);
        for (attr, value) in attrs {
            m.extend((4 + value.len() as u16).to_ne_bytes());
            m.extend(attr.to_ne_bytes());
            m.extend(*value);
            m.resize(align(m.len()), 0);
        }
        m
    }

    /// Value of an attribute in a sequence of attributes.
    pub fn find(mut data: &[u8], wanted: u16) -> Option<&[u8]> {
        while data.len() >= 4 {
            let len = u16::from_ne_bytes([data[0], data[1]]) as usize;
            let kind = u16::from_ne_bytes([data[2], data[3]]) & 0x3FFF; // without the flags
            let value = data.get(4..len)?;
            if kind == wanted {
                return Some(value);
            }
            data = data.get(align(len)..).unwrap_or_default();
        }
        None
    }

    fn number(data: &[u8], wanted: u16) -> Option<u32> {
        Some(u32::from_ne_bytes(find(data, wanted)?.try_into().ok()?))
    }

    /// Sends a request and passes the attributes of every answer to `each`.
    fn ask(socket: &mut std::fs::File, message: &[u8], dump: bool, mut each: impl FnMut(&[u8])) -> Result<()> {
        socket.write_all(message)?;
        let mut buf = vec![0; 32 * 1024];
        loop {
            let n = socket.read(&mut buf)?;
            let mut data = &buf[..n];
            while data.len() >= 16 {
                let len = u32::from_ne_bytes([data[0], data[1], data[2], data[3]]) as usize;
                let kind = u16::from_ne_bytes([data[4], data[5]]);
                let body = data.get(16..len).ok_or(ErrorKind::InvalidData)?;
                match kind {
                    MSG_DONE => return Ok(()),
                    MSG_ERROR => {
                        let code = body.get(..4).map_or(0, |b| i32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
                        return if code == 0 { Ok(()) } else { Err(Error::from_raw_os_error(-code)) };
                    }
                    _ => each(body.get(4..).unwrap_or_default()),
                }
                data = data.get(align(len)..).unwrap_or_default();
            }
            if !dump {
                return Ok(());
            }
        }
    }

    /// Signal in dBm of the access point; `None` = not connected, or not known.
    pub fn signal(ifindex: u32) -> Result<Option<i8>> {
        let mut socket = unsafe {
            let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC);
            if fd < 0 {
                return Err(Error::last_os_error());
            }
            // without an answer do not wait forever
            let mut timeout: libc::timeval = std::mem::zeroed();
            timeout.tv_sec = 2;
            let size = size_of::<libc::timeval>() as libc::socklen_t;
            libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, (&raw const timeout).cast(), size);
            std::fs::File::from_raw_fd(fd)
        };
        let mut family = None;
        ask(&mut socket, &request(GENL_CTRL, 0, CTRL_GET_FAMILY, &[(CTRL_FAMILY_NAME, b"nl80211\0")]), false, |a| {
            family = find(a, CTRL_FAMILY_ID).and_then(|v| Some(u16::from_ne_bytes(v.try_into().ok()?)));
        })?;
        let family = family.ok_or(ErrorKind::NotFound)?;
        let index = ifindex.to_ne_bytes();
        // The access point in use is the «associated» one in the last scan results. The list of the
        // stations would be shorter, but some drivers (brcmfmac) leave it empty when they are clients.
        let mut access_point = None;
        ask(&mut socket, &request(family, DUMP, GET_SCAN, &[(ATTR_IFINDEX, &index)]), true, |a| {
            let Some(bss) = find(a, ATTR_BSS) else { return };
            if number(bss, BSS_STATUS) == Some(BSS_ASSOCIATED) {
                let scanned = number(bss, BSS_SIGNAL_MBM).map(|v| (v as i32 / 100).clamp(-128, 0) as i8);
                access_point = find(bss, BSS_BSSID).map(|mac| (mac.to_vec(), scanned));
            }
        })?;
        let Some((mac, scanned)) = access_point else { return Ok(None) };
        // current signal; if the driver does not give it, the one of the scan
        let mut signal = None;
        let _ = ask(&mut socket, &request(family, 0, GET_STATION, &[(ATTR_IFINDEX, &index), (ATTR_MAC, &mac)]), false, |a| {
            signal = find(a, ATTR_STA_INFO).and_then(|s| find(s, STA_SIGNAL)).and_then(|v| v.first()).map(|v| *v as i8);
        });
        let signal = signal.or(scanned);
        Ok(signal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        assert_eq!([-40, -55, -56, -65, -66, -75, -76, -128].map(level), [4, 4, 3, 3, 2, 2, 1, 1]);
    }

    #[test]
    fn attributes() {
        let m = nl80211::request(0x10, 0, 3, &[(2, b"nl80211\0")]);
        assert_eq!(m.len(), 32);
        assert_eq!(nl80211::find(&m[20..], 2), Some(&b"nl80211\0"[..]));
        assert_eq!(nl80211::find(&m[20..], 1), None);
        assert_eq!(nl80211::find(&[1, 0, 0, 0], 2), None); // wrong length: no endless loop
    }

    /// Real values of the device it runs on: `<test program> --ignored --nocapture real_values`
    #[test]
    #[ignore]
    fn real_values() {
        for e in std::fs::read_dir("/sys/class/net").unwrap().flatten().filter(|e| e.path().join("phy80211").exists()) {
            let index = std::fs::read_to_string(e.path().join("ifindex")).unwrap().trim().parse().unwrap();
            println!("{:?}: {:?}", e.file_name(), nl80211::signal(index));
        }
        println!("{:?}", read());
    }

    #[test]
    fn bluetooth() {
        let dir = std::env::temp_dir().join(format!("wally-bt-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("hci0")).unwrap();
        assert!(!bluetooth_connected(&dir));
        std::fs::create_dir_all(dir.join("hci0:11")).unwrap();
        assert!(bluetooth_connected(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!bluetooth_connected(&dir));
    }
}

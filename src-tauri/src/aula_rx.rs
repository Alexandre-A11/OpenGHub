//! AULA F75 through its 2.4 GHz receiver (`3554:fa09`), **read-only**.
//!
//! The receiver relays a different protocol over the radio: 20-byte frames on
//! report `0x13`, `[13, cmd, chunks, index, length, data[14], checksum]`, the
//! checksum being the sum of bytes 0-18. Writing settings this way is what
//! bricked F75s (the radio now and then delivers a chunk twice, and a
//! settings block put back together from that stopped the keyboard typing),
//! and the community sources disagree on the rest of it. So this module can
//! do two things only:
//!
//! - **identify** the keyboard with the info request (`0x05`) the vendor app
//!   sends at startup; the model byte is payload byte 5, `0xCD` on an F75;
//! - **listen** for the status messages the keyboard sends on its own when
//!   something changes (plugged in, woken up): `13 0a ..` with data
//!   `05 level flags`, flags bit 4 meaning charging. There is no battery query.
//!
//! There is no write function: the only frame this module can build is the
//! info request. Settings are changed over the cable.

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::hidpp::{Error, Result};

pub const VID: u16 = 0x3554;
pub const PID: u16 = 0xfa09;
const INTERFACE: i32 = 1;
const REPORT: u8 = 0x13;
const FRAME_LEN: usize = 20;
const CMD_INFO: u8 = 0x05;
const CMD_STATUS: u8 = 0x0a;
const STATUS_BATTERY: u8 = 0x05;

/// The battery as the keyboard last reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub level: u8,
    pub charging: bool,
}

fn checksum(b: &[u8]) -> u8 {
    b[..FRAME_LEN - 1].iter().fold(0u8, |s, &x| s.wrapping_add(x))
}

/// The info request; the only frame sent to the receiver.
fn info_request() -> [u8; FRAME_LEN] {
    let mut b = [0u8; FRAME_LEN];
    b[..5].copy_from_slice(&[REPORT, CMD_INFO, 1, 0, 0]);
    b[FRAME_LEN - 1] = checksum(&b);
    b
}

/// A config-channel frame: `(cmd, chunks, index, data)`, if whole and intact.
/// Anything else on the interface (key presses) is not one and is dropped.
fn parse_frame(r: &[u8]) -> Option<(u8, u8, u8, &[u8])> {
    if r.len() < FRAME_LEN || r[0] != REPORT || checksum(r) != r[FRAME_LEN - 1] {
        return None;
    }
    let len = (r[4] & 0x0f) as usize;
    (len <= 14).then(|| (r[1], r[2], r[3], &r[5..5 + len]))
}

fn parse_battery(r: &[u8]) -> Option<Battery> {
    let (cmd, _, _, d) = parse_frame(r)?;
    (cmd == CMD_STATUS && d.len() >= 3 && d[0] == STATUS_BATTERY && d[1] <= 100)
        .then(|| Battery { level: d[1], charging: d[2] & 0x10 != 0 })
}

pub struct RxHandle {
    device: HidDevice,
    pub path: String,
    battery: parking_lot::Mutex<Option<Battery>>,
}

impl RxHandle {
    pub fn open(api: &HidApi, path: &str) -> Result<Self> {
        let cpath = std::ffi::CString::new(path).map_err(|_| Error::other("hid path contained a NUL byte"))?;
        Ok(RxHandle { device: api.open_path(&cpath)?, path: path.to_string(), battery: Default::default() })
    }

    /// Reads one input report within `timeout`, noting a battery message.
    fn read(&self, timeout: Duration) -> Option<[u8; 64]> {
        let mut buf = [0u8; 64];
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        match self.device.read_timeout(&mut buf, ms) {
            Ok(n) if n > 0 => {
                if let Some(b) = parse_battery(&buf[..n]) {
                    *self.battery.lock() = Some(b);
                }
                Some(buf)
            }
            _ => None,
        }
    }

    /// The model byte, from the info request. A sleeping keyboard does not
    /// answer; the request is repeated a few times, as chunks can be lost,
    /// and the scan asks again later.
    pub fn model(&self) -> Result<u8> {
        for _ in 0..3 {
            while self.read(Duration::ZERO).is_some() {}
            self.device.write(&info_request())?;
            let mut chunks: Vec<Option<Vec<u8>>> = Vec::new();
            let end = Instant::now() + Duration::from_millis(400);
            while let Some(r) = self.read(end.saturating_duration_since(Instant::now())) {
                let Some((cmd, total, idx, data)) = parse_frame(&r) else { continue };
                if cmd != CMD_INFO || total == 0 || idx >= total {
                    continue;
                }
                chunks.resize(total as usize, None);
                chunks[idx as usize] = Some(data.to_vec());
                if chunks.iter().all(Option::is_some) {
                    let payload: Vec<u8> = chunks.into_iter().flatten().flatten().collect();
                    return payload.get(5).copied().ok_or(Error::Malformed);
                }
            }
        }
        Err(Error::other("no reply from the keyboard over 2.4 GHz (asleep or out of range?)"))
    }

    /// Takes in what the keyboard sent since the last call and returns the
    /// battery as last reported, if it ever was.
    pub fn poll_battery(&self) -> Option<Battery> {
        while self.read(Duration::ZERO).is_some() {}
        *self.battery.lock()
    }
}

/// hidraw paths of the receiver's vendor interface.
pub fn enumerate(api: &HidApi) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != VID || info.product_id() != PID || info.interface_number() != INTERFACE {
            continue;
        }
        let path = info.path().to_string_lossy().into_owned();
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(head: [u8; 5], data: &[u8]) -> [u8; FRAME_LEN] {
        let mut b = [0u8; FRAME_LEN];
        b[..5].copy_from_slice(&head);
        b[5..5 + data.len()].copy_from_slice(data);
        b[FRAME_LEN - 1] = checksum(&b);
        b
    }

    #[test]
    fn the_info_request_is_the_vendor_apps() {
        let r = info_request();
        assert_eq!(&r[..5], &[0x13, 0x05, 0x01, 0x00, 0x00]);
        assert!(r[5..19].iter().all(|&b| b == 0));
        assert_eq!(r[19], 0x19);
    }

    #[test]
    fn reads_the_battery_as_seen_on_an_f75() {
        // Captured from an F75 over the receiver: 100 %, not charging.
        let r = frame([0x13, 0x0a, 0x01, 0x00, 0x04], &[0x05, 0x64, 0x01, 0x00]);
        assert_eq!(parse_battery(&r), Some(Battery { level: 100, charging: false }));
        let r = frame([0x13, 0x0a, 0x01, 0x00, 0x04], &[0x05, 0x37, 0x11, 0x00]);
        assert_eq!(parse_battery(&r), Some(Battery { level: 55, charging: true }));
    }

    #[test]
    fn drops_damaged_or_foreign_reports() {
        let mut r = frame([0x13, 0x0a, 0x01, 0x00, 0x04], &[0x05, 0x64, 0x01, 0x00]);
        r[6] = 0x50; // checksum no longer matches
        assert_eq!(parse_battery(&r), None);
        assert_eq!(parse_battery(&[0x01, 0x00, 0x04, 0, 0, 0, 0, 0]), None, "a key press");
        let other = frame([0x13, 0x0a, 0x01, 0x00, 0x03], &[0x07, 0x01, 0x00]);
        assert_eq!(parse_battery(&other), None);
        let over = frame([0x13, 0x0a, 0x01, 0x00, 0x04], &[0x05, 0xc8, 0x01, 0x00]);
        assert_eq!(parse_battery(&over), None, "over 100 %");
    }

    #[test]
    fn reads_the_model_byte_from_the_info_payload() {
        // Captured: 03 00 00 00 00 cd 01 00 00 00
        let r = frame([0x13, 0x05, 0x01, 0x00, 0x0a], &[0x03, 0, 0, 0, 0, 0xcd, 0x01, 0, 0, 0]);
        let (cmd, total, idx, data) = parse_frame(&r).unwrap();
        assert_eq!((cmd, total, idx, data[5]), (0x05, 1, 0, 0xcd));
    }
}

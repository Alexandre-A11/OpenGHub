//! AULA F75 through its 2.4 GHz receiver (`3554:fa09`).
//!
//! The receiver relays a different protocol over the radio: 20-byte frames on
//! report `0x13`, `[13, cmd, chunks, index, length, data[14], checksum]`, the
//! checksum being the sum of bytes 0-18. Writing settings this way is what
//! bricked F75s (the radio now and then delivers a chunk twice, and a
//! settings block put back together from that stopped the keyboard typing),
//! and writing the cable's settings block over the radio (byte 14 `00`
//! instead of `01`) is what did it. This module:
//!
//! - **identifies** the keyboard with the info request (`0x05`) the vendor app
//!   sends at startup; the model byte is payload byte 5, `0xCD` on an F75;
//! - **listens** for the status messages the keyboard sends on its own when
//!   something changes (plugged in, woken up): `13 0a ..` with data
//!   `05 level flags`, flags bit 4 meaning charging. There is no battery query;
//! - **reads** the settings block (`0x44`) twice and only trusts two identical,
//!   whole copies, so a doubled chunk cannot slip in;
//! - **writes** the same payloads as the cable, in 14-byte chunks that the
//!   keyboard echoes back and that are resent until the echo matches: settings
//!   (`0x04`, only a block whose byte 14 says 2.4 GHz, and read back after),
//!   palette (`0x09`), per-key colours (`0x02`), the standard and Fn layers of
//!   the key map (`0x01`; the other two layers have never been seen over the
//!   radio and are not sent) and macros (`0x03`).

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::hidpp::{Error, Result};

pub const VID: u16 = 0x3554;
pub const PID: u16 = 0xfa09;
const INTERFACE: i32 = 1;
const REPORT: u8 = 0x13;
const FRAME_LEN: usize = 20;
const CMD_INFO: u8 = 0x05;
const CMD_READ_CONFIG: u8 = 0x44;
const CMD_CONFIG: u8 = 0x04;
const CMD_PALETTE: u8 = 0x09;
const CMD_KEY_COLOURS: u8 = 0x02;
const CMD_KEYMAP: u8 = 0x01;
const CMD_MACROS: u8 = 0x03;
const CHUNK: usize = 14;
/// The vendor app's smallest gap between chunks.
const CHUNK_GAP: Duration = Duration::from_millis(13);
/// The per-key frame as sent over the radio: the three 126-byte planes,
/// padded to 384 like the vendor app's.
const KEY_COLOURS_RADIO_LEN: usize = 384;
/// Settings take longer to land over the radio.
const CONFIG_SETTLE: Duration = Duration::from_millis(800);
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

/// One chunk: `[13, cmd, chunks, index, page << 4 | length, data, checksum]`.
fn packet(cmd: u8, total: u8, idx: u8, page: u8, data: &[u8]) -> [u8; FRAME_LEN] {
    let mut b = [0u8; FRAME_LEN];
    b[..5].copy_from_slice(&[REPORT, cmd, total, idx, (page << 4) | data.len() as u8]);
    b[5..5 + data.len()].copy_from_slice(data);
    b[FRAME_LEN - 1] = checksum(&b);
    b
}

/// A read request: one empty chunk.
fn request(cmd: u8) -> [u8; FRAME_LEN] {
    packet(cmd, 1, 0, 0, &[])
}

/// A payload as chunks. Fails rather than build a frame that does not fit.
fn chunks(cmd: u8, page: u8, payload: &[u8]) -> Result<Vec<[u8; FRAME_LEN]>> {
    let parts: Vec<&[u8]> = payload.chunks(CHUNK).collect();
    if parts.is_empty() || parts.len() > u8::MAX as usize || page > 0x0f {
        return Err(Error::other("payload does not fit the 2.4 GHz frames"));
    }
    let total = parts.len() as u8;
    Ok(parts.iter().enumerate().map(|(i, d)| packet(cmd, total, i as u8, page, d)).collect())
}

/// The key-map page that holds nothing: the only one sent for the layers
/// never seen over the radio, and it is skipped rather than sent.
fn is_empty_page(p: &[u8]) -> bool {
    p.len() == crate::aula_keymap::PAGE_LEN && p[..p.len() - 4].iter().all(|&b| b == 0) && p[p.len() - 4..] == [0, 0, 0x5a, 0xa5]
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
    sent_keys: parking_lot::Mutex<Option<crate::aula::KeyColours>>,
}

impl RxHandle {
    pub fn open(api: &HidApi, path: &str) -> Result<Self> {
        let cpath = std::ffi::CString::new(path).map_err(|_| Error::other("hid path contained a NUL byte"))?;
        Ok(RxHandle { device: api.open_path(&cpath)?, path: path.to_string(), battery: Default::default(), sent_keys: Default::default() })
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

    /// A read-type command: one request, the reply streamed back in chunks.
    /// A chunk that arrives twice lands on its own index, never in between;
    /// a reply whose chunk count changes midway is thrown away.
    fn query(&self, cmd: u8, tries: usize) -> Result<Vec<u8>> {
        for _ in 0..tries {
            while self.read(Duration::ZERO).is_some() {}
            self.device.write(&request(cmd))?;
            let mut parts: Vec<Option<Vec<u8>>> = Vec::new();
            let mut total = None;
            let end = Instant::now() + Duration::from_millis(400);
            while let Some(r) = self.read(end.saturating_duration_since(Instant::now())) {
                let Some((c, n, idx, data)) = parse_frame(&r) else { continue };
                if c != cmd || n == 0 || idx >= n {
                    continue;
                }
                if total.is_some_and(|t| t != n) {
                    break;
                }
                total = Some(n);
                parts.resize(n as usize, None);
                parts[idx as usize] = Some(data.to_vec());
                if parts.iter().all(Option::is_some) {
                    return Ok(parts.into_iter().flatten().flatten().collect());
                }
            }
        }
        Err(Error::other("no reply from the keyboard over 2.4 GHz (asleep or out of range?)"))
    }

    /// The model byte, from the info request. A sleeping keyboard does not
    /// answer; the request is repeated a few times, as chunks can be lost,
    /// and the scan asks again later.
    pub fn model(&self) -> Result<u8> {
        self.query(CMD_INFO, 3)?.get(5).copied().ok_or(Error::Malformed)
    }

    /// Sends a payload chunk by chunk. Each chunk is echoed back by the
    /// keyboard; it is resent until the echo matches it byte for byte, or the
    /// write fails.
    fn send(&self, cmd: u8, page: u8, payload: &[u8]) -> Result<()> {
        let frames = chunks(cmd, page, payload)?;
        let count = frames.len();
        for (i, f) in frames.iter().enumerate() {
            let mut acked = false;
            for _ in 0..4 {
                while self.read(Duration::ZERO).is_some() {}
                self.device.write(f)?;
                let end = Instant::now() + Duration::from_millis(300);
                while let Some(r) = self.read(end.saturating_duration_since(Instant::now())) {
                    if r[..FRAME_LEN] == f[..] {
                        acked = true;
                        break;
                    }
                }
                if acked {
                    break;
                }
            }
            if !acked {
                return Err(Error::other(format!(
                    "the keyboard did not confirm part {}/{count} over 2.4 GHz; press a key to wake it, or use the cable",
                    i + 1
                )));
            }
            std::thread::sleep(CHUNK_GAP);
        }
        Ok(())
    }

    /// Takes in what the keyboard sent since the last call and returns the
    /// battery as last reported, if it ever was.
    pub fn poll_battery(&self) -> Option<Battery> {
        while self.read(Duration::ZERO).is_some() {}
        *self.battery.lock()
    }
}

impl crate::aula::AulaLink for RxHandle {
    /// Two whole copies, identical, both passing the block checks; a doubled
    /// or lost chunk shows up as a difference and nothing is trusted.
    fn read_config(&self) -> Result<crate::aula::Config> {
        let mut last = Error::Malformed;
        for _ in 0..3 {
            let pair = self.query(CMD_READ_CONFIG, 4).and_then(|a| Ok((a, self.query(CMD_READ_CONFIG, 4)?)));
            match pair {
                Ok((a, b)) if a == b => match crate::aula::Config::parse(&a) {
                    Ok(cfg) => return Ok(cfg),
                    Err(e) => last = e,
                },
                Ok(_) => last = Error::other("two reads of the keyboard's settings over 2.4 GHz differed"),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
    fn link_flag(&self) -> u8 {
        crate::aula::LINK_RADIO
    }
    /// Only a block that says 2.4 GHz, and read back afterwards.
    fn write_config(&self, cfg: &crate::aula::Config) -> Result<()> {
        if cfg.bytes()[crate::aula::OFF_LINK] != crate::aula::LINK_RADIO {
            return Err(Error::other("refusing to write a cable settings block over 2.4 GHz"));
        }
        self.send(CMD_CONFIG, 0, cfg.bytes())?;
        std::thread::sleep(CONFIG_SETTLE);
        let back = crate::aula::AulaLink::read_config(self)?;
        if back != *cfg {
            return Err(Error::other("the keyboard's settings did not read back as written over 2.4 GHz"));
        }
        Ok(())
    }
    fn write_palette(&self, payload: &[u8; crate::aula::PALETTE_LEN]) -> Result<()> {
        self.send(CMD_PALETTE, 0, payload)
    }
    fn write_key_colours(&self, frame: &[u8; crate::aula::KEY_COLOURS_LEN]) -> Result<()> {
        let mut padded = [0u8; KEY_COLOURS_RADIO_LEN];
        padded[..frame.len()].copy_from_slice(frame);
        self.send(CMD_KEY_COLOURS, 0, &padded)
    }
    /// The standard and Fn layers. The other two have never been seen over
    /// the radio: an empty one is skipped, anything else refused.
    fn write_keymap_page(&self, page: u8, payload: &[u8; crate::aula_keymap::PAGE_LEN]) -> Result<()> {
        if page >= 2 {
            if is_empty_page(payload) {
                return Ok(());
            }
            return Err(Error::other("layers past Fn can only be written over the cable"));
        }
        self.send(CMD_KEYMAP, page, payload)
    }
    fn write_macros(&self, blob: &[u8]) -> Result<()> {
        self.send(CMD_MACROS, 0, blob)
    }
    fn config_settle(&self) -> Duration {
        // write_config already waited and read the block back.
        Duration::from_millis(100)
    }
    fn sent_keys_slot(&self) -> &parking_lot::Mutex<Option<crate::aula::KeyColours>> {
        &self.sent_keys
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
        let r = request(CMD_INFO);
        assert_eq!(&r[..5], &[0x13, 0x05, 0x01, 0x00, 0x00]);
        assert!(r[5..19].iter().all(|&b| b == 0));
        assert_eq!(r[19], 0x19);
    }

    #[test]
    fn a_config_block_goes_out_as_ten_chunks_like_the_vendor_apps() {
        // keylux-linux's capture: 13 04 0a 00 0e 00 03 03 01 ...; tail 13 04 0a 09 02 5a a5.
        let mut block = [0u8; 128];
        block[..14].copy_from_slice(&[0x00, 0x03, 0x03, 0x01, 0x00, 0x00, 0x04, 0x04, 0x07, 0x00, 0x03, 0x20, 0x01, 0x00]);
        block[126..].copy_from_slice(&[0x5a, 0xa5]);
        let f = chunks(CMD_CONFIG, 0, &block).unwrap();
        assert_eq!(f.len(), 10);
        assert_eq!(&f[0][..10], &[0x13, 0x04, 0x0a, 0x00, 0x0e, 0x00, 0x03, 0x03, 0x01, 0x00]);
        assert_eq!(&f[9][..7], &[0x13, 0x04, 0x0a, 0x09, 0x02, 0x5a, 0xa5]);
        assert!(f.iter().all(|c| checksum(c) == c[19]));
    }

    #[test]
    fn the_fn_layer_carries_its_page_in_the_length_byte() {
        let page = [0u8; 512];
        let f = chunks(CMD_KEYMAP, 1, &page).unwrap();
        assert_eq!(f.len(), 37);
        assert_eq!(f[0][4], 0x1e);
        assert_eq!(f[36][4], 0x10 | (512 % 14) as u8);
    }

    #[test]
    fn only_the_empty_layer_counts_as_empty() {
        let mut p = [0u8; 512];
        p[508..].copy_from_slice(&[0, 0, 0x5a, 0xa5]);
        assert!(is_empty_page(&p));
        p[0] = 1;
        assert!(!is_empty_page(&p));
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

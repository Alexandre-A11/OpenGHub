//! AULA F75 mechanical keyboard over its USB cable (Sinowealth `258a:010c`).
//!
//! Not HID++: the board takes 520-byte HID **feature reports** on report id
//! `0x06`, on its vendor interface (1):
//!
//! ```text
//! [0]=06 [1]=cmd [2]=page [3]=00 [4]=01 [5]=00 [6..7]=payload length (LE) [8..]=payload
//! ```
//!
//! A read sends that header and then fetches the reply as a feature report.
//! The protocol facts come from community reverse engineering (OpenAula,
//! keylux-linux) and are re-implemented here.
//!
//! The settings live in a 128-byte config block in **non-volatile** memory on
//! the same chip that scans the keys. A bad block has stopped boards from
//! typing until reflashed, so this module only ever writes a block it has just
//! read from the same keyboard, after checking its `5A A5` signature, and
//! changes only the lighting bytes whose meaning is known. The 2.4 GHz
//! receiver speaks a different protocol and is not driven here.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};

use crate::hidpp::{Error, Result};

pub const VID: u16 = 0x258a;
pub const PID_WIRED: u16 = 0x010c;
/// The vendor interface; interface 0 is the boot keyboard the OS owns.
const INTERFACE: i32 = 1;
/// Reply byte 13 of `CMD_INFO` on an F75. Other Sinowealth AULA boards share
/// the protocol but not the layout, so anything else is left alone.
pub const MODEL_F75: u8 = 0xcd;

const REPORT_ID: u8 = 0x06;
const REPORT_LEN: usize = 520;
const HEADER_LEN: usize = 8;

const CMD_INFO: u8 = 0x82;
const CMD_READ_CONFIG: u8 = 0x84;
const CMD_WRITE_CONFIG: u8 = 0x04;
const CMD_PALETTE: u8 = 0x0a;

const CONFIG_LEN: usize = 128;
const PALETTE_LEN: usize = 512;
const SIGNATURE: [u8; 2] = [0x5a, 0xa5];

/// Config block offsets.
const OFF_CUSTOM_FLAG: usize = 9;
const OFF_EFFECT: usize = 10;
/// Per effect `e`: brightness at `56 + 2e`, `speed << 4 | colour slot` at `57 + 2e`.
const OFF_EFFECT_TABLE: usize = 56;

pub const MAX_BRIGHTNESS: u8 = 9;
pub const MAX_SPEED: u8 = 4;
/// Colour slot meaning "cycle through colours" instead of a palette colour.
const RAINBOW_SLOT: u8 = 7;
/// Colours per effect in the palette.
pub const PALETTE_SLOTS: usize = 7;
/// Effect ids that have a palette entry (`21 * e` in the 512-byte table).
const PALETTE_EFFECTS: std::ops::RangeInclusive<u8> = 1..=23;
/// The vendor's per-key effect. Its colour layout is not verified on hardware
/// yet, so the app can show it but never selects it.
pub const EFFECT_CUSTOM: u8 = 21;

/// Firmware effects: hardware id, name, whether it takes a colour.
pub const EFFECTS: &[(u8, &str, bool)] = &[
    (0, "Off", false),
    (1, "Fixed", true),
    (2, "Breathing", true),
    (3, "Spectrum", false),
    (4, "Flash away", true),
    (5, "Raindrops", true),
    (6, "Rainbow wheel", true),
    (7, "Ripples", true),
    (8, "Stars", true),
    (9, "Shadow", true),
    (10, "Snake", true),
    (11, "Neon stream", true),
    (12, "Reaction", true),
    (13, "Sine wave", true),
    (14, "Scanning", true),
    (15, "Windmill", false),
    (16, "Waterfall", false),
    (17, "Blossoming", false),
    (18, "Storm", true),
];

/// The vendor app's colours for a new palette entry.
pub const DEFAULT_PALETTE: [[u8; 3]; PALETTE_SLOTS] = [
    [0xff, 0x00, 0x00],
    [0x00, 0xff, 0x00],
    [0x00, 0x00, 0xff],
    [0xff, 0xff, 0x00],
    [0xff, 0x00, 0xff],
    [0x00, 0xff, 0xff],
    [0xff, 0xff, 0xff],
];

pub fn effect_name(id: u8) -> Option<&'static str> {
    if id == EFFECT_CUSTOM {
        return Some("Custom (per key)");
    }
    EFFECTS.iter().find(|(e, _, _)| *e == id).map(|(_, n, _)| *n)
}

fn takes_colour(id: u8) -> bool {
    EFFECTS.iter().any(|(e, _, c)| *e == id && *c)
}

/// One effect as the UI lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectInfo {
    pub id: u8,
    pub name: String,
    pub color: bool,
}

pub fn effect_list() -> Vec<EffectInfo> {
    EFFECTS.iter().map(|(id, name, color)| EffectInfo { id: *id, name: (*name).into(), color: *color }).collect()
}

/// What the keyboard's lighting is set to, as read from its config block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lighting {
    pub effect: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rainbow: bool,
    /// Palette slot in use (0-6), meaningful when not `rainbow`. The palette
    /// itself cannot be read back from the board; the app keeps its own copy.
    pub color_slot: u8,
}

/// A lighting change. `None` keeps what the keyboard has.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightingRequest {
    pub effect: u8,
    pub brightness: Option<u8>,
    pub speed: Option<u8>,
    /// Paint the effect in this colour (palette slot 0)…
    pub color: Option<[u8; 3]>,
    /// …or cycle colours. Wins over `color`.
    #[serde(default)]
    pub rainbow: bool,
}

/// A config block that passed the checks, and nothing else.
#[derive(Debug, Clone, PartialEq)]
pub struct Config([u8; CONFIG_LEN]);

impl Config {
    /// Accepts a block only if it is whole: the busy firmware returns
    /// truncated, mostly-zero buffers, and writing one back would wipe the
    /// keyboard's settings.
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let block: [u8; CONFIG_LEN] = raw
            .get(..CONFIG_LEN)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Error::other("keyboard config block is too short"))?;
        if block[CONFIG_LEN - 2..] != SIGNATURE {
            return Err(Error::other("keyboard config block has no 5A A5 signature; not touching it"));
        }
        // A duplicated chunk glued in shifts every later setting; seen after
        // the vendor app wrote over a flaky 2.4 GHz link.
        if block[13..21] == block[0..8] {
            return Err(Error::other("keyboard config block looks shifted (corrupted); not touching it"));
        }
        Ok(Config(block))
    }

    pub fn bytes(&self) -> &[u8; CONFIG_LEN] {
        &self.0
    }

    pub fn lighting(&self) -> Lighting {
        let effect = self.0[OFF_EFFECT];
        let (brightness, packed) = match effect_slot(effect) {
            Some(i) => (self.0[i], self.0[i + 1]),
            None => (0, 0),
        };
        Lighting {
            effect,
            brightness: brightness.min(MAX_BRIGHTNESS),
            speed: (packed >> 4).min(MAX_SPEED),
            rainbow: packed & 0x0f == RAINBOW_SLOT,
            color_slot: (packed & 0x0f).min(PALETTE_SLOTS as u8 - 1),
        }
    }

    /// The same block with the lighting changed: effect, custom flag and that
    /// effect's brightness/speed/slot bytes. Every other byte is kept.
    pub fn with_lighting(&self, req: &LightingRequest) -> Result<Config> {
        if effect_name(req.effect).is_none() || req.effect == EFFECT_CUSTOM {
            return Err(Error::other(format!("unknown keyboard effect {}", req.effect)));
        }
        if req.brightness.is_some_and(|b| b > MAX_BRIGHTNESS) {
            return Err(Error::other(format!("brightness is 0-{MAX_BRIGHTNESS}")));
        }
        if req.speed.is_some_and(|s| s > MAX_SPEED) {
            return Err(Error::other(format!("speed is 0-{MAX_SPEED}")));
        }
        let mut out = self.0;
        out[OFF_EFFECT] = req.effect;
        out[OFF_CUSTOM_FLAG] = 0;
        if let Some(i) = effect_slot(req.effect) {
            if let Some(b) = req.brightness {
                out[i] = b;
            }
            let mut packed = out[i + 1];
            if let Some(s) = req.speed {
                packed = (s << 4) | (packed & 0x0f);
            }
            if req.rainbow {
                packed = (packed & 0xf0) | RAINBOW_SLOT;
            } else if req.color.is_some() {
                packed &= 0xf0; // slot 0 carries the requested colour
            }
            out[i + 1] = packed;
        }
        Config::parse(&out)
    }
}

/// Index of an effect's brightness byte, if it has one inside the block.
fn effect_slot(effect: u8) -> Option<usize> {
    let i = OFF_EFFECT_TABLE + 2 * effect as usize;
    (effect != 0 && i + 1 < CONFIG_LEN - 2).then_some(i)
}

/// Palette: up to seven colours per effect. Write-only on the board.
pub type Palette = std::collections::BTreeMap<u8, [[u8; 3]; PALETTE_SLOTS]>;

/// The 512-byte palette table: effect `e`'s seven colours at `21 * e`.
/// Effects with no saved colours get the vendor defaults (1-13) or black.
pub fn palette_payload(palette: &Palette) -> [u8; PALETTE_LEN] {
    let mut p = [0u8; PALETTE_LEN];
    for e in PALETTE_EFFECTS {
        let colours = palette.get(&e).copied().unwrap_or(if e <= 13 { DEFAULT_PALETTE } else { [[0; 3]; PALETTE_SLOTS] });
        let base = 21 * e as usize;
        for (slot, rgb) in colours.iter().enumerate() {
            p[base + 3 * slot..base + 3 * slot + 3].copy_from_slice(rgb);
        }
    }
    p[506..508].copy_from_slice(&SIGNATURE);
    p
}

/// `[0]=06 [1]=cmd [2]=page [3]=0 [4]=1 [5]=0 [6..7]=len`, payload, zero padded.
fn frame(cmd: u8, page: u8, len: usize, payload: &[u8]) -> [u8; REPORT_LEN] {
    let mut buf = [0u8; REPORT_LEN];
    let [lo, hi] = (len as u16).to_le_bytes();
    buf[..HEADER_LEN].copy_from_slice(&[REPORT_ID, cmd, page, 0, 1, 0, lo, hi]);
    let n = payload.len().min(REPORT_LEN - HEADER_LEN);
    buf[HEADER_LEN..HEADER_LEN + n].copy_from_slice(&payload[..n]);
    buf
}

/// The keyboard's vendor interface, open.
pub struct AulaHandle {
    device: HidDevice,
    pub path: String,
}

impl AulaHandle {
    pub fn open(api: &HidApi, path: &str) -> Result<Self> {
        let cpath = std::ffi::CString::new(path).map_err(|_| Error::other("hid path contained a NUL byte"))?;
        Ok(AulaHandle { device: api.open_path(&cpath)?, path: path.to_string() })
    }

    /// Read-type command: header out, reply back as a feature report.
    fn query(&self, cmd: u8, page: u8, len: usize) -> Result<Vec<u8>> {
        self.device.send_feature_report(&frame(cmd, page, len, &[]))?;
        std::thread::sleep(Duration::from_millis(30));
        let mut buf = [0u8; REPORT_LEN];
        buf[0] = REPORT_ID;
        let n = self.device.get_feature_report(&mut buf)?;
        if n < 2 || buf[1] != cmd {
            return Err(Error::Malformed);
        }
        Ok(buf[..n].to_vec())
    }

    fn write(&self, cmd: u8, page: u8, payload: &[u8]) -> Result<()> {
        self.device.send_feature_report(&frame(cmd, page, payload.len(), payload))?;
        // The firmware applies writes asynchronously; give it room before the
        // next command, as the vendor app does.
        std::thread::sleep(Duration::from_millis(50));
        Ok(())
    }

    /// The model byte (`0xCD` on an F75).
    pub fn model(&self) -> Result<u8> {
        let reply = self.query(CMD_INFO, 1, 6)?;
        reply.get(13).copied().ok_or(Error::Malformed)
    }

    /// Reads and checks the config block. A busy keyboard can hand back a
    /// damaged copy, so a few attempts are made before giving up.
    pub fn read_config(&self) -> Result<Config> {
        let mut last = Error::Malformed;
        for _ in 0..3 {
            match self.query(CMD_READ_CONFIG, 0, CONFIG_LEN).and_then(|r| {
                Config::parse(r.get(HEADER_LEN..).ok_or(Error::Malformed)?)
            }) {
                Ok(cfg) => return Ok(cfg),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        Err(last)
    }

    pub fn lighting(&self) -> Result<Lighting> {
        Ok(self.read_config()?.lighting())
    }

    /// Read, change the lighting bytes, write back; then the palette when a
    /// colour was asked for. Returns what the keyboard reports afterwards.
    pub fn set_lighting(&self, req: &LightingRequest, palette: &Palette) -> Result<Lighting> {
        let current = self.read_config()?;
        let updated = current.with_lighting(req)?;
        if updated != current {
            self.write(CMD_WRITE_CONFIG, 0, updated.bytes())?;
        }
        if req.color.is_some() && !req.rainbow && takes_colour(req.effect) {
            self.write(CMD_PALETTE, 0, &palette_payload(palette))?;
        }
        // The firmware repaints a moment after a config write; read once it settles.
        std::thread::sleep(Duration::from_millis(150));
        Ok(self.read_config().map(|c| c.lighting()).unwrap_or_else(|_| updated.lighting()))
    }
}

/// hidraw paths of AULA F75 vendor interfaces, wired.
pub fn enumerate(api: &HidApi) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != VID || info.product_id() != PID_WIRED || info.interface_number() != INTERFACE {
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

    /// A block shaped like the factory one: some settings, the per-effect
    /// table, the signature.
    fn sample() -> [u8; CONFIG_LEN] {
        let mut b = [0u8; CONFIG_LEN];
        b[..14].copy_from_slice(&[0x00, 0x03, 0x03, 0x01, 0x00, 0x00, 0x04, 0x04, 0x07, 0x00, 11, 0x20, 0x01, 0x00]);
        for e in 1..=18usize {
            b[56 + 2 * e] = 9;
            b[57 + 2 * e] = 0x47; // speed 4, rainbow
        }
        b[126..].copy_from_slice(&SIGNATURE);
        b
    }

    #[test]
    fn rejects_blocks_without_the_signature_or_shifted() {
        assert!(Config::parse(&sample()).is_ok());
        let mut no_sig = sample();
        no_sig[127] = 0;
        assert!(Config::parse(&no_sig).is_err());
        let mut shifted = sample();
        let head: [u8; 8] = shifted[0..8].try_into().unwrap();
        shifted[13..21].copy_from_slice(&head);
        assert!(Config::parse(&shifted).is_err());
        assert!(Config::parse(&[0u8; 20]).is_err());
    }

    #[test]
    fn reads_the_active_effects_lighting() {
        let mut b = sample();
        b[10] = 2;
        b[56 + 4] = 5;
        b[57 + 4] = 0x21; // speed 2, slot 1
        let l = Config::parse(&b).unwrap().lighting();
        assert_eq!(l, Lighting { effect: 2, brightness: 5, speed: 2, rainbow: false, color_slot: 1 });
    }

    #[test]
    fn changes_only_the_lighting_bytes() {
        let cfg = Config::parse(&sample()).unwrap();
        let req = LightingRequest { effect: 1, brightness: Some(3), speed: Some(1), color: Some([1, 2, 3]), rainbow: false };
        let out = cfg.with_lighting(&req).unwrap();
        let (a, b) = (cfg.bytes(), out.bytes());
        let changed: Vec<usize> = (0..CONFIG_LEN).filter(|&i| a[i] != b[i]).collect();
        // effect byte, effect 1's brightness and speed/slot.
        assert_eq!(changed, vec![10, 58, 59]);
        assert_eq!(out.lighting(), Lighting { effect: 1, brightness: 3, speed: 1, rainbow: false, color_slot: 0 });
        assert_eq!(&b[126..], &SIGNATURE);
    }

    #[test]
    fn refuses_unknown_or_out_of_range_requests() {
        let cfg = Config::parse(&sample()).unwrap();
        for req in [
            LightingRequest { effect: 19, ..Default::default() },
            LightingRequest { effect: EFFECT_CUSTOM, ..Default::default() },
            LightingRequest { effect: 1, brightness: Some(10), ..Default::default() },
            LightingRequest { effect: 1, speed: Some(5), ..Default::default() },
        ] {
            assert!(cfg.with_lighting(&req).is_err(), "{req:?}");
        }
    }

    #[test]
    fn off_keeps_the_effect_table() {
        let cfg = Config::parse(&sample()).unwrap();
        let out = cfg.with_lighting(&LightingRequest { effect: 0, brightness: Some(1), ..Default::default() }).unwrap();
        assert_eq!(&out.bytes()[56..126], &cfg.bytes()[56..126]);
        assert_eq!(out.lighting().effect, 0);
    }

    #[test]
    fn palette_puts_each_effect_at_21_bytes_and_signs_it() {
        let mut pal = Palette::new();
        let mut cols = DEFAULT_PALETTE;
        cols[0] = [0x12, 0x34, 0x56];
        pal.insert(1, cols);
        let p = palette_payload(&pal);
        assert_eq!(&p[21..24], &[0x12, 0x34, 0x56]);
        assert_eq!(&p[42..45], &[0xff, 0x00, 0x00]); // effect 2: defaults
        assert_eq!(&p[21 * 14..21 * 14 + 3], &[0, 0, 0]); // past 13: black
        assert_eq!(&p[506..508], &SIGNATURE);
    }

    #[test]
    fn frames_carry_header_and_length() {
        let f = frame(CMD_READ_CONFIG, 0, CONFIG_LEN, &[]);
        assert_eq!(&f[..8], &[0x06, 0x84, 0x00, 0x00, 0x01, 0x00, 0x80, 0x00]);
        assert_eq!(f.len(), REPORT_LEN);
    }
}

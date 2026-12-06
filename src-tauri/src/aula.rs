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
//! changes only the lighting bytes whose meaning is known. Per-key colours
//! are a separate frame (`0x06`), sent once after the mode is selected. The 2.4 GHz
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
/// Per-key colours: three planes (R, then G, then B) of one byte per LED.
const CMD_KEY_COLOURS: u8 = 0x06;
/// LED slots per plane. Both community drivers that run on hardware use 126.
pub const KEY_SLOTS: usize = 126;
pub const KEY_COLOURS_LEN: usize = 3 * KEY_SLOTS;
/// The per-key mode needs effect 1's speed/slot byte at this value as well;
/// with only the flag and the effect set, the board goes dark.
const OFF_PER_KEY_EXTRA: usize = 59;
const PER_KEY_EXTRA: u8 = 0x47;
/// The firmware repaints from its config a few hundred milliseconds after a
/// config write, wiping a colour frame sent in the meantime.
const CONFIG_SETTLE: Duration = Duration::from_millis(400);
/// Live frames (`0x08`): 126 slots of interleaved RGB, the vendor app's
/// music-reactive path. Only over the cable, only in the per-key mode.
const CMD_STREAM: u8 = 0x08;
/// The smallest gap between live frames. The vendor app never goes below
/// about 45 ms; writing faster starves the key scan and drops key presses.
pub const STREAM_GAP: Duration = Duration::from_millis(50);
/// An unchanged frame is resent this often, in case the firmware repainted.
const STREAM_KEEPALIVE: Duration = Duration::from_secs(2);

const CONFIG_LEN: usize = 128;
pub const PALETTE_LEN: usize = 512;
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
/// The vendor's per-key effect: each key shows its own colour from the
/// `0x06` frame.
pub const EFFECT_CUSTOM: u8 = 21;

/// The F75's keys as drawn, row by row: label, LED index (`None` for the
/// knob, which has no light) and width in key units. The LED index is the
/// key-matrix position, column-major: `6 * column + row`.
pub const LAYOUT: &[&[(&str, Option<u8>, f32)]] = &[
    &[("Esc", Some(0), 1.0), ("", None, 0.5), ("F1", Some(12), 1.0), ("F2", Some(18), 1.0), ("F3", Some(24), 1.0), ("F4", Some(30), 1.0), ("", None, 0.25),
      ("F5", Some(36), 1.0), ("F6", Some(42), 1.0), ("F7", Some(48), 1.0), ("F8", Some(54), 1.0), ("", None, 0.25),
      ("F9", Some(60), 1.0), ("F10", Some(66), 1.0), ("F11", Some(72), 1.0), ("F12", Some(78), 1.0), ("", None, 0.5), ("Knob", None, 1.0)],
    &[("`", Some(1), 1.0), ("1", Some(7), 1.0), ("2", Some(13), 1.0), ("3", Some(19), 1.0), ("4", Some(25), 1.0), ("5", Some(31), 1.0), ("6", Some(37), 1.0),
      ("7", Some(43), 1.0), ("8", Some(49), 1.0), ("9", Some(55), 1.0), ("0", Some(61), 1.0), ("-", Some(67), 1.0), ("=", Some(73), 1.0),
      ("Backspace", Some(79), 2.0), ("Del", Some(85), 1.0)],
    &[("Tab", Some(2), 1.5), ("Q", Some(8), 1.0), ("W", Some(14), 1.0), ("E", Some(20), 1.0), ("R", Some(26), 1.0), ("T", Some(32), 1.0), ("Y", Some(38), 1.0),
      ("U", Some(44), 1.0), ("I", Some(50), 1.0), ("O", Some(56), 1.0), ("P", Some(62), 1.0), ("[", Some(68), 1.0), ("]", Some(74), 1.0),
      ("\\", Some(80), 1.5), ("PgUp", Some(86), 1.0)],
    &[("Caps", Some(3), 1.75), ("A", Some(9), 1.0), ("S", Some(15), 1.0), ("D", Some(21), 1.0), ("F", Some(27), 1.0), ("G", Some(33), 1.0), ("H", Some(39), 1.0),
      ("J", Some(45), 1.0), ("K", Some(51), 1.0), ("L", Some(57), 1.0), (";", Some(63), 1.0), ("'", Some(69), 1.0), ("Enter", Some(81), 2.25), ("PgDn", Some(87), 1.0)],
    &[("Shift", Some(4), 2.25), ("Z", Some(10), 1.0), ("X", Some(16), 1.0), ("C", Some(22), 1.0), ("V", Some(28), 1.0), ("B", Some(34), 1.0), ("N", Some(40), 1.0),
      ("M", Some(46), 1.0), (",", Some(52), 1.0), (".", Some(58), 1.0), ("/", Some(64), 1.0), ("Shift", Some(70), 1.75), ("Up", Some(82), 1.0), ("End", Some(88), 1.0)],
    &[("Ctrl", Some(5), 1.25), ("Win", Some(11), 1.25), ("Alt", Some(17), 1.25), ("Space", Some(35), 6.25), ("Fn", Some(53), 1.0), ("Ctrl", Some(59), 1.0),
      ("", None, 1.0), ("Left", Some(77), 1.0), ("Down", Some(83), 1.0), ("Right", Some(89), 1.0)],
];

/// Whether `led` is a key with a light.
pub fn is_key_led(led: u8) -> bool {
    LAYOUT.iter().flat_map(|row| row.iter()).any(|(_, l, _)| *l == Some(led))
}

/// Per-key colours by LED index. Keys left out stay dark.
pub type KeyColours = std::collections::BTreeMap<u8, [u8; 3]>;

/// The `0x06` frame: R plane, G plane, B plane, `KEY_SLOTS` bytes each.
pub fn key_colours_payload(keys: &KeyColours) -> Result<[u8; KEY_COLOURS_LEN]> {
    let mut p = [0u8; KEY_COLOURS_LEN];
    for (&led, &[r, g, b]) in keys {
        if !is_key_led(led) {
            return Err(Error::other(format!("{led} is not a key on this keyboard")));
        }
        let i = led as usize;
        p[i] = r;
        p[KEY_SLOTS + i] = g;
        p[2 * KEY_SLOTS + i] = b;
    }
    Ok(p)
}

/// A live frame: slot `i` at `3 * i`, R G B. Only real keys are lit.
pub fn stream_payload(keys: &KeyColours) -> [u8; KEY_COLOURS_LEN] {
    let mut p = [0u8; KEY_COLOURS_LEN];
    for (&led, rgb) in keys {
        if is_key_led(led) {
            let i = 3 * led as usize;
            p[i..i + 3].copy_from_slice(rgb);
        }
    }
    p
}

/// One key as the UI draws it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyInfo {
    pub label: String,
    pub led: Option<u8>,
    pub width: f32,
}

pub fn key_layout() -> Vec<Vec<KeyInfo>> {
    LAYOUT
        .iter()
        .map(|row| row.iter().map(|(l, led, w)| KeyInfo { label: (*l).into(), led: *led, width: *w }).collect())
        .collect()
}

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
    let mut list: Vec<EffectInfo> =
        EFFECTS.iter().map(|(id, name, color)| EffectInfo { id: *id, name: (*name).into(), color: *color }).collect();
    list.push(EffectInfo { id: EFFECT_CUSTOM, name: "Custom (per key)".into(), color: false });
    list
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
    /// Per-key colours, for `EFFECT_CUSTOM` (which needs them).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<KeyColours>,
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
        if effect_name(req.effect).is_none() {
            return Err(Error::other(format!("unknown keyboard effect {}", req.effect)));
        }
        let per_key = req.effect == EFFECT_CUSTOM;
        if req.brightness.is_some_and(|b| b > MAX_BRIGHTNESS) {
            return Err(Error::other(format!("brightness is 0-{MAX_BRIGHTNESS}")));
        }
        if req.speed.is_some_and(|s| s > MAX_SPEED) {
            return Err(Error::other(format!("speed is 0-{MAX_SPEED}")));
        }
        let mut out = self.0;
        out[OFF_EFFECT] = req.effect;
        out[OFF_CUSTOM_FLAG] = per_key as u8;
        if per_key {
            out[OFF_PER_KEY_EXTRA] = PER_KEY_EXTRA;
        }
        if let Some(i) = effect_slot(req.effect).filter(|_| !per_key) {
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
        if let (true, Some(i), Some(b)) = (per_key, effect_slot(req.effect), req.brightness) {
            out[i] = b;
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
    /// The key colours last sent: the board cannot report them.
    sent_keys: parking_lot::Mutex<Option<KeyColours>>,
    /// The last live frame and when it went out.
    stream_state: parking_lot::Mutex<Option<(std::time::Instant, [u8; KEY_COLOURS_LEN])>>,
}

impl AulaHandle {
    pub fn open(api: &HidApi, path: &str) -> Result<Self> {
        let cpath = std::ffi::CString::new(path).map_err(|_| Error::other("hid path contained a NUL byte"))?;
        Ok(AulaHandle { device: api.open_path(&cpath)?, path: path.to_string(), sent_keys: Default::default(), stream_state: Default::default() })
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

    /// See [`AulaLink::write_keymap`].
    pub fn write_keymap(&self, map: &crate::aula_keymap::Keymap) -> Result<()> {
        AulaLink::write_keymap(self, map)
    }

    /// See [`AulaLink::set_lighting`].
    pub fn set_lighting(&self, req: &LightingRequest, palette: &Palette) -> Result<Lighting> {
        AulaLink::set_lighting(self, req, palette)
    }

    /// The key colours this handle last sent, if any.
    pub fn sent_keys(&self) -> Option<KeyColours> {
        self.sent_keys.lock().clone()
    }

    /// Forgets the colours sent, so the next profile apply sends them again
    /// (after live frames, the board no longer shows them).
    pub fn forget_keys(&self) {
        *self.sent_keys.lock() = None;
    }

    /// Sends one live frame, at most every `STREAM_GAP`, skipping a frame the
    /// board already shows unless the keepalive is due. The keyboard must be
    /// in the per-key mode, or it shows one flat colour.
    pub fn stream(&self, keys: &KeyColours) -> Result<()> {
        let frame = stream_payload(keys);
        let mut last = self.stream_state.lock();
        if let Some((at, prev)) = last.as_ref() {
            if *prev == frame && at.elapsed() < STREAM_KEEPALIVE {
                return Ok(());
            }
            let since = at.elapsed();
            if since < STREAM_GAP {
                std::thread::sleep(STREAM_GAP - since);
            }
        }
        self.device.send_feature_report(&frame_report(CMD_STREAM, &frame))?;
        *last = Some((std::time::Instant::now(), frame));
        Ok(())
    }

    /// Ends live frames: the next one is always sent.
    pub fn stream_reset(&self) {
        *self.stream_state.lock() = None;
    }
}

fn frame_report(cmd: u8, payload: &[u8]) -> [u8; REPORT_LEN] {
    frame(cmd, 0, payload.len(), payload)
}

/// Byte 14 of the config block: `00` on the cable, `01` over the 2.4 GHz
/// receiver. Writing the cable's value over the radio stopped an F75 typing
/// until its firmware was reflashed, so a block is only written over the link
/// its byte 14 names, and this byte is never changed.
pub const OFF_LINK: usize = 14;
pub const LINK_WIRED: u8 = 0x00;
pub const LINK_RADIO: u8 = 0x01;

/// A way to reach the keyboard: the cable or the 2.4 GHz receiver. The
/// lighting and key-map logic is shared; each link carries the same payloads
/// its own way and keeps its own guards.
pub trait AulaLink {
    /// A checked config block, freshly read.
    fn read_config(&self) -> Result<Config>;
    /// The value byte 14 has on this link.
    fn link_flag(&self) -> u8;
    fn write_config(&self, cfg: &Config) -> Result<()>;
    fn write_palette(&self, payload: &[u8; PALETTE_LEN]) -> Result<()>;
    fn write_key_colours(&self, frame: &[u8; KEY_COLOURS_LEN]) -> Result<()>;
    fn write_keymap_page(&self, page: u8, payload: &[u8; crate::aula_keymap::PAGE_LEN]) -> Result<()>;
    fn write_macros(&self, blob: &[u8]) -> Result<()>;
    /// How long the firmware takes to repaint after a config write.
    fn config_settle(&self) -> Duration;
    fn sent_keys_slot(&self) -> &parking_lot::Mutex<Option<KeyColours>>;

    /// Read, change the lighting bytes, write back; then the palette when a
    /// colour was asked for. Returns what the keyboard reports afterwards.
    ///
    /// The per-key effect also sends the key colours, once, after the
    /// firmware's repaint from the new config, and never in a loop: repeated
    /// colour frames blank the board.
    fn set_lighting(&self, req: &LightingRequest, palette: &Palette) -> Result<Lighting> {
        let keys = match (req.effect == EFFECT_CUSTOM, &req.keys) {
            (true, Some(k)) => Some(key_colours_payload(k)?),
            (true, None) => return Err(Error::other("the per-key effect needs key colours")),
            _ => None,
        };
        let current = self.read_config()?;
        if current.bytes()[OFF_LINK] != self.link_flag() {
            return Err(Error::other(
                "the keyboard's settings name the other connection (cable vs 2.4 GHz); not touching them",
            ));
        }
        let updated = current.with_lighting(req)?;
        if updated != current {
            self.write_config(&updated)?;
            if keys.is_some() {
                std::thread::sleep(self.config_settle());
            }
        }
        if let Some(frame) = keys {
            self.write_key_colours(&frame)?;
            *self.sent_keys_slot().lock() = req.keys.clone();
        }
        if req.color.is_some() && !req.rainbow && takes_colour(req.effect) {
            self.write_palette(&palette_payload(palette))?;
        }
        // The firmware repaints a moment after a config write; read once it settles.
        std::thread::sleep(Duration::from_millis(150));
        Ok(self.read_config().map(|c| c.lighting()).unwrap_or_else(|_| updated.lighting()))
    }

    /// Writes the key map (every layer) and, when there are any, the macros.
    /// Both are write-only on the board; everything is checked and encoded
    /// before the first report goes out.
    fn write_keymap(&self, map: &crate::aula_keymap::Keymap) -> Result<()> {
        use crate::aula_keymap::{keymap_pages, macro_blob};
        let pages = keymap_pages(map)?;
        let macros = macro_blob(&map.macros)?;
        // The vendor app's order: the layers, then the macros.
        for (i, page) in pages.iter().enumerate() {
            self.write_keymap_page(i as u8, page)?;
        }
        if !macros.is_empty() {
            self.write_macros(&macros)?;
        }
        Ok(())
    }
}

impl AulaLink for AulaHandle {
    fn read_config(&self) -> Result<Config> {
        AulaHandle::read_config(self)
    }
    fn link_flag(&self) -> u8 {
        LINK_WIRED
    }
    fn write_config(&self, cfg: &Config) -> Result<()> {
        if cfg.bytes()[OFF_LINK] != LINK_WIRED {
            return Err(Error::other("refusing to write a 2.4 GHz settings block over the cable"));
        }
        self.write(CMD_WRITE_CONFIG, 0, cfg.bytes())
    }
    fn write_palette(&self, payload: &[u8; PALETTE_LEN]) -> Result<()> {
        self.write(CMD_PALETTE, 0, payload)
    }
    fn write_key_colours(&self, frame: &[u8; KEY_COLOURS_LEN]) -> Result<()> {
        self.write(CMD_KEY_COLOURS, 0, frame)
    }
    fn write_keymap_page(&self, page: u8, payload: &[u8; crate::aula_keymap::PAGE_LEN]) -> Result<()> {
        self.write(crate::aula_keymap::CMD_KEYMAP, page, payload)
    }
    fn write_macros(&self, blob: &[u8]) -> Result<()> {
        self.write(crate::aula_keymap::CMD_MACROS, 0, blob)
    }
    fn config_settle(&self) -> Duration {
        CONFIG_SETTLE
    }
    fn sent_keys_slot(&self) -> &parking_lot::Mutex<Option<KeyColours>> {
        &self.sent_keys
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
        let req = LightingRequest { effect: 1, brightness: Some(3), speed: Some(1), color: Some([1, 2, 3]), rainbow: false, keys: None };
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
    fn per_key_sets_the_flag_the_effect_and_byte_59_only() {
        let mut b = sample();
        b[59] = 0x21;
        let cfg = Config::parse(&b).unwrap();
        let req = LightingRequest { effect: EFFECT_CUSTOM, brightness: Some(4), keys: Some(KeyColours::new()), ..Default::default() };
        let out = cfg.with_lighting(&req).unwrap();
        let (a, o) = (cfg.bytes(), out.bytes());
        let changed: Vec<usize> = (0..CONFIG_LEN).filter(|&i| a[i] != o[i]).collect();
        assert_eq!(changed, vec![9, 10, 59, 98]);
        assert_eq!((o[9], o[10], o[59], o[98]), (1, 21, 0x47, 4));
        // Back to an ordinary effect clears the flag.
        let back = out.with_lighting(&LightingRequest { effect: 1, ..Default::default() }).unwrap();
        assert_eq!((back.bytes()[9], back.bytes()[10]), (0, 1));
    }

    #[test]
    fn key_colours_go_into_three_126_byte_planes() {
        let keys = KeyColours::from([(0, [0xff, 0, 0]), (7, [0, 0xff, 0]), (89, [1, 2, 3])]);
        let p = key_colours_payload(&keys).unwrap();
        assert_eq!(p.len(), 378);
        assert_eq!(p[0], 0xff);
        assert_eq!(p[KEY_SLOTS + 7], 0xff);
        assert_eq!((p[89], p[KEY_SLOTS + 89], p[2 * KEY_SLOTS + 89]), (1, 2, 3));
        assert_eq!(p.iter().filter(|&&x| x != 0).count(), 5);
        // Gaps in the matrix and the knob are refused.
        for bad in [6u8, 84, 90, 125] {
            assert!(key_colours_payload(&KeyColours::from([(bad, [1, 1, 1])])).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_layout_lists_each_led_once() {
        let leds: Vec<u8> = LAYOUT.iter().flat_map(|r| r.iter()).filter_map(|(_, l, _)| *l).collect();
        let mut sorted = leds.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), leds.len());
        assert_eq!(leds.len(), 80);
        assert!(leds.iter().all(|&l| (l as usize) < KEY_SLOTS));
    }

    /// A keyboard in memory, to check what the shared logic sends.
    struct Fake {
        cfg: parking_lot::Mutex<Config>,
        flag: u8,
        writes: parking_lot::Mutex<Vec<&'static str>>,
        keys: parking_lot::Mutex<Option<KeyColours>>,
    }

    impl AulaLink for Fake {
        fn read_config(&self) -> Result<Config> {
            Ok(self.cfg.lock().clone())
        }
        fn link_flag(&self) -> u8 {
            self.flag
        }
        fn write_config(&self, cfg: &Config) -> Result<()> {
            self.writes.lock().push("config");
            *self.cfg.lock() = cfg.clone();
            Ok(())
        }
        fn write_palette(&self, _: &[u8; PALETTE_LEN]) -> Result<()> {
            self.writes.lock().push("palette");
            Ok(())
        }
        fn write_key_colours(&self, _: &[u8; KEY_COLOURS_LEN]) -> Result<()> {
            self.writes.lock().push("keys");
            Ok(())
        }
        fn write_keymap_page(&self, _: u8, _: &[u8; crate::aula_keymap::PAGE_LEN]) -> Result<()> {
            self.writes.lock().push("keymap");
            Ok(())
        }
        fn write_macros(&self, _: &[u8]) -> Result<()> {
            self.writes.lock().push("macros");
            Ok(())
        }
        fn config_settle(&self) -> Duration {
            Duration::ZERO
        }
        fn sent_keys_slot(&self) -> &parking_lot::Mutex<Option<KeyColours>> {
            &self.keys
        }
    }

    fn fake(block_flag: u8, link: u8) -> Fake {
        let mut b = sample();
        b[OFF_LINK] = block_flag;
        Fake { cfg: Config::parse(&b).unwrap().into(), flag: link, writes: Default::default(), keys: Default::default() }
    }

    #[test]
    fn a_block_naming_the_other_link_is_never_written() {
        // A cable block seen over the radio, and the other way round.
        for (block, link) in [(LINK_WIRED, LINK_RADIO), (LINK_RADIO, LINK_WIRED)] {
            let k = fake(block, link);
            let req = LightingRequest { effect: 2, brightness: Some(3), ..Default::default() };
            assert!(k.set_lighting(&req, &Palette::new()).is_err());
            assert!(k.writes.lock().is_empty());
        }
    }

    #[test]
    fn lighting_over_the_radio_keeps_byte_14() {
        let k = fake(LINK_RADIO, LINK_RADIO);
        let req = LightingRequest { effect: EFFECT_CUSTOM, keys: Some(KeyColours::from([(0, [1, 2, 3])])), ..Default::default() };
        k.set_lighting(&req, &Palette::new()).unwrap();
        assert_eq!(*k.writes.lock(), vec!["config", "keys"]);
        assert_eq!(k.cfg.lock().bytes()[OFF_LINK], LINK_RADIO);
    }

    #[test]
    fn live_frames_interleave_rgb_per_slot() {
        let p = stream_payload(&KeyColours::from([(0, [1, 2, 3]), (89, [4, 5, 6]), (6, [9, 9, 9])]));
        assert_eq!(&p[0..3], &[1, 2, 3]);
        assert_eq!(&p[267..270], &[4, 5, 6]);
        assert_eq!(&p[18..21], &[0, 0, 0], "a matrix gap stays dark");
        let f = frame_report(CMD_STREAM, &p);
        assert_eq!(&f[..8], &[0x06, 0x08, 0x00, 0x00, 0x01, 0x00, 0x7a, 0x01]);
    }

    #[test]
    fn frames_carry_header_and_length() {
        let f = frame(CMD_READ_CONFIG, 0, CONFIG_LEN, &[]);
        assert_eq!(&f[..8], &[0x06, 0x84, 0x00, 0x00, 0x01, 0x00, 0x80, 0x00]);
        assert_eq!(f.len(), REPORT_LEN);
    }
}

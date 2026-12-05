//! JBL Quantum 910 Wireless headset, through its USB dongle (`0ecb:2088`).
//!
//! Not HID++. The dongle's HID interface (5) carries short reports of the form
//! `[report id, value...]`:
//!
//! - **Feature reports** hold the settings. A setting is written to one id and
//!   read back from the id just below it (ANC is written to `0x46` and read
//!   from `0x45`).
//! - **Input reports** are pushed when something changes on the headset (a
//!   button, the dial, the battery).
//!
//! The protocol facts come from community work on the Quantum 810 and 910P,
//! which share this report map: QuantumEngine (sidmax7), jbl-quantum-engine-linux
//! (umarabdullah23) and HeadsetControlLinux (AEVYEN). They are re-implemented
//! here, not copied.
//!
//! The same interface also carries what looks like the firmware-update channel
//! (`0xF0`-`0xFB`, `0x9A`) and an internal command channel (output `0x06`).
//! Writing there could leave the headset or the dongle unusable. So this
//! module has no generic "send a report" call at all: each setting has its own
//! function, writes one known report id, and accepts only the values JBL's own
//! app sends. A unit test checks that list against the forbidden ids.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};

use crate::hidpp::{Error, Result};

pub const VID: u16 = 0x0ecb;
/// The Quantum 910 dongle, in its two USB revisions.
pub const PIDS: [u16; 2] = [0x2088, 0x209c];
/// What the headset's audio output has in its PipeWire node name.
pub const AUDIO_NAME: &str = "JBL_Quantum910";
/// The control interface; 0-4 are the game and chat audio devices.
const INTERFACE: i32 = 5;

/// Feature reports read here, with their payload length (after the id byte),
/// as the dongle's report descriptor declares them.
mod read {
    pub const ANC: (u8, usize) = (0x45, 1);
    pub const BATTERY: (u8, usize) = (0x49, 1);
    pub const LIGHTS: (u8, usize) = (0x4a, 1);
    pub const FIRMWARE: (u8, usize) = (0x51, 12);
    pub const SIDETONE: (u8, usize) = (0x5c, 1);
    pub const SERIAL: (u8, usize) = (0x61, 16);
    pub const DIAL: (u8, usize) = (0x62, 1);
    pub const MIC: (u8, usize) = (0x67, 1);
    pub const LINK: (u8, usize) = (0x68, 1);
    pub const SPATIAL: (u8, usize) = (0x72, 2);
}

/// The only reports this module ever sends.
mod write {
    pub const ANC: u8 = 0x46;
    pub const LIGHTS: u8 = 0x4b;
    pub const SIDETONE: u8 = 0x5d;
    /// An *output* report, not a feature report; `[mode, 0xFF]`.
    pub const SPATIAL: u8 = 0x72;
    /// `[zone, speed, colour count]`.
    pub const LIGHT_ZONE: u8 = 0x4c;
    /// `[zone, index, R, G, B, effect, start segment]`, one per colour.
    pub const LIGHT_COLOUR: u8 = 0x4d;
}

/// Most colours one zone animates through. One community source sends up to
/// ten; another found that more than five leaves the lighting controller
/// stuck until the headset is restarted. Five is safe on both counts.
pub const MAX_COLOURS: usize = 5;
/// An animation cycle is ten segments; each colour starts on one.
const SEGMENTS: usize = 10;
/// JBL's app waits between lighting packets; packets sent faster are dropped.
const PACKET_GAP: Duration = Duration::from_millis(20);
/// After the lights go off, the headset ignores lighting writes for a moment.
const LIGHTS_SETTLE: Duration = Duration::from_millis(150);

/// Firmware update and internal command channels. Never written; listed so a
/// test can prove the write ids above stay clear of them.
#[cfg(test)]
const FORBIDDEN: [u8; 10] = [0x06, 0x9a, 0xf0, 0xf1, 0xf4, 0xf5, 0xf6, 0xfa, 0xfb, 0x07];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anc {
    Off,
    On,
    /// Ambient sound let in through the microphones.
    TalkThru,
}

impl Anc {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Anc::Off),
            1 => Some(Anc::On),
            2 => Some(Anc::TalkThru),
            _ => None,
        }
    }
    fn byte(self) -> u8 {
        match self {
            Anc::Off => 0,
            Anc::On => 1,
            Anc::TalkThru => 2,
        }
    }
}

/// Spatial sound, done on the headset itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Spatial {
    Off,
    /// Surround fixed in front of you.
    Fixed,
    /// Surround that stays put while you turn your head.
    HeadTracking,
}

impl Spatial {
    fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Spatial::Off),
            1 => Some(Spatial::Fixed),
            2 => Some(Spatial::HeadTracking),
            _ => None,
        }
    }
    fn byte(self) -> u8 {
        match self {
            Spatial::Off => 0,
            Spatial::Fixed => 1,
            Spatial::HeadTracking => 2,
        }
    }
}

/// A lighting zone. The left and right cups always mirror each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Zone {
    Logo,
    Ring,
}

impl Zone {
    fn byte(self) -> u8 {
        match self {
            Zone::Logo => 0,
            Zone::Ring => 1,
        }
    }
}

/// The seven effects JBL's app offers, by the numbers it sends.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectInfo {
    pub id: u8,
    pub name: &'static str,
    /// Moves around the ring, so not offered on the logo.
    pub ring_only: bool,
}

pub const EFFECTS: [EffectInfo; 7] = [
    EffectInfo { id: 1, name: "Solid", ring_only: false },
    EffectInfo { id: 0, name: "Breathing", ring_only: false },
    EffectInfo { id: 2, name: "Wave", ring_only: false },
    EffectInfo { id: 3, name: "Glitch", ring_only: false },
    EffectInfo { id: 4, name: "Spin clockwise", ring_only: true },
    EffectInfo { id: 5, name: "Spin counter-clockwise", ring_only: true },
    EffectInfo { id: 6, name: "Rise", ring_only: true },
];
pub const EFFECT_SOLID: u8 = 1;

/// Lighting for one zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneLighting {
    pub effect: u8,
    /// 25 (slow) to 100 (fast), as JBL's app offers it.
    pub speed: u8,
    /// 0-100. The headset has no brightness of its own, so the colours are
    /// dimmed before they are sent; only the solid effect shows it, because
    /// the animations run at full brightness anyway.
    pub brightness: u8,
    /// 1 to [`MAX_COLOURS`] colours the effect moves through.
    pub colours: Vec<[u8; 3]>,
}

/// Both zones. The headset cannot report its lighting, so the app keeps this
/// copy, and sends it again when the headset is switched back on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lighting {
    pub logo: ZoneLighting,
    pub ring: ZoneLighting,
}

impl Default for Lighting {
    /// JBL's own orange, steady.
    fn default() -> Self {
        let zone = ZoneLighting { effect: EFFECT_SOLID, speed: 50, brightness: 100, colours: vec![[255, 106, 0]] };
        Lighting { logo: zone.clone(), ring: zone }
    }
}

impl ZoneLighting {
    fn validate(&self, zone: Zone) -> Result<()> {
        let effect = EFFECTS.iter().find(|e| e.id == self.effect).ok_or_else(|| Error::other("unknown lighting effect"))?;
        if effect.ring_only && zone == Zone::Logo {
            return Err(Error::other(format!("the logo cannot show {}", effect.name)));
        }
        if self.colours.is_empty() || self.colours.len() > MAX_COLOURS {
            return Err(Error::other(format!("a zone takes 1 to {MAX_COLOURS} colours")));
        }
        if !(25..=100).contains(&self.speed) || self.brightness > 100 {
            return Err(Error::other("speed goes from 25 to 100 and brightness up to 100"));
        }
        Ok(())
    }

    /// The reports for this zone: its animation, then one per colour. The
    /// colours share the ten segments of a cycle evenly.
    fn packets(&self, zone: Zone) -> Vec<Vec<u8>> {
        let n = self.colours.len();
        // The headset reads the speed byte as a period: higher runs slower.
        let speed = 125 - self.speed.clamp(25, 100);
        let brightness = if self.effect == EFFECT_SOLID { self.brightness } else { 100 };
        // Dim every channel by the same amount so the hue holds; a gamma
        // curve, because half the power looks nearly as bright as all of it.
        let scale = (brightness as f32 / 100.0).powf(2.2);
        let dim = |c: u8| if brightness >= 100 { c } else { (c as f32 * scale).round() as u8 };
        let mut out = vec![vec![write::LIGHT_ZONE, zone.byte(), speed, n as u8]];
        for (i, [r, g, b]) in self.colours.iter().enumerate() {
            out.push(vec![write::LIGHT_COLOUR, zone.byte(), i as u8, dim(*r), dim(*g), dim(*b), self.effect, (i * SEGMENTS / n) as u8]);
        }
        out
    }
}

/// Everything read from the headset in one go. A field is `None` when the
/// dongle did not answer for it (the headset is off, or out of range).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Whether the dongle reports the headset as linked.
    pub connected: bool,
    /// Percent, in steps of 5.
    pub battery: Option<u8>,
    pub anc: Option<Anc>,
    /// Microphone monitoring, 0 (off) to 3.
    pub sidetone: Option<u8>,
    pub lights: Option<bool>,
    pub spatial: Option<Spatial>,
    /// Boom down and not muted.
    pub mic_active: Option<bool>,
    /// Game/chat balance dial: 0 = all chat, 8 = even, 16 = all game.
    pub dial: Option<u8>,
    /// Version triplets as the dongle lists them, e.g. `["1.2.3", ...]`.
    pub firmware: Vec<String>,
    pub serial: Option<String>,
}

/// A change asked for by the interface. Fields left `None` stay as they are.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub anc: Option<Anc>,
    pub sidetone: Option<u8>,
    pub lights: Option<bool>,
    pub spatial: Option<Spatial>,
}

pub struct JblHandle {
    device: HidDevice,
    pub path: String,
    pub product_id: u16,
    /// The lighting last sent since the headset was switched on; it forgets
    /// it when switched off.
    sent: parking_lot::Mutex<Option<Lighting>>,
}

impl JblHandle {
    pub fn open(api: &HidApi, path: &str, product_id: u16) -> Result<Self> {
        let cpath = std::ffi::CString::new(path)
            .map_err(|_| Error::other("hid path contained a NUL byte"))?;
        Ok(JblHandle {
            device: api.open_path(&cpath)?,
            path: path.to_string(),
            product_id,
            sent: Default::default(),
        })
    }

    /// GET_REPORT for one feature report, payload only.
    ///
    /// The dongle answers a report it does not have with the nearest lower
    /// one, and some ids never answer at all (the kernel then hands back the
    /// previous report). Either way the id byte gives it away, so a reply is
    /// only trusted when it echoes the id asked for.
    fn get(&self, (id, len): (u8, usize)) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; len + 1];
        buf[0] = id;
        let n = self.device.get_feature_report(&mut buf)?;
        if n < len + 1 || buf[0] != id {
            return Err(Error::Malformed);
        }
        Ok(buf[1..=len].to_vec())
    }

    fn get_byte(&self, report: (u8, usize)) -> Option<u8> {
        self.get(report).ok().map(|v| v[0])
    }

    /// Sends a change and waits until the headset reports it.
    ///
    /// The dongle relays settings to the headset over the radio, and now and
    /// then one is dropped on the way with no error on the USB side. So the
    /// change is read back (from `readback`) until it shows, sent once more if
    /// it does not, and reported as an error if the headset still has not
    /// taken it, rather than the page showing a setting that is not there.
    fn send_verified(
        &self,
        send: impl Fn() -> Result<()>,
        readback: (u8, usize),
        want: u8,
    ) -> Result<()> {
        for _ in 0..2 {
            send()?;
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(100));
                if self.get(readback).ok().map(|v| v[0]) == Some(want) {
                    return Ok(());
                }
            }
        }
        Err(Error::other(
            "the headset did not take the change; is it on and in range?",
        ))
    }

    fn set_feature(&self, id: u8, value: u8, readback: (u8, usize)) -> Result<()> {
        self.send_verified(
            || Ok(self.device.send_feature_report(&[id, value])?),
            readback,
            value,
        )
    }

    /// Hex dump of every report [`status`](Self::status) reads, for diagnosis.
    pub fn device_raw(&self) -> Vec<(u8, String)> {
        [
            read::LINK,
            read::BATTERY,
            read::ANC,
            read::SIDETONE,
            read::LIGHTS,
            read::SPATIAL,
            read::MIC,
            read::DIAL,
            read::FIRMWARE,
            read::SERIAL,
        ]
        .into_iter()
        .map(|r| {
            let text = match self.get(r) {
                Ok(v) => v
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(" "),
                Err(e) => format!("({e})"),
            };
            (r.0, text)
        })
        .collect()
    }

    pub fn status(&self) -> Status {
        let link = self.get_byte(read::LINK);
        let firmware = self
            .get(read::FIRMWARE)
            .map(|v| {
                v.chunks(3)
                    .filter(|t| t.iter().any(|b| *b != 0))
                    .map(|t| format!("{}.{}.{}", t[0], t[1], t[2]))
                    .collect()
            })
            .unwrap_or_default();
        let serial = self.get(read::SERIAL).ok().and_then(|v| {
            let s: String = v
                .iter()
                .take_while(|b| **b != 0)
                .map(|b| *b as char)
                .collect();
            let s = s.trim().to_string();
            (!s.is_empty() && s.chars().all(|c| c.is_ascii_graphic())).then_some(s)
        });
        Status {
            connected: link.is_some_and(|b| b != 0),
            battery: self.get_byte(read::BATTERY).filter(|b| *b <= 100),
            anc: self.get_byte(read::ANC).and_then(Anc::from_byte),
            sidetone: self.get_byte(read::SIDETONE).filter(|b| *b <= 3),
            lights: self
                .get_byte(read::LIGHTS)
                .filter(|b| *b <= 1)
                .map(|b| b == 1),
            spatial: self
                .get(read::SPATIAL)
                .ok()
                .and_then(|v| Spatial::from_byte(v[0])),
            mic_active: self.get_byte(read::MIC).filter(|b| *b <= 1).map(|b| b == 1),
            dial: self.get_byte(read::DIAL).filter(|b| *b <= 16),
            firmware,
            serial,
        }
    }

    pub fn set_anc(&self, anc: Anc) -> Result<()> {
        self.set_feature(write::ANC, anc.byte(), read::ANC)
    }

    pub fn set_sidetone(&self, level: u8) -> Result<()> {
        if level > 3 {
            return Err(Error::other("sidetone goes from 0 to 3"));
        }
        self.set_feature(write::SIDETONE, level, read::SIDETONE)
    }

    pub fn set_lights(&self, on: bool) -> Result<()> {
        self.set_feature(write::LIGHTS, on as u8, read::LIGHTS)
    }

    pub fn set_spatial(&self, mode: Spatial) -> Result<()> {
        self.send_verified(
            || {
                self.device
                    .write(&[write::SPATIAL, mode.byte(), 0xff])
                    .map(drop)
                    .map_err(Error::from)
            },
            read::SPATIAL,
            mode.byte(),
        )
    }

    /// Sends both zones' lighting. The headset only takes it while its lights
    /// are off and shows it when they come on, so this switches them off,
    /// waits out the moment in which it ignores writes, sends the frames and
    /// switches them on again, each switch confirmed.
    pub fn set_lighting(&self, lighting: &Lighting) -> Result<()> {
        lighting.logo.validate(Zone::Logo)?;
        lighting.ring.validate(Zone::Ring)?;
        self.set_lights(false)?;
        std::thread::sleep(LIGHTS_SETTLE);
        for packet in lighting.logo.packets(Zone::Logo).into_iter().chain(lighting.ring.packets(Zone::Ring)) {
            self.device.send_feature_report(&packet)?;
            std::thread::sleep(PACKET_GAP);
        }
        self.set_lights(true)?;
        *self.sent.lock() = Some(lighting.clone());
        Ok(())
    }

    /// The lighting the headset shows, if this app sent it since the headset
    /// was last switched on.
    pub fn sent_lighting(&self) -> Option<Lighting> {
        self.sent.lock().clone()
    }

    /// The headset was switched off, and with it its lighting.
    pub fn forget_lighting(&self) {
        *self.sent.lock() = None;
    }

    /// Applies a change, then reads the headset back so the caller sees what
    /// it actually took.
    pub fn apply(&self, change: &Change) -> Result<Status> {
        if let Some(anc) = change.anc {
            self.set_anc(anc)?;
        }
        if let Some(level) = change.sidetone {
            self.set_sidetone(level)?;
        }
        if let Some(on) = change.lights {
            self.set_lights(on)?;
        }
        if let Some(mode) = change.spatial {
            self.set_spatial(mode)?;
        }
        Ok(self.status())
    }
}

/// hidraw paths of every Quantum 910 dongle's control interface.
pub fn enumerate(api: &HidApi) -> Vec<(String, u16)> {
    let mut out: Vec<(String, u16)> = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != VID
            || !PIDS.contains(&info.product_id())
            || info.interface_number() != INTERFACE
        {
            continue;
        }
        let path = info.path().to_string_lossy().into_owned();
        if !out.iter().any(|(p, _)| *p == path) {
            out.push((path, info.product_id()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_stay_clear_of_the_firmware_and_command_channels() {
        for id in [write::ANC, write::LIGHTS, write::SIDETONE, write::SPATIAL, write::LIGHT_ZONE, write::LIGHT_COLOUR] {
            assert!(!FORBIDDEN.contains(&id), "{id:#04x} is forbidden");
        }
    }

    #[test]
    fn each_setting_is_read_from_the_id_below_the_one_written() {
        assert_eq!(read::ANC.0, write::ANC - 1);
        assert_eq!(read::LIGHTS.0, write::LIGHTS - 1);
        assert_eq!(read::SIDETONE.0, write::SIDETONE - 1);
        // Spatial sound is the exception: an output report, read back from
        // the feature report with the same id.
        assert_eq!(read::SPATIAL.0, write::SPATIAL);
    }

    #[test]
    fn lighting_packets_match_the_report_sizes_and_share_the_cycle() {
        let zone = ZoneLighting { effect: 4, speed: 100, brightness: 100, colours: vec![[1, 2, 3], [4, 5, 6], [7, 8, 9], [10, 11, 12], [13, 14, 15]] };
        let p = zone.packets(Zone::Ring);
        // The descriptor declares 3 bytes for 0x4c and 7 for 0x4d, after the id.
        assert_eq!(p[0], vec![0x4c, 1, 25, 5]);
        assert!(p[1..].iter().all(|f| f.len() == 8 && f[0] == 0x4d && f[1] == 1 && f[6] == 4));
        assert_eq!(p[1..].iter().map(|f| f[7]).collect::<Vec<_>>(), vec![0, 2, 4, 6, 8]);
        assert_eq!(&p[3][3..6], &[7, 8, 9]);
    }

    #[test]
    fn lighting_is_checked_before_anything_is_sent() {
        let ok = ZoneLighting { effect: 1, speed: 50, brightness: 100, colours: vec![[255, 0, 0]] };
        assert!(ok.validate(Zone::Logo).is_ok());
        let spin = ZoneLighting { effect: 4, ..ok.clone() };
        assert!(spin.validate(Zone::Logo).is_err(), "spins only run around the ring");
        assert!(spin.validate(Zone::Ring).is_ok());
        let too_many = ZoneLighting { colours: vec![[0, 0, 0]; MAX_COLOURS + 1], ..ok.clone() };
        assert!(too_many.validate(Zone::Ring).is_err());
        assert!(ZoneLighting { colours: vec![], ..ok.clone() }.validate(Zone::Ring).is_err());
        assert!(ZoneLighting { effect: 7, ..ok.clone() }.validate(Zone::Ring).is_err());
        assert!(ZoneLighting { speed: 10, ..ok }.validate(Zone::Ring).is_err());
    }

    #[test]
    fn solid_colours_dim_without_changing_hue_and_animations_do_not() {
        let solid = ZoneLighting { effect: EFFECT_SOLID, speed: 50, brightness: 50, colours: vec![[200, 100, 0]] };
        let f = &solid.packets(Zone::Logo)[1];
        assert!(f[3] < 200 && f[4] < 100 && f[5] == 0);
        assert!((f[3] as f32 / f[4] as f32 - 2.0).abs() < 0.05);
        let wave = ZoneLighting { effect: 2, ..solid };
        assert_eq!(&wave.packets(Zone::Logo)[1][3..6], &[200, 100, 0]);
    }

    #[test]
    fn modes_round_trip_and_unknown_bytes_are_refused() {
        for a in [Anc::Off, Anc::On, Anc::TalkThru] {
            assert_eq!(Anc::from_byte(a.byte()), Some(a));
        }
        for s in [Spatial::Off, Spatial::Fixed, Spatial::HeadTracking] {
            assert_eq!(Spatial::from_byte(s.byte()), Some(s));
        }
        assert_eq!(Anc::from_byte(3), None);
        assert_eq!(Spatial::from_byte(0xff), None);
    }
}

//! Device manager: owns the HID handles, caches what we know about each device
//! and keeps the frontend's view of the world in sync.

use std::collections::{HashMap, HashSet};

use hidapi::HidApi;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::hidpp::features::{self, BatteryState, DpiState, ReportRateState};
use crate::hidpp::registry::{self, DeviceKind};
use crate::profiles::{Assignment, MacroDef};
use crate::remap::{self, Action, Plan};
use crate::aula::{self, AulaHandle};
use crate::jbl::{self, JblHandle};
use crate::wheel::{self, WheelHandle, WheelSettings, WheelState};
use crate::hidpp::{self, DeviceAddress, Error, Handle, ReportKind, Result, RECEIVER_CHILD_INDICES};

/// How the device is attached, which is what the card's status row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Connection {
    Wired,
    Wireless,
    Receiver,
    Bluetooth,
}

/// What a device can actually do — the UI hides tabs it cannot drive.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub dpi: bool,
    pub report_rate: bool,
    pub battery: bool,
    pub lighting: bool,
    pub onboard_memory: bool,
    /// Individually lit keys (0x8081): Freestyle and animations.
    #[serde(default)]
    pub per_key: bool,
    /// Keys the host can disable (0x4522): Game Mode.
    #[serde(default)]
    pub game_mode: bool,
    /// A racing wheel driven through the classic command channel.
    #[serde(default)]
    pub wheel: bool,
    /// G-keys the host can take over (0x8010), as the keyboard counts them.
    /// The Assignments page offers G1..Gn from this when no model table or
    /// G HUB layout knows the keyboard.
    #[serde(default)]
    pub g_keys: u8,
    /// M1-M3 (0x8020): G-key bindings are kept per M-key.
    #[serde(default)]
    pub m_keys: bool,
    /// An AULA keyboard driven through its own protocol (`aula.rs`).
    #[serde(default)]
    pub aula: bool,
    /// A JBL Quantum headset driven through its dongle (`jbl.rs`).
    #[serde(default)]
    pub jbl: bool,
    /// An AULA keyboard reached through its 2.4 GHz receiver (`aula_rx.rs`).
    #[serde(default)]
    pub aula_receiver: bool,
}

/// Static facts about a wheel, for the Steering Wheel page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WheelInfo {
    pub range_min: u16,
    pub range_max: u16,
    pub rpm_leds: u8,
    pub protocol: String,
    /// The userspace force-feedback driver is running for this wheel.
    pub driver_running: bool,
    /// Whether the wheel's own centre calibration (HID++ 0x812c) exists; the
    /// classic wheels get a software offset instead.
    pub hardware_calibration: bool,
}

/// The full per-device payload sent over IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSnapshot {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub vendor_id: u16,
    pub product_id: u16,
    pub serial: Option<String>,
    /// The device's own product ids from `0x0003`. Behind a receiver these are
    /// the only way to identify the model — `product_id` is the dongle's.
    #[serde(default)]
    pub model_ids: Vec<u16>,
    pub connection: Connection,
    pub online: bool,
    pub capabilities: Capabilities,
    pub battery: Option<BatteryState>,
    pub dpi: Option<DpiState>,
    pub report_rate: Option<ReportRateState>,
    pub lighting_zones: u8,
    /// `Some(true)` when the device runs its onboard profile (0x8100), as
    /// last read; `None` for devices without onboard profiles.
    #[serde(default)]
    pub onboard_mode: Option<bool>,
    /// Firmware entities from `0x0003`, read once at discovery.
    #[serde(default)]
    pub firmware: Vec<features::FirmwareInfo>,
    #[serde(default)]
    pub wheel: Option<WheelInfo>,
    /// AULA keyboards: the lighting last read from the board.
    #[serde(default)]
    pub aula_lighting: Option<aula::Lighting>,
    /// JBL headsets: what the headset last reported.
    #[serde(default)]
    pub jbl_status: Option<jbl::Status>,
    pub protocol_version: String,
    /// Set when this entry is synthesised rather than backed by real hardware.
    pub demo: bool,
    /// Last error seen while talking to the device, surfaced as a card badge.
    pub last_error: Option<String>,
}

impl DeviceSnapshot {
    fn placeholder(address: &DeviceAddress, name: String, kind: DeviceKind) -> Self {
        DeviceSnapshot {
            id: address.id(),
            name,
            kind,
            vendor_id: address.vendor_id,
            product_id: address.product_id,
            serial: None,
            model_ids: Vec::new(),
            connection: Connection::Wired,
            online: false,
            capabilities: Capabilities::default(),
            battery: None,
            dpi: None,
            report_rate: None,
            lighting_zones: 0,
            onboard_mode: None,
            firmware: Vec::new(),
            wheel: None,
            aula_lighting: None,
            jbl_status: None,
            protocol_version: String::new(),
            demo: false,
            last_error: None,
        }
    }

    /// A classic wheel, which has no HID++ address to derive an id from.
    fn wheel_placeholder(handle: &WheelHandle, hid_product: Option<String>) -> Self {
        let mut snap = DeviceSnapshot::placeholder(
            &DeviceAddress {
                path: handle.path.clone(),
                vendor_id: crate::hidpp::LOGITECH_VID,
                product_id: handle.model.product_id,
                device_index: hidpp::DEVICE_INDEX_WIRED,
                port: None,
            },
            hid_product.unwrap_or_else(|| handle.model.name.to_string()),
            DeviceKind::Wheel,
        );
        snap.id = handle.id();
        snap.name = handle.model.name.to_string();
        snap.serial = handle.serial.clone();
        snap.model_ids = vec![handle.model.product_id];
        snap.online = true;
        snap.capabilities.wheel = true;
        snap.protocol_version = "classic".into();
        snap.wheel = Some(WheelInfo {
            range_min: handle.model.range.0,
            range_max: handle.model.range.1,
            rpm_leds: handle.model.rpm_leds,
            protocol: format!("{:?}", handle.model.protocol),
            driver_running: handle.bridge_running(),
            hardware_calibration: false,
        });
        snap
    }
}

/// What `apply_assignments` managed to do for a device.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentReport {
    /// Buttons are being handled by OpenGHub while it runs.
    pub software: bool,
    /// The onboard profile's button table was written too.
    pub onboard: bool,
}

/// A button edge on a device the pump is watching. `action` is `None` for
/// buttons without an assignment; scripts still hear about those.
/// One on-board memory slot (G HUB's ON-BOARD MEMORY SLOTS).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardSlot {
    pub index: u8,
    pub sector: u16,
    /// Can be cycled to and used.
    pub enabled: bool,
    /// The slot the device is running now.
    pub active: bool,
}

/// `ButtonEvent::button` of a keyboard's MR key.
pub const MR_BUTTON: u8 = 0xfe;

#[derive(Debug, Clone)]
pub struct ButtonEvent {
    pub device_id: String,
    pub button: u8,
    pub pressed: bool,
    pub action: Option<Action>,
    /// From a racing wheel (G HUB numbering) rather than a mouse; scripts
    /// only hear about mouse buttons.
    pub wheel: bool,
}

/// Why the device list came back empty. The dashboard renders a different
/// message for each, because "no Logitech hardware" and "hardware is there but
/// this user cannot open it" need completely different fixes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EmptyReason {
    /// Nothing Logitech on the bus at all.
    NoHardware,
    /// HID++ endpoints were found but none could be opened — almost always the
    /// hidraw nodes being root-only.
    PermissionDenied { devices: Vec<String> },
    /// Endpoints opened but did not answer a HID++ ping (asleep, or not HID++).
    NoResponse,
    /// hidapi itself would not start.
    HidUnavailable { message: String },
}

/// Owns everything HID-related. Every command goes through a single lock, which
/// serialises access to the hidraw nodes — HID++ is strictly request/response so
/// concurrent writes to one device would interleave replies.
pub struct DeviceManager {
    inner: Mutex<Inner>,
}

struct Inner {
    api: Option<HidApi>,
    handles: HashMap<String, Handle>,
    /// Classic wheels, keyed like `snapshots`.
    wheels: HashMap<String, WheelHandle>,
    /// AULA keyboards, which speak their own protocol rather than HID++.
    aula: HashMap<String, AulaHandle>,
    /// JBL headset dongles, also outside HID++.
    jbl: HashMap<String, JblHandle>,
    /// AULA 2.4 GHz receivers.
    aula_rx: HashMap<String, crate::aula_rx::RxHandle>,
    /// A receiver whose keyboard did not answer (asleep): scan again.
    aula_rx_waiting: bool,
    /// Software-mode assignment plans per device, plus the `0x8110` feature
    /// index for the mice that report through the spy.
    plans: HashMap<String, Plan>,
    spy_index: HashMap<String, u8>,
    /// Keyboards whose G-keys report through `0x8010` in software mode, with
    /// that feature's index. Needed in host mode, which RGB on a G915 is:
    /// there the keys do nothing unless the host acts on them.
    gkey_index: HashMap<String, u8>,
    /// Per keyboard: the 0x8020 index, the G-key count, the current M-state
    /// (1-3) and the bindings to rebuild its plan from when M1-M3 is pressed.
    mkeys: HashMap<String, MKeys>,
    /// Fingerprint of what was last written to each device's onboard button
    /// table, so profile switches and restarts do not rewrite flash needlessly.
    onboard_written: HashMap<String, u64>,
    snapshots: HashMap<String, DeviceSnapshot>,
    /// Devices reached through a new connection since the last
    /// [`DeviceManager::take_reopened`]. They may have lost power in between,
    /// so everything the app set on them has to be sent again, even when the
    /// list never showed them as gone.
    reopened: HashSet<String>,
    /// A HID++ device was found but stopped answering halfway through being
    /// identified: scan again.
    hidpp_waiting: bool,
    /// Address id (`046d:c547:1@3-6`) → the device's own id. A device keeps
    /// one id however it is connected, so its profile follows it from cable
    /// to receiver the way G HUB's does.
    aliases: HashMap<String, String>,
    order: Vec<String>,
    /// True when we are showing synthetic devices because no real ones were found.
    demo: bool,
    /// The demo list is only a stand-in because the scan found nothing — say
    /// the app started at login before the receiver or a sleeping mouse
    /// answered. Unlike demo mode chosen in Settings, rescans keep looking
    /// for real hardware and drop the demo list as soon as it shows up.
    auto_demo: bool,
    init_error: Option<String>,
    empty_reason: Option<EmptyReason>,
}

impl Default for DeviceManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceManager {
    pub fn new() -> Self {
        let (api, init_error) = match HidApi::new() {
            Ok(api) => (Some(api), None),
            Err(e) => {
                log::error!("could not initialise hidapi: {e}");
                (None, Some(e.to_string()))
            }
        };
        DeviceManager {
            inner: Mutex::new(Inner {
                api,
                handles: HashMap::new(),
                wheels: HashMap::new(),
                aula: HashMap::new(),
                jbl: HashMap::new(),
                aula_rx: HashMap::new(),
                aula_rx_waiting: false,
                plans: HashMap::new(),
                spy_index: HashMap::new(),
                onboard_written: HashMap::new(),
                snapshots: HashMap::new(),
                reopened: HashSet::new(),
                hidpp_waiting: false,
                aliases: HashMap::new(),
                gkey_index: HashMap::new(),
                mkeys: HashMap::new(),
                order: Vec::new(),
                demo: false,
                auto_demo: false,
                empty_reason: init_error
                    .clone()
                    .map(|message| EmptyReason::HidUnavailable { message }),
                init_error,
            }),
        }
    }

    /// True when the list currently shown is synthetic.
    pub fn is_demo(&self) -> bool {
        self.inner.lock().demo
    }

    pub fn init_error(&self) -> Option<String> {
        self.inner.lock().init_error.clone()
    }

    /// Why the last scan found nothing, if it found nothing.
    pub fn empty_reason(&self) -> Option<EmptyReason> {
        self.inner.lock().empty_reason.clone()
    }

    /// Rescans the bus, opens anything new and drops anything that went away.
    pub fn refresh(&self) -> Vec<DeviceSnapshot> {
        let mut inner = self.inner.lock();
        inner.refresh();
        inner.ordered_snapshots()
    }

    /// Cached view — cheap, used by polling callers that do not want a rescan.
    pub fn snapshots(&self) -> Vec<DeviceSnapshot> {
        let inner = self.inner.lock();
        if inner.snapshots.is_empty() {
            drop(inner);
            return self.refresh();
        }
        inner.ordered_snapshots()
    }

    pub fn snapshot(&self, id: &str) -> Option<DeviceSnapshot> {
        self.inner.lock().snapshots.get(id).cloned()
    }

    /// Re-reads the live state (battery, DPI, rate) of one device.
    pub fn refresh_device(&self, id: &str) -> Result<DeviceSnapshot> {
        let mut inner = self.inner.lock();
        inner.refresh_one(id)
    }

    /// Ids of real devices we know about, online now.
    pub fn online_ids(&self) -> Vec<String> {
        let inner = self.inner.lock();
        inner.snapshots.values().filter(|s| s.online && !s.demo).map(|s| s.id.clone()).collect()
    }

    /// Whether a rescan could find something the cached list is missing: we
    /// are on the stand-in demo list, or a known device went offline (asleep,
    /// switched off, out of range). Not for a headset switched off while its
    /// dongle is open: `poll_jbl` sees it come back, and scanning until then
    /// would talk to every other device all along.
    pub fn needs_rescan(&self) -> bool {
        let inner = self.inner.lock();
        inner.auto_demo
            || inner.aula_rx_waiting
            || inner.hidpp_waiting
            || inner.snapshots.values().any(|s| !s.demo && !s.online && !inner.jbl.contains_key(&s.id))
    }

    /// Devices whose receiver reported that they re-linked (woke up) since the
    /// last call. Only reads what is already pending; sends nothing.
    pub fn take_reconnected(&self) -> Vec<String> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return Vec::new();
        }
        inner
            .handles
            .iter_mut()
            .filter_map(|(id, h)| h.take_reconnected().then(|| id.clone()))
            .collect()
    }

    /// Devices reached through a new connection since the last call.
    pub fn take_reopened(&self) -> Vec<String> {
        std::mem::take(&mut self.inner.lock().reopened).into_iter().collect()
    }

    /// Closes the handles opened on hidraw nodes that are gone or were
    /// re-created, so the next scan opens the devices again.
    pub fn forget_paths(&self, paths: &[String]) {
        let mut inner = self.inner.lock();
        inner.handles.retain(|_, h| !paths.contains(&h.address.path));
        inner.aula.retain(|_, h| !paths.contains(&h.path));
        inner.aula_rx.retain(|_, h| !paths.contains(&h.path));
        inner.jbl.retain(|_, h| !paths.contains(&h.path));
    }

    /// Puts the sensor on `target` and reads it back. The device is asked for
    /// its mode and DPI first, since both can change behind the app's back: a
    /// mouse that lost power runs its on-board profile again, whatever the
    /// cached snapshot says. Only for devices the app drives itself, not ones
    /// the user put in on-board memory mode.
    pub fn sync_dpi(&self, id: &str, target: u16) -> DpiSync {
        let mut inner = self.inner.lock();
        if inner.demo {
            return DpiSync::InPlace;
        }
        let sensor = inner.snapshots.get(id).and_then(|s| s.dpi.as_ref()).map(|d| d.sensor).unwrap_or(0);
        let mut reached = false;
        let result = inner.with_handle(id, |h| {
            let reverted = features::take_host_mode(h)?;
            let before = features::read_dpi(h, sensor)?;
            reached = true;
            let wanted = features::snap_dpi(&before, target);
            if before.current == wanted {
                return Ok((before.current, reverted, before));
            }
            features::write_dpi(h, sensor, wanted)?;
            let after = features::read_dpi(h, sensor)?;
            if after.current != wanted {
                return Err(Error::other(format!("the sensor stayed at {} DPI", after.current)));
            }
            Ok((before.current, reverted, after))
        });
        match result {
            Ok((from, reverted, dpi)) => {
                let to = dpi.current;
                if let Some(snap) = inner.snapshots.get_mut(id) {
                    snap.dpi = Some(dpi);
                    if snap.onboard_mode.is_some() {
                        snap.onboard_mode = Some(false);
                    }
                    snap.last_error = None;
                }
                if from == to && !reverted {
                    DpiSync::InPlace
                } else {
                    DpiSync::Applied { from, to, reverted }
                }
            }
            Err(e) if !reached || connection_lost(&e) || matches!(e, Error::Timeout) => {
                // Asleep: show it offline, so scans look for it until it is back.
                if matches!(e, Error::Timeout) {
                    if let Some(snap) = inner.snapshots.get_mut(id) {
                        snap.online = false;
                    }
                }
                DpiSync::Unreachable(e)
            }
            Err(e) => DpiSync::Refused(e),
        }
    }

    /// Takes back a device that fell into its on-board profile although the
    /// app drives it. True when it had.
    pub fn take_host_mode(&self, id: &str) -> Result<bool> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(false);
        }
        let reverted = inner.with_handle(id, features::take_host_mode)?;
        if let Some(snap) = inner.snapshots.get_mut(id).filter(|s| s.onboard_mode.is_some()) {
            snap.onboard_mode = Some(false);
        }
        Ok(reverted)
    }

    /// Reads the sensor's current DPI from the device (not the cache).
    pub fn read_current_dpi(&self, id: &str) -> Result<u16> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return inner.snapshots.get(id).and_then(|s| s.dpi.as_ref()).map(|d| d.current).ok_or(Error::NotConnected);
        }
        let sensor = inner.snapshots.get(id).and_then(|s| s.dpi.as_ref()).map(|d| d.sensor).unwrap_or(0);
        let current = inner.with_handle(id, |h| features::read_dpi(h, sensor))?;
        let value = current.current;
        if let Some(snap) = inner.snapshots.get_mut(id) {
            snap.dpi = Some(current);
        }
        Ok(value)
    }

    /// Runs `f` against an open handle, marking the device offline if it vanished.
    pub fn with_handle<T>(&self, id: &str, f: impl FnOnce(&mut Handle) -> Result<T>) -> Result<T> {
        let mut inner = self.inner.lock();
        inner.with_handle(id, f)
    }

    /// Cached readings only. Checking for alerts must not wake a sleeping device.
    pub fn wireless_batteries(&self) -> Vec<(String, String, BatteryState)> {
        let inner = self.inner.lock();
        inner.snapshots.values()
            .filter(|s| s.online && !s.demo && s.connection != Connection::Wired)
            .filter_map(|s| Some((s.id.clone(), s.name.clone(), s.battery.clone()?)))
            .collect()
    }

    /// Reads battery for every device that reports one. Used by the background poller.
    pub fn poll_batteries(&self) -> Vec<(String, BatteryState)> {
        let mut inner = self.inner.lock();
        let ids: Vec<String> = inner
            .snapshots
            .values()
            .filter(|s| s.capabilities.battery && s.online)
            .map(|s| s.id.clone())
            .collect();

        let mut out = Vec::new();
        for id in ids {
            if inner.demo {
                if let Some(state) = inner.demo_battery(&id) {
                    out.push((id, state));
                }
                continue;
            }
            match inner.with_handle(&id, features::read_battery) {
                Ok(state) => {
                    if let Some(snap) = inner.snapshots.get_mut(&id) {
                        snap.battery = Some(state.clone());
                        snap.last_error = None;
                    }
                    out.push((id, state));
                }
                Err(Error::NotConnected) | Err(Error::Timeout) => {
                    // Wireless devices sleep; not an error worth surfacing.
                    if let Some(snap) = inner.snapshots.get_mut(&id) {
                        snap.online = false;
                    }
                }
                Err(e) => log::debug!("battery poll failed for {id}: {e}"),
            }
        }
        out
    }

    pub fn set_demo(&self, on: bool) -> Vec<DeviceSnapshot> {
        let mut inner = self.inner.lock();
        inner.demo = on;
        inner.auto_demo = false;
        if on {
            inner.load_demo();
        } else {
            inner.snapshots.clear();
            inner.order.clear();
            inner.refresh();
        }
        inner.ordered_snapshots()
    }

    /// Applies a DPI change, updating the cached snapshot on success.
    // -- onboard memory mode ----------------------------------------------------

    /// Runs `f` against the device's enabled onboard profile sector.
    fn with_onboard_profile<T>(
        &self,
        inner: &mut Inner,
        id: &str,
        f: impl FnOnce(&mut Handle, u16, u16, &crate::hidpp::onboard::OnboardInfo) -> Result<T>,
    ) -> Result<T> {
        use crate::hidpp::onboard;
        let product_id = inner.snapshots.get(id).map(|s| s.product_id).unwrap_or(0);
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let size = info.sector_size as usize;
            let directory = onboard::parse_directory(&onboard::read_sector(h, 0, size, true)?);
            let profile = directory
                .iter()
                .position(|e| e.enabled)
                .ok_or_else(|| Error::other("the device has no enabled onboard profile"))?;
            let sector = directory[profile].sector;
            let macro_sector = onboard::macro_sector_for(&info, profile);
            let backup = onboard::backup(h, id, product_id)?;
            write_backup(&backup)?;
            f(h, sector, macro_sector, &info)
        })
    }

    /// Switches a device between running its onboard profile and being
    /// host-driven. Going onboard hands the buttons back to the device
    /// (identity remap, spy off); the onboard table written by
    /// `apply_assignments` then takes over.
    pub fn set_onboard_mode(&self, id: &str, on: bool) -> Result<bool> {
        let mut inner = self.inner.lock();
        if inner.demo {
            if let Some(s) = inner.snapshots.get_mut(id) {
                s.onboard_mode = Some(on);
            }
            return Ok(on);
        }
        inner.with_handle(id, |h| {
            if !h.supports(features::onboard::ID) {
                return Err(Error::other("this device has no onboard profiles"));
            }
            if on && h.supports(features::button_spy::ID) {
                let mut table = [0u8; 16];
                for (i, v) in table.iter_mut().enumerate() {
                    *v = i as u8 + 1;
                }
                let _ = features::set_spy(h, false);
                let _ = features::write_remapping(h, &table);
            }
            features::write_onboard_mode(h, if on { features::onboard::MODE_ONBOARD } else { features::onboard::MODE_HOST })
        })?;
        if on {
            inner.plans.remove(id);
        }
        if let Some(s) = inner.snapshots.get_mut(id) {
            s.onboard_mode = Some(on);
        }
        Ok(on)
    }

    /// Writes lighting into the onboard profile ("effects on device") and
    /// reloads the profile so it shows at once.
    pub fn write_onboard_lighting(&self, id: &str, zones: &[(u8, [u8; 3], features::LightEffect)]) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        let effects: Vec<(u8, u8, [u8; 10])> = zones
            .iter()
            .map(|(z, rgb, fx)| {
                let (id, union) = fx.encode(*rgb);
                (*z, id, union)
            })
            .collect();
        self.with_onboard_profile(&mut inner, id, |h, sector, _, info| onboard::write_leds(h, sector, &effects, info))?;
        inner.with_handle(id, reload_onboard_profile)
    }

    /// Writes the inactivity timeouts (minutes) into the onboard profile.
    pub fn write_onboard_power(&self, id: &str, inactivity_lighting_min: u16, auto_sleep_min: u16) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        let secs = |m: u16| if m == 0 { 0xffffu16 } else { (m as u32 * 60).min(0xfffe) as u16 };
        self.with_onboard_profile(&mut inner, id, |h, sector, _, info| {
            onboard::write_power(h, sector, Some(secs(inactivity_lighting_min)), Some(secs(auto_sleep_min)), info)
        })?;
        inner.with_handle(id, reload_onboard_profile)
    }

    /// Writes the DPI ladder and report rate into the onboard profile.
    pub fn write_onboard_dpi(
        &self,
        id: &str,
        stages: &[u16],
        active: usize,
        shift: Option<usize>,
        rate_hz: Option<u32>,
    ) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        let default = active.min(4) as u8;
        let shift = shift.unwrap_or(active).min(4) as u8;
        self.with_onboard_profile(&mut inner, id, |h, sector, _, info| {
            onboard::write_dpi_table(h, sector, stages, default, shift, rate_hz, info)
        })?;
        inner.with_handle(id, reload_onboard_profile)?;
        // Never return a cached DPI as confirmation of an on-board write.
        let state = inner.with_handle(id, |h| features::read_dpi(h, 0))?;
        if let Some(snap) = inner.snapshots.get_mut(id) {
            snap.dpi = Some(state);
        }
        Ok(())
    }

    // -- assignments ----------------------------------------------------------

    /// Applies a profile's button assignments to a device: the software-mode
    /// plan (spy + remapping, or the wheel's button mask) and, where the
    /// device has onboard profiles, the onboard button table too.
    /// `watch_all` keeps the spy on even without assignments, so a running
    /// Lua script sees every button.
    pub fn apply_assignments(
        &self,
        id: &str,
        assignments: &[Assignment],
        macros: &[MacroDef],
        watch_all: bool,
    ) -> Result<AssignmentReport> {
        let mut inner = self.inner.lock();
        let mut report = AssignmentReport::default();
        let all_assignments = assignments;
        // M2/M3 bindings only exist in software; the plan and the onboard
        // table below see the M1 set.
        let m1: Vec<Assignment> = assignments.iter().filter(|a| remap::m_state(&a.control) == 1).cloned().collect();
        let assignments = &m1[..];
        if inner.demo {
            return Ok(report);
        }

        if inner.wheels.contains_key(id) {
            let plan = Plan::build(assignments, macros, crate::wheel::GHUB_BUTTON_COUNT);
            report.software = !plan.actions.is_empty();
            inner.plans.insert(id.to_string(), plan);
            return Ok(report);
        }

        let (spy, onboard, spy_idx) = inner.with_handle(id, |h| {
            let spy = h.supports(features::button_spy::ID);
            let onboard = h.supports(features::onboard::ID);
            let idx = if spy { h.feature_index(features::button_spy::ID).ok() } else { None };
            Ok((spy, onboard, idx))
        })?;

        // G-keys (G915, G815): divert them to the host and act on them here,
        // with F1..Fn for any key nothing is assigned to — what they type
        // on their own.
        let state = inner.mkeys.get(id).map(|m| m.state).unwrap_or(1);
        let gkeys = inner.with_handle(id, |h| {
            if !h.supports(features::gkeys::ID) {
                return Ok(None);
            }
            let idx = h.feature_index(features::gkeys::ID)?;
            let count = h.call(idx, features::gkeys::FN_GET_COUNT, &[], ReportKind::Long)?.param(0);
            h.call(idx, features::gkeys::FN_SOFTWARE_CONTROL, &[0x01], ReportKind::Long)?;
            let midx = h.feature_index(features::mkeys::ID).ok();
            if let Some(m) = midx {
                let _ = h.call(m, features::mkeys::FN_SET_LEDS, &[1 << (state - 1)], ReportKind::Long);
            }
            let mr = h.feature_index(features::mr::ID).ok();
            Ok(Some((idx, count, midx, mr)))
        });
        match gkeys {
            Ok(Some((idx, count, midx, mr))) => {
                report.software = true;
                inner.gkey_index.insert(id.to_string(), idx);
                inner.plans.insert(id.to_string(), remap::gkey_plan(all_assignments, macros, count, state));
                inner.mkeys.insert(
                    id.to_string(),
                    MKeys { index: midx, mr, count, state, assignments: all_assignments.to_vec(), macros: macros.to_vec() },
                );
            }
            Ok(None) => {}
            Err(e) => log::warn!("{id}: G-keys not taken over: {e}"),
        }

        let onboard_chosen = inner.snapshots.get(id).and_then(|s| s.onboard_mode).unwrap_or(false);
        if spy && !onboard_chosen {
            let count = inner.with_handle(id, features::spy_button_count)?;
            let plan = Plan::build(assignments, macros, count);
            let table = plan.remapping;
            let needs_spy = plan.needs_spy() || watch_all;
            inner.with_handle(id, |h| {
                features::write_remapping(h, &table)?;
                features::set_spy(h, needs_spy)?;
                // Software mode means host mode: otherwise the onboard table
                // would fire alongside the spy and act twice.
                if needs_spy && onboard && !matches!(features::read_onboard_mode(h), Ok(features::onboard::MODE_HOST)) {
                    features::write_onboard_mode(h, features::onboard::MODE_HOST)?;
                }
                Ok(())
            })?;
            report.software = needs_spy;
            if let Some(i) = spy_idx {
                inner.spy_index.insert(id.to_string(), i);
            }
            inner.plans.insert(id.to_string(), plan);
        }

        // Flash is written only when the table actually changed.
        let fingerprint = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            serde_json::to_string(assignments).unwrap_or_default().hash(&mut h);
            serde_json::to_string(macros).unwrap_or_default().hash(&mut h);
            h.finish()
        };
        // Every id the device goes by, for its factory table (see below).
        let ids: Vec<u16> = inner
            .snapshots
            .get(id)
            .map(|s| s.model_ids.iter().copied().chain([s.product_id]).collect())
            .unwrap_or_default();
        // With nothing assigned the table goes back to the factory one, so a
        // binding removed in OpenGHub leaves the device too. Without a backup
        // to take that table from, nothing is written. (Unchanged sectors are
        // never rewritten, so this costs no flash.)
        let no_factory = assignments.is_empty() && factory_buttons(&ids, 1).is_empty();
        if onboard && (no_factory || inner.onboard_written.get(id) == Some(&fingerprint)) {
            report.onboard = true;
        } else if onboard {
            use crate::hidpp::onboard;
            let product_id = inner.snapshots.get(id).map(|s| s.product_id).unwrap_or(0);
            let is_mouse = inner.snapshots.get(id).map(|s| s.kind == DeviceKind::Mouse).unwrap_or(false);
            let result = inner.with_handle(id, |h| {
                let info = onboard::read_info(h)?;
                let size = info.sector_size as usize;
                let directory = onboard::parse_directory(&onboard::read_sector(h, 0, size, true)?);
                let profile = directory
                    .iter()
                    .position(|e| e.enabled)
                    .ok_or_else(|| Error::other("the device has no enabled onboard profile"))?;
                let sector = directory[profile].sector;
                let macro_sector = onboard::macro_sector_for(&info, profile);

                // Backup before touching flash, every time.
                let backup = onboard::backup(h, id, product_id)?;
                write_backup(&backup)?;

                // The whole table is written every time: assigned buttons get
                // their descriptor, every other button its factory default.
                // Writing only the assigned ones let stale bindings pile up
                // across profiles (a left click pointing at a dead macro).
                let count = info.button_count as usize;
                let factory = factory_buttons(&ids, count);
                let mut buttons: Vec<(u8, bool, onboard::Button)> = Vec::new();
                let mut macro_assignments: Vec<onboard::MacroAssignment> = Vec::new();
                let mut covered = vec![false; count];
                let mut covered_shift = vec![false; count];
                for a in assignments {
                    let shifted = a.control.contains(":gshift");
                    let Some(index) = remap::button_index(&a.control) else { continue };
                    let Some(action) = remap::action_for(a, macros) else { continue };
                    if (index as usize) >= count {
                        continue;
                    }
                    let done = if shifted { &mut covered_shift } else { &mut covered };
                    match action {
                        Action::Macro(steps) => {
                            macro_assignments.push(onboard::MacroAssignment { button: index, steps, shifted });
                            done[index as usize] = true;
                        }
                        other => {
                            if let Some(b) = other.onboard_button(None) {
                                buttons.push((index, shifted, b));
                                done[index as usize] = true;
                            }
                        }
                    }
                }
                for (i, done) in covered.iter().enumerate() {
                    if !done {
                        if let Some(b) = factory.get(i) {
                            buttons.push((i as u8, false, *b));
                        }
                    }
                }
                // The G-Shift layer defaults to "unassigned", as the factory table has it.
                for (i, done) in covered_shift.iter().enumerate() {
                    if !done {
                        buttons.push((i as u8, true, onboard::Button::Disabled));
                    }
                }
                // Same guard as the software plan: something must be the left
                // click. Mice only — on a keyboard button 0 is G1, not a click.
                let has_primary = buttons.iter().any(|(_, sh, b)| !sh && matches!(b, onboard::Button::Mouse { mask: 1 }));
                if is_mouse && !has_primary && count > 0 {
                    buttons.retain(|(i, sh, _)| *sh || *i != 0);
                    macro_assignments.retain(|m| m.shifted || m.button != 0);
                    buttons.push((0, false, onboard::Button::Mouse { mask: 1 }));
                }
                onboard::apply_buttons(h, sector, macro_sector, &buttons, &macro_assignments, &info)
            });
            match result {
                Ok(()) => {
                    report.onboard = true;
                    inner.onboard_written.insert(id.to_string(), fingerprint);
                }
                Err(e) => log::warn!("{id}: onboard button table not written: {e}"),
            }
        }
        Ok(report)
    }

    /// Button edges since the last call, with the action each one maps to.
    /// Cheap when nothing is pressed; meant for a fast polling thread.
    pub fn pump_button_events(&self) -> Vec<ButtonEvent> {
        let mut inner = self.inner.lock();
        let mut out = Vec::new();
        let ids: Vec<String> = inner.plans.keys().cloned().collect();
        for id in ids {
            let mask = if let Some(w) = inner.wheels.get(&id) {
                if !w.bridge_running() {
                    w.poll();
                }
                Some(crate::wheel::ghub_mask(&w.state.lock()))
            } else if let Some(gidx) = inner.gkey_index.get(&id).copied() {
                let events = match inner.handles.get_mut(&id) {
                    Some(h) => h.poll_events(),
                    None => continue,
                };
                // M1-M3 switch the G-key bindings, as in G HUB, and light
                // their own LED.
                let mut new_state = None;
                if let Some(mk) = inner.mkeys.get(&id) {
                    // MR goes to the recorder in lib.rs as its own button.
                    for ev in events.iter().filter(|ev| Some(ev.feature_index) == mk.mr && ev.function_id() == 0) {
                        out.push(ButtonEvent {
                            device_id: id.clone(),
                            button: MR_BUTTON,
                            pressed: ev.param(0) & 1 != 0,
                            action: Some(Action::MacroRecord),
                            wheel: false,
                        });
                    }
                    for ev in &events {
                        if Some(ev.feature_index) == mk.index && ev.function_id() == 0 && ev.param(0) & 0x07 != 0 {
                            new_state = Some(ev.param(0).trailing_zeros() as u8 + 1);
                        }
                    }
                }
                if let Some(state) = new_state {
                    if let Some(mk) = inner.mkeys.get_mut(&id) {
                        mk.state = state;
                        let plan = remap::gkey_plan(&mk.assignments, &mk.macros, mk.count, state);
                        let midx = mk.index;
                        inner.plans.insert(id.clone(), plan);
                        if let Some(m) = midx {
                            let _ = inner.with_handle(&id, |h| {
                                h.call(m, features::mkeys::FN_SET_LEDS, &[1 << (state - 1)], ReportKind::Long).map(|_| ())
                            });
                        }
                        log::info!("{id}: M{state}");
                    }
                }
                let plan = inner.plans.get_mut(&id).expect("plan");
                for ev in events {
                    // `[mask_lo, mask_hi]`, bit 0 = G1.
                    if ev.feature_index != gidx || ev.function_id() != 0 {
                        continue;
                    }
                    let mask = u16::from_le_bytes([ev.param(0), ev.param(1)]) as u32;
                    for (button, pressed) in plan.transitions(mask) {
                        let action = plan.resolve(button, pressed);
                        out.push(ButtonEvent { device_id: id.clone(), button, pressed, action, wheel: false });
                    }
                }
                None
            } else if let Some(spy) = inner.spy_index.get(&id).copied() {
                let events = match inner.handles.get_mut(&id) {
                    Some(h) => h.poll_events(),
                    None => continue,
                };
                // Several reports may have queued; replay every edge in order.
                let mut swap: Option<[u8; 16]> = None;
                {
                    let plan = inner.plans.get_mut(&id).expect("plan");
                    for ev in events {
                        if let Some(mask) = features::spy_event_mask(&ev, spy).map(u32::from) {
                            for (button, pressed) in plan.transitions(mask) {
                                let action = plan.resolve(button, pressed);
                                if action == Some(Action::GShift) {
                                    plan.shift_held = pressed;
                                    swap = Some(if pressed { plan.shift_remapping } else { plan.remapping });
                                    continue;
                                }
                                out.push(ButtonEvent { device_id: id.clone(), button, pressed, action, wheel: false });
                            }
                        }
                    }
                }
                // G-Shift held: the device loads the layer's table so its own
                // HID actions follow the layer too.
                if let Some(table) = swap {
                    if let Err(e) = inner.with_handle(&id, |h| features::write_remapping(h, &table)) {
                        log::debug!("gshift table swap failed: {e}");
                    }
                }
                None
            } else {
                None
            };
            if let Some(mask) = mask {
                let plan = inner.plans.get_mut(&id).expect("plan");
                for (button, pressed) in plan.transitions(mask) {
                    let action = plan.resolve(button, pressed);
                    if action == Some(Action::GShift) {
                        plan.shift_held = pressed;
                        continue;
                    }
                    out.push(ButtonEvent { device_id: id.clone(), button, pressed, action, wheel: true });
                }
            }
        }
        out
    }

    /// Hands the device back to itself: identity remapping, spy off, onboard
    /// mode — so buttons keep working when OpenGHub is not running.
    pub fn release_devices(&self) {
        let mut inner = self.inner.lock();
        let ids: Vec<String> = inner.handles.keys().cloned().collect();
        for id in ids {
            let _ = inner.with_handle(&id, |h| {
                if h.supports(features::button_spy::ID) {
                    let mut table = [0u8; 16];
                    for (i, v) in table.iter_mut().enumerate() {
                        *v = i as u8 + 1;
                    }
                    let _ = features::set_spy(h, false);
                    let _ = features::write_remapping(h, &table);
                }
                // Game Mode must never outlive the app.
                if h.supports(features::disable_keys::ID) {
                    let _ = features::set_disabled_keys(h, &[]);
                }
                if let Ok(idx) = h.feature_index(features::gkeys::ID) {
                    let _ = h.call(idx, features::gkeys::FN_SOFTWARE_CONTROL, &[0x00], ReportKind::Long);
                }
                if h.supports(features::onboard::ID) {
                    let _ = features::write_onboard_mode(h, features::onboard::MODE_ONBOARD);
                }
                Ok(())
            });
        }
        inner.plans.clear();
        inner.gkey_index.clear();
    }

    // -- wheels ---------------------------------------------------------------

    fn with_wheel<T>(&self, id: &str, f: impl FnOnce(&mut WheelHandle) -> Result<T>) -> Result<T> {
        let mut inner = self.inner.lock();
        let handle = inner.wheels.get_mut(id).ok_or(Error::NotConnected)?;
        f(handle)
    }

    pub fn is_wheel(&self, id: &str) -> bool {
        self.inner.lock().wheels.contains_key(id)
    }

    /// Latest input state of a wheel (polled here unless the driver runs).
    pub fn wheel_state(&self, id: &str) -> Result<WheelState> {
        self.with_wheel(id, |w| {
            if !w.bridge_running() {
                w.poll();
            }
            Ok(*w.state.lock())
        })
    }

    pub fn wheel_settings(&self, id: &str) -> Result<WheelSettings> {
        self.with_wheel(id, |w| Ok(w.settings.lock().clone()))
    }

    /// Writes a settings block to the wheel; returns it with the range clamped.
    pub fn apply_wheel_settings(&self, id: &str, settings: &WheelSettings) -> Result<WheelSettings> {
        self.with_wheel(id, |w| {
            w.apply(settings)?;
            Ok(w.settings.lock().clone())
        })
    }

    // -- firmware ---------------------------------------------------------------

    /// Runs a firmware update end to end: bootloader, transfer, restart.
    /// `report(stage, percent)` is called as it goes. The device's handle is
    /// dropped for the duration; a rescan afterwards picks it up again.
    pub fn update_firmware(
        &self,
        id: &str,
        package: &crate::firmware::Package,
        mut report: impl FnMut(&str, u8),
    ) -> Result<()> {
        use crate::firmware;
        let image = std::fs::read(&package.image).map_err(|e| Error::other(format!("cannot read the firmware image: {e}")))?;
        if !crate::depot::sha256_hex(&image).eq_ignore_ascii_case(&package.image_sha256) {
            return Err(Error::other("the cached firmware image is corrupt (hash mismatch); check for updates again"));
        }
        let entity = firmware::image_entity(&image);

        // 1. Into the bootloader. Devices already in it (a previous attempt)
        //    are used as they are.
        report("Restarting into the bootloader", 2);
        let already_bootloader = {
            let inner = self.inner.lock();
            inner.snapshots.get(id).map(|s| package.bootloader_ids.contains(&s.product_id)).unwrap_or(false)
        };
        let mut needs_replug = false;
        if !already_bootloader {
            needs_replug = self.with_handle(id, firmware::enter_bootloader)?;
            let mut inner = self.inner.lock();
            inner.handles.remove(id);
            inner.plans.remove(id);
        }
        if needs_replug {
            report("Unplug the device and plug it back in", 4);
        }

        // 2. Wait for the bootloader to enumerate (it has its own product id).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(if needs_replug { 120 } else { 30 });
        let mut handle: Option<Handle> = None;
        while std::time::Instant::now() < deadline {
            let found = {
                let mut inner = self.inner.lock();
                let Some(api) = inner.api.as_mut() else { return Err(Error::other("hidapi is not available")) };
                let _ = api.refresh_devices();
                firmware::find_bootloader(api, &package.bootloader_ids).and_then(|ep| Handle::open(api, ep.address).ok())
            };
            if let Some(mut h) = found {
                if h.ping().is_ok() && firmware::bootloader_ready(&mut h) {
                    handle = Some(h);
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        let mut h = handle.ok_or_else(|| Error::other("the bootloader did not appear; the device may need to be unplugged and reconnected, then try again"))?;

        // 3. The image, packet by packet.
        report("Writing firmware", 5);
        firmware::flash(&mut h, &image, |sent, total| {
            let pct = 5 + (sent as u64 * 90 / total.max(1) as u64) as u8;
            report("Writing firmware", pct);
        })?;

        // 4. Start it.
        report("Restarting the device", 97);
        firmware::restart(&mut h, entity)?;
        drop(h);
        std::thread::sleep(std::time::Duration::from_secs(4));
        Ok(())
    }

    pub fn set_wheel_leds(&self, id: &str, mask: u8) -> Result<()> {
        self.with_wheel(id, |w| w.set_leds(mask))
    }

    /// G HUB's "calibrate wheel centre": the current position becomes centre.
    /// Returns the new raw offset; refused beyond `max_degrees` from the
    /// wheel's own centre, like G HUB's restricted calibration.
    pub fn calibrate_wheel_center(&self, id: &str, max_degrees: f32) -> Result<i16> {
        self.with_wheel(id, |w| {
            if !w.bridge_running() {
                w.poll();
            }
            let raw = w.state.lock().steering_raw as i32;
            let offset = raw - 32768;
            let range = w.settings.lock().range_deg as f32;
            let degrees = offset as f32 / 32768.0 * range / 2.0;
            if degrees.abs() > max_degrees {
                return Err(Error::other(format!(
                    "the wheel is {degrees:.1}° from centre; calibration allows at most ±{max_degrees:.0}°"
                )));
            }
            w.settings.lock().center_offset = offset.clamp(-32768, 32767) as i16;
            Ok(offset as i16)
        })
    }

    /// Starts or stops the userspace force-feedback driver for a wheel.
    pub fn set_wheel_driver(&self, id: &str, enabled: bool) -> Result<bool> {
        let mut inner = self.inner.lock();
        let handle = inner.wheels.get_mut(id).ok_or(Error::NotConnected)?;
        if enabled && !handle.bridge_running() {
            let grabs = wheel_evdev_nodes(&handle.path);
            handle.start_bridge(grabs)?;
        } else if !enabled && handle.bridge_running() {
            handle.stop_bridge();
        }
        let running = handle.bridge_running();
        if let Some(info) = inner.snapshots.get_mut(id).and_then(|s| s.wheel.as_mut()) {
            info.driver_running = running;
        }
        Ok(running)
    }

    /// Reads an AULA keyboard's lighting from the board.
    pub fn aula_lighting(&self, id: &str) -> Result<aula::Lighting> {
        let mut inner = self.inner.lock();
        let lighting = inner.aula_link(id).ok_or(Error::NotConnected)?.read_config().map(|c| c.lighting());
        inner.aula_result(id, lighting)
    }

    /// Writes an AULA keyboard's key map and macros.
    pub fn aula_write_keymap(&self, id: &str, map: &crate::aula_keymap::Keymap) -> Result<()> {
        let inner = self.inner.lock();
        inner.aula_link(id).ok_or(Error::NotConnected)?.write_keymap(map)
    }

    /// The key colours last sent to an AULA keyboard (it cannot report them).
    pub fn aula_sent_keys(&self, id: &str) -> Option<aula::KeyColours> {
        self.inner.lock().aula_link(id).and_then(|h| h.sent_keys_slot().lock().clone())
    }

    /// Changes an AULA keyboard's lighting (read, check, modify, write).
    pub fn aula_set_lighting(&self, id: &str, req: &aula::LightingRequest, palette: &aula::Palette) -> Result<aula::Lighting> {
        let mut inner = self.inner.lock();
        let lighting = inner.aula_link(id).ok_or(Error::NotConnected)?.set_lighting(req, palette);
        inner.aula_result(id, lighting)
    }

    /// Whether an AULA keyboard is on its cable (not the receiver).
    pub fn aula_wired(&self, id: &str) -> bool {
        self.inner.lock().aula.contains_key(id)
    }

    /// Sends one live frame to a wired AULA keyboard in per-key mode.
    pub fn aula_stream(&self, id: &str, keys: &aula::KeyColours) -> Result<()> {
        let mut inner = self.inner.lock();
        let sent = inner.aula.get(id).ok_or(Error::NotConnected)?.stream(keys);
        if let Err(Error::Hid(_)) = &sent {
            inner.aula.remove(id);
            if let Some(snap) = inner.snapshots.get_mut(id) {
                snap.online = false;
            }
        }
        sent
    }

    /// After live frames: the board no longer shows the painted keys.
    pub fn aula_stream_end(&self, id: &str) {
        if let Some(h) = self.inner.lock().aula.get(id) {
            h.stream_reset();
            h.forget_keys();
        }
    }

    /// Reads everything a JBL headset reports.
    pub fn jbl_status(&self, id: &str) -> Result<jbl::Status> {
        let mut inner = self.inner.lock();
        let status = Ok(inner.jbl.get(id).ok_or(Error::NotConnected)?.status());
        inner.jbl_result(id, status)
    }

    /// Re-reads every JBL headset. True when anything on a card changed (the
    /// headset was switched on or off, a button on it was pressed, the
    /// battery moved), so the caller can tell the interface.
    pub fn poll_jbl(&self) -> JblPoll {
        let mut inner = self.inner.lock();
        let ids: Vec<String> = inner.jbl.keys().cloned().collect();
        let mut poll = JblPoll::default();
        for id in ids {
            let before = inner.snapshots.get(&id).and_then(|s| s.jbl_status.clone());
            let status = match inner.jbl.get(&id) {
                Some(h) => {
                    let status = h.status();
                    if !status.connected {
                        h.forget_lighting();
                    }
                    status
                }
                None => continue,
            };
            if before.as_ref() != Some(&status) {
                poll.changed = true;
                if status.connected && !before.as_ref().is_some_and(|b| b.connected) {
                    poll.switched_on.push(id.clone());
                }
                let _ = inner.jbl_result(&id, Ok(status));
            }
        }
        poll
    }

    /// Takes in battery messages from AULA keyboards on their receiver;
    /// true when one changed.
    pub fn poll_aula_rx(&self) -> bool {
        let mut inner = self.inner.lock();
        let readings: Vec<(String, crate::aula_rx::Battery)> =
            inner.aula_rx.iter().filter_map(|(id, h)| h.poll_battery().map(|b| (id.clone(), b))).collect();
        let mut changed = false;
        for (id, b) in readings {
            if let Some(s) = inner.snapshots.get_mut(&id) {
                let next = rx_battery(b);
                if s.battery.as_ref().map(|c| (c.percentage, c.status)) != Some((next.percentage, next.status)) {
                    s.battery = Some(next);
                    changed = true;
                }
            }
        }
        changed
    }

    /// The lighting a JBL headset shows, if the app sent it since the headset
    /// was switched on.
    pub fn jbl_sent_lighting(&self, id: &str) -> Option<jbl::Lighting> {
        self.inner.lock().jbl.get(id).and_then(|h| h.sent_lighting())
    }

    /// Sends a JBL headset's lighting, then reads the headset back.
    pub fn jbl_set_lighting(&self, id: &str, lighting: &jbl::Lighting) -> Result<jbl::Status> {
        let mut inner = self.inner.lock();
        let status = {
            let h = inner.jbl.get(id).ok_or(Error::NotConnected)?;
            h.set_lighting(lighting).map(|_| h.status())
        };
        inner.jbl_result(id, status)
    }

    /// Changes JBL headset settings, then reads the headset back.
    pub fn jbl_apply(&self, id: &str, change: &jbl::Change) -> Result<jbl::Status> {
        let mut inner = self.inner.lock();
        let status = inner.jbl.get(id).ok_or(Error::NotConnected)?.apply(change);
        inner.jbl_result(id, status)
    }

    /// Ids of every connected wheel.
    pub fn wheel_ids(&self) -> Vec<String> {
        self.inner.lock().wheels.keys().cloned().collect()
    }

    pub fn set_dpi(&self, id: &str, dpi: u16) -> Result<DpiState> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return inner.demo_set_dpi(id, dpi);
        }
        let sensor = inner
            .snapshots
            .get(id)
            .and_then(|s| s.dpi.as_ref())
            .map(|d| d.sensor)
            .unwrap_or(0);
        inner.with_handle(id, |h| features::write_dpi(h, sensor, dpi))?;
        let state = inner.with_handle(id, |h| features::read_dpi(h, sensor))?;
        if let Some(snap) = inner.snapshots.get_mut(id) {
            snap.dpi = Some(state.clone());
        }
        Ok(state)
    }

    pub fn set_report_rate(&self, id: &str, hz: u32) -> Result<ReportRateState> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return inner.demo_set_rate(id, hz);
        }
        inner.with_handle(id, |h| features::write_report_rate(h, hz))?;
        let state = inner.with_handle(id, features::read_report_rate)?;
        if let Some(snap) = inner.snapshots.get_mut(id) {
            snap.report_rate = Some(state.clone());
        }
        Ok(state)
    }

    pub fn set_lighting(
        &self,
        id: &str,
        zone: u8,
        rgb: [u8; 3],
        effect: features::LightEffect,
        persist: bool,
    ) -> Result<()> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        inner.with_handle(id, |h| features::write_lighting(h, zone, rgb, effect, persist))
    }

    /// Full zone description — index, location name and accepted effects.
    pub fn lighting_zones(&self, id: &str) -> Result<Vec<features::ZoneInfo>> {
        let mut inner = self.inner.lock();
        if inner.demo {
            // Mirror a two-zone mouse so the UI is exercisable without hardware.
            let count = inner.snapshots.get(id).map(|s| s.lighting_zones).unwrap_or(0);
            return Ok((0..count)
                .map(|index| features::ZoneInfo {
                    index,
                    location: index as u16 + 1,
                    location_name: features::zone_location_name(index as u16 + 1).to_string(),
                    effects: vec![0x00, 0x01, 0x03, 0x0a],
                })
                .collect());
        }
        inner.with_handle(id, features::read_zones)
    }

    /// Reads every sector of onboard memory and writes it to a timestamped file.
    ///
    /// Always taken before the first write to a device: a bad sector write can
    /// leave an onboard profile unusable, and this is what makes that reversible.
    pub fn backup_onboard(&self, id: &str) -> Result<std::path::PathBuf> {
        let mut inner = self.inner.lock();
        let (name, pid) = inner
            .snapshots
            .get(id)
            .map(|s| (s.name.clone(), s.product_id))
            .unwrap_or_default();
        let backup = inner.with_handle(id, |h| crate::hidpp::onboard::backup(h, &name, pid))?;
        write_backup(&backup)
    }

    /// The device's onboard profiles, decoded.
    pub fn read_onboard_profiles(
        &self,
        id: &str,
    ) -> Result<(crate::hidpp::onboard::OnboardInfo, Vec<crate::hidpp::onboard::Profile>)> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let size = info.sector_size as usize;
            let directory = onboard::parse_directory(&onboard::read_sector(h, 0, size, true)?);

            let mut profiles = Vec::new();
            for entry in directory.iter().filter(|e| e.enabled) {
                let raw = onboard::read_sector(h, entry.sector, size, true)?;
                profiles.push(onboard::parse_profile(entry.sector, &raw, info.button_count)?);
            }
            Ok((info, profiles))
        })
    }

    /// Renders the given macro assignments into the device's onboard memory.
    ///
    /// Rebuilds the macro sector from `assignments` in full, then repoints the
    /// listed buttons. Buttons not mentioned are left exactly as they were.
    pub fn apply_onboard_macros(
        &self,
        id: &str,
        assignments: Vec<crate::hidpp::onboard::MacroAssignment>,
    ) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let size = info.sector_size as usize;
            let directory = onboard::parse_directory(&onboard::read_sector(h, 0, size, true)?);
            let profile = directory
                .iter()
                .position(|e| e.enabled)
                .ok_or_else(|| Error::other("the device has no enabled onboard profile"))?;
            let sector = directory[profile].sector;
            let macro_sector = onboard::macro_sector_for(&info, profile);
            onboard::apply_macros(h, sector, macro_sector, &assignments, &info)
        })
    }

    /// Puts every sector of a backup file back onto the device.
    pub fn restore_onboard(&self, id: &str, path: &std::path::Path) -> Result<usize> {
        use crate::hidpp::onboard;
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::other(format!("could not read {}: {e}", path.display())))?;
        let backup: onboard::MemoryBackup = serde_json::from_str(&text)
            .map_err(|e| Error::other(format!("{} is not a valid backup: {e}", path.display())))?;

        let mut inner = self.inner.lock();
        inner.with_handle(id, |h| {
            let mut written = 0;
            for (sector, hex) in backup.sectors.iter().enumerate() {
                // Sector 0 is the directory; restoring it last would be safer,
                // but the device rejects an inconsistent directory anyway.
                onboard::restore_sector(h, sector as u16, hex)?;
                written += 1;
            }
            Ok(written)
        })
    }

    /// Per-key colours by LED id (0x8081).
    pub fn set_per_key(&self, id: &str, leds: &[(u8, [u8; 3])]) -> Result<()> {
        self.set_per_key_frame(id, leds, true)
    }

    /// One animation frame; `take_over` only for the first.
    pub fn set_per_key_frame(&self, id: &str, leds: &[(u8, [u8; 3])], take_over: bool) -> Result<()> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        inner.with_handle(id, |h| features::write_per_key_frame(h, leds, take_over))
    }

    /// G HUB's on-board memory slots: each profile slot, whether it can be
    /// cycled to, and which one the device is running.
    pub fn onboard_slots(&self, id: &str) -> Result<Vec<OnboardSlot>> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let dir = onboard::parse_directory(&onboard::read_sector(h, 0, info.sector_size as usize, true)?);
            let idx = h.feature_index(onboard::ID)?;
            let current = h.call(idx, onboard::FN_GET_CURRENT_PROFILE, &[], ReportKind::Long).map(|p| p.param_u16(0)).ok();
            Ok(dir
                .iter()
                .enumerate()
                .map(|(i, e)| OnboardSlot { index: i as u8, sector: e.sector, enabled: e.enabled, active: current == Some(e.sector) })
                .collect())
        })
    }

    /// Enables or disables one slot in the directory (sector 0). The last
    /// enabled slot cannot be disabled. Backs up first.
    pub fn set_onboard_slot_enabled(&self, id: &str, index: u8, enabled: bool) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        let product_id = inner.snapshots.get(id).map(|s| s.product_id).unwrap_or(0);
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let size = info.sector_size as usize;
            let mut dir = onboard::read_sector(h, 0, size, true)?;
            let entries = onboard::parse_directory(&dir);
            let at = index as usize;
            if at >= entries.len() {
                return Err(Error::other(format!("slot {} does not exist", index + 1)));
            }
            if !enabled && entries.iter().enumerate().all(|(i, e)| i == at || !e.enabled) {
                return Err(Error::other("at least one on-board slot has to stay enabled"));
            }
            write_backup(&onboard::backup(h, id, product_id)?)?;
            dir[at * 4 + 2] = enabled as u8;
            onboard::write_sector(h, 0, &dir)
        })
    }

    /// Writes DPI, lighting and plain button bindings into one slot.
    /// Buttons not listed, and every macro, stay as they are. Backs up first.
    pub fn write_onboard_slot(
        &self,
        id: &str,
        index: u8,
        dpi: Option<(Vec<u16>, u8, u8, Option<u32>)>,
        leds: &[(u8, u8, [u8; 10])],
        buttons: &[(u8, crate::hidpp::onboard::Button)],
    ) -> Result<()> {
        use crate::hidpp::onboard;
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        let product_id = inner.snapshots.get(id).map(|s| s.product_id).unwrap_or(0);
        inner.with_handle(id, |h| {
            let info = onboard::read_info(h)?;
            let size = info.sector_size as usize;
            let dir = onboard::parse_directory(&onboard::read_sector(h, 0, size, true)?);
            let sector = dir
                .get(index as usize)
                .map(|e| e.sector)
                .ok_or_else(|| Error::other(format!("slot {} does not exist", index + 1)))?;
            write_backup(&onboard::backup(h, id, product_id)?)?;
            if let Some((stages, default, shift, rate)) = &dpi {
                if !stages.is_empty() {
                    onboard::write_dpi_table(h, sector, stages, *default, *shift, *rate, &info)?;
                }
            }
            if !leds.is_empty() {
                onboard::write_leds(h, sector, leds, &info)?;
            }
            if !buttons.is_empty() {
                let mut raw = onboard::read_sector(h, sector, size, true)?;
                for (i, b) in buttons {
                    if *i < info.button_count {
                        let at = onboard::button_offset(*i, false);
                        raw[at..at + 4].copy_from_slice(&b.encode());
                    }
                }
                onboard::write_sector(h, sector, &raw)?;
            }
            Ok(())
        })?;
        inner.with_handle(id, reload_onboard_profile)
    }

    /// The MR key's LED, for recording feedback.
    pub fn set_mr_led(&self, id: &str, on: bool) {
        let mut inner = self.inner.lock();
        let Some(mr) = inner.mkeys.get(id).and_then(|m| m.mr) else { return };
        let _ = inner.with_handle(id, |h| h.call(mr, features::mr::FN_SET_LED, &[on as u8], ReportKind::Long).map(|_| ()));
    }

    /// The keyboard's current M-state (1-3), for binding a recording to it.
    pub fn m_state(&self, id: &str) -> u8 {
        self.inner.lock().mkeys.get(id).map(|m| m.state).unwrap_or(1)
    }

    /// Game Mode: disables exactly these HID keyboard usages (0x4522).
    pub fn set_disabled_keys(&self, id: &str, usages: &[u8]) -> Result<()> {
        let mut inner = self.inner.lock();
        if inner.demo {
            return Ok(());
        }
        inner.with_handle(id, |h| features::set_disabled_keys(h, usages))
    }

    pub fn enumerate_features(&self, id: &str) -> Result<Vec<(u16, u8, u8)>> {
        let mut inner = self.inner.lock();
        inner.with_handle(id, |h| h.enumerate_features())
    }
}

impl Inner {
    fn ordered_snapshots(&self) -> Vec<DeviceSnapshot> {
        self.order.iter().filter_map(|id| self.snapshots.get(id).cloned()).collect()
    }

    fn refresh(&mut self) {
        if self.demo && !self.auto_demo {
            self.load_demo();
            return;
        }
        if self.auto_demo {
            // Scan for real hardware from a clean slate; the demo list comes
            // back below if there is still nothing.
            self.demo = false;
            self.snapshots.retain(|_, s| !s.demo);
            self.order.retain(|id| self.snapshots.contains_key(id));
        }
        let Some(api) = self.api.as_mut() else {
            return;
        };
        if let Err(e) = api.refresh_devices() {
            log::warn!("hid refresh failed: {e}");
        }

        let endpoints = hidpp::enumerate(api);
        let aula_paths = aula::enumerate(api);
        let jbl_paths = jbl::enumerate(api);
        let rx_paths = crate::aula_rx::enumerate(api);
        let found_endpoints = !endpoints.is_empty()
            || !wheel::enumerate(api).is_empty()
            || !aula_paths.is_empty()
            || !jbl_paths.is_empty()
            || !rx_paths.is_empty();
        // Names of devices we could see but not open, so the UI can name them.
        let mut unopenable: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        // Known HID++ devices whose connection is there but did not answer.
        let mut silent: Vec<String> = Vec::new();
        self.hidpp_waiting = false;
        // Probing a receiver's empty slots makes it announce its devices again,
        // which looks just like one waking up. Remember who really did.
        let woke: HashSet<String> =
            self.handles.iter_mut().filter_map(|(id, h)| h.take_reconnected().then(|| id.clone())).collect();

        for endpoint in &endpoints {
            // A receiver is a bridge, not a device: probe its six child slots.
            let indices: Vec<u8> = if endpoint.is_receiver {
                RECEIVER_CHILD_INDICES.to_vec()
            } else {
                vec![hidpp::DEVICE_INDEX_WIRED]
            };

            // Two receivers of one model: tell their children apart by port.
            let twin = endpoint.is_receiver
                && endpoints.iter().filter(|e| e.is_receiver && e.address.product_id == endpoint.address.product_id).count() > 1;
            let port = if twin { hidpp::usb_port(&endpoint.address.path) } else { None };

            for index in indices {
                let mut address = endpoint.address.clone();
                address.device_index = index;
                address.port = port.clone();
                let address_id = address.id();

                // Known connection: reuse its handle under the device's id.
                if let Some(id) = self.aliases.get(&address_id).cloned().filter(|id| self.handles.contains_key(id)) {
                    let handle = self.handles.get_mut(&id).expect("checked");
                    if handle.address.id() != address_id {
                        self.aliases.remove(&address_id);
                        continue;
                    }
                    match handle.ping() {
                        Ok(_) => {
                            let mut snapshot = self
                                .snapshots
                                .remove(&id)
                                .unwrap_or_else(|| DeviceSnapshot::placeholder(&address, String::new(), DeviceKind::Other));
                            probe(handle, &mut snapshot, endpoint);
                            snapshot.id = id.clone();
                            self.snapshots.insert(id.clone(), snapshot);
                            seen.push(id);
                            continue;
                        }
                        // The node was re-created (a resume, a replug): open it
                        // again below, in this same pass.
                        Err(Error::NotConnected | Error::Hid(_)) => {
                            self.handles.remove(&id);
                        }
                        Err(_) => {
                            silent.push(id);
                            continue;
                        }
                    }
                }

                let mut handle = match Handle::open(api, address.clone()) {
                    Ok(h) => h,
                    Err(err) => {
                        log::debug!("cannot open {}: {err}", address.path);
                        let label = endpoint
                            .hid_product
                            .clone()
                            .or_else(|| registry::name_for(address.product_id).map(str::to_owned))
                            .unwrap_or_else(|| format!("{:04x}", address.product_id));
                        if !unopenable.contains(&label) {
                            unopenable.push(label);
                        }
                        continue;
                    }
                };

                // A receiver slot with nothing paired into it never answers.
                // One the app knows is asleep or still linking.
                if handle.ping().is_err() {
                    silent.extend(self.aliases.get(&address_id).cloned());
                    continue;
                }
                // Without its model ids the device would get another id, and so
                // another profile. Leave it for the next scan.
                if matches!(features::read_model_ids(&mut handle), Err(Error::Timeout)) {
                    self.hidpp_waiting = true;
                    silent.extend(self.aliases.get(&address_id).cloned());
                    continue;
                }

                let mut snapshot = DeviceSnapshot::placeholder(&address, String::new(), DeviceKind::Other);
                probe(&mut handle, &mut snapshot, endpoint);
                let id = device_identity(&snapshot)
                    .filter(|id| !seen.contains(id))
                    .unwrap_or_else(|| address_id.clone());
                if let Some(old) = self.snapshots.remove(&id) {
                    // Same device, new connection: keep what is not re-read.
                    snapshot.onboard_mode = snapshot.onboard_mode.or(old.onboard_mode);
                    snapshot.dpi = snapshot.dpi.or(old.dpi);
                    snapshot.capabilities.dpi |= old.capabilities.dpi;
                    snapshot.capabilities.onboard_memory |= old.capabilities.onboard_memory;
                }
                self.reopened.insert(id.clone());
                snapshot.id = id.clone();
                self.aliases.retain(|_, v| *v != id);
                self.aliases.insert(address_id, id.clone());
                self.handles.insert(id.clone(), handle);
                self.snapshots.insert(id.clone(), snapshot);
                seen.push(id);
            }
        }

        for (id, handle) in &mut self.handles {
            handle.set_reconnected(woke.contains(id));
        }

        // Keep a known device that is asleep on the list as offline. Dropping
        // it would also stop the scans that find it when it wakes up.
        for id in silent {
            if seen.contains(&id) {
                continue;
            }
            if let Some(snapshot) = self.snapshots.get_mut(&id) {
                snapshot.online = false;
                seen.push(id);
            }
        }

        // Classic wheels: no HID++, no ping — open the joystick interface.
        for endpoint in wheel::enumerate(api) {
            let id = format!("046d:{:04x}:wheel", endpoint.model.product_id);
            if !self.wheels.contains_key(&id) {
                match WheelHandle::open(api, &endpoint) {
                    Ok(h) => {
                        log::info!("wheel {} on {}", endpoint.model.name, endpoint.path);
                        self.wheels.insert(id.clone(), h);
                    }
                    Err(err) => {
                        log::debug!("cannot open wheel {}: {err}", endpoint.path);
                        let label = endpoint.hid_product.clone().unwrap_or_else(|| endpoint.model.name.to_string());
                        if !unopenable.contains(&label) {
                            unopenable.push(label);
                        }
                        continue;
                    }
                }
            }
            let handle = &self.wheels[&id];
            let mut snapshot = self
                .snapshots
                .remove(&id)
                .unwrap_or_else(|| DeviceSnapshot::wheel_placeholder(handle, endpoint.hid_product.clone()));
            if let Some(info) = snapshot.wheel.as_mut() {
                info.driver_running = handle.bridge_running();
            }
            self.snapshots.insert(id.clone(), snapshot);
            seen.push(id);
        }

        // AULA keyboards: own protocol; identified by reading their model byte
        // and a valid config block (both reads the vendor app makes itself).
        for (n, path) in aula_paths.iter().enumerate() {
            let id = if n == 0 { format!("{:04x}:{:04x}:aula", aula::VID, aula::PID_WIRED) } else { format!("{:04x}:{:04x}:aula{n}", aula::VID, aula::PID_WIRED) };
            let reuse = self.aula.get(&id).is_some_and(|h| h.path == *path);
            if !reuse {
                self.aula.remove(&id);
                match AulaHandle::open(api, path) {
                    Ok(h) => match h.model() {
                        Ok(aula::MODEL_F75) => {
                            log::info!("AULA F75 on {path}");
                            self.aula.insert(id.clone(), h);
                        }
                        Ok(other) => {
                            log::info!("AULA keyboard with model byte {other:#04x} on {path}: not an F75, left alone");
                            continue;
                        }
                        Err(e) => {
                            log::debug!("AULA keyboard on {path} did not answer: {e}");
                            continue;
                        }
                    },
                    Err(err) => {
                        log::debug!("cannot open AULA keyboard {path}: {err}");
                        if !unopenable.iter().any(|l| l == "AULA F75") {
                            unopenable.push("AULA F75".into());
                        }
                        continue;
                    }
                }
            }
            let lighting = self.aula.get(&id).and_then(|h| h.lighting().ok());
            let mut snapshot = self.snapshots.remove(&id).unwrap_or_else(|| {
                let mut s = DeviceSnapshot::placeholder(
                    &DeviceAddress {
                        path: path.clone(),
                        vendor_id: aula::VID,
                        product_id: aula::PID_WIRED,
                        device_index: hidpp::DEVICE_INDEX_WIRED,
                        port: None,
                    },
                    "AULA F75".into(),
                    DeviceKind::Keyboard,
                );
                s.capabilities.aula = true;
                s.capabilities.lighting = false;
                s.protocol_version = "aula".into();
                s
            });
            snapshot.id = id.clone();
            snapshot.online = true;
            snapshot.connection = Connection::Wired;
            if lighting.is_some() {
                snapshot.aula_lighting = lighting;
            }
            self.snapshots.insert(id.clone(), snapshot);
            seen.push(id);
        }

        // AULA keyboards over their 2.4 GHz receiver (aula_rx.rs). The receiver
        // id is used by other keyboards too, so only one that reports the
        // F75's model byte is taken; one asleep is picked up on a later scan.
        self.aula_rx_waiting = false;
        for (n, path) in rx_paths.iter().enumerate() {
            use crate::aula_rx;
            let id = if n == 0 { format!("{:04x}:{:04x}:aula", aula_rx::VID, aula_rx::PID) } else { format!("{:04x}:{:04x}:aula{n}", aula_rx::VID, aula_rx::PID) };
            let reuse = self.aula_rx.get(&id).is_some_and(|h| h.path == *path);
            if !reuse {
                self.aula_rx.remove(&id);
                match aula_rx::RxHandle::open(api, path) {
                    Ok(h) => match h.model() {
                        Ok(aula::MODEL_F75) => {
                            log::info!("AULA F75 over its 2.4 GHz receiver on {path}");
                            self.aula_rx.insert(id.clone(), h);
                        }
                        Ok(other) => {
                            log::info!("2.4 GHz receiver with model byte {other:#04x} on {path}: not an F75, left alone");
                            continue;
                        }
                        Err(e) => {
                            log::debug!("2.4 GHz receiver on {path}: {e}");
                            self.aula_rx_waiting = true;
                            continue;
                        }
                    },
                    Err(err) => {
                        log::debug!("cannot open 2.4 GHz receiver {path}: {err}");
                        if !unopenable.iter().any(|l| l == "AULA F75") {
                            unopenable.push("AULA F75".into());
                        }
                        continue;
                    }
                }
            }
            let battery = self.aula_rx.get(&id).and_then(|h| h.poll_battery());
            let lighting = self.aula_rx.get(&id).and_then(|h| aula::AulaLink::read_config(h).ok()).map(|c| c.lighting());
            let mut snapshot = self.snapshots.remove(&id).unwrap_or_else(|| {
                let mut s = DeviceSnapshot::placeholder(
                    &DeviceAddress {
                        path: path.clone(),
                        vendor_id: aula_rx::VID,
                        product_id: aula_rx::PID,
                        device_index: hidpp::DEVICE_INDEX_WIRED,
                        port: None,
                    },
                    "AULA F75".into(),
                    DeviceKind::Keyboard,
                );
                s.capabilities.aula_receiver = true;
                s.capabilities.aula = true;
                s.capabilities.lighting = false;
                s.protocol_version = "aula".into();
                s
            });
            snapshot.id = id.clone();
            snapshot.online = true;
            snapshot.connection = Connection::Wireless;
            if let Some(b) = battery {
                snapshot.battery = Some(rx_battery(b));
            }
            if lighting.is_some() {
                snapshot.aula_lighting = lighting;
            }
            self.snapshots.insert(id.clone(), snapshot);
            seen.push(id);
        }

        // JBL headsets: the dongle stays plugged in while the headset is off,
        // so the card is shown either way and goes offline with the headset.
        for (n, (path, pid)) in jbl_paths.iter().enumerate() {
            let id = if n == 0 { format!("{:04x}:{pid:04x}:jbl", jbl::VID) } else { format!("{:04x}:{pid:04x}:jbl{n}", jbl::VID) };
            let reuse = self.jbl.get(&id).is_some_and(|h| h.path == *path);
            if !reuse {
                self.jbl.remove(&id);
                match JblHandle::open(api, path, *pid) {
                    Ok(h) => {
                        log::info!("JBL Quantum 910 dongle on {path}");
                        self.jbl.insert(id.clone(), h);
                    }
                    Err(err) => {
                        log::debug!("cannot open JBL dongle {path}: {err}");
                        if !unopenable.iter().any(|l| l == "JBL Quantum 910") {
                            unopenable.push("JBL Quantum 910".into());
                        }
                        continue;
                    }
                }
            }
            let status = self.jbl.get(&id).map(|h| h.status()).unwrap_or_default();
            let mut snapshot = self.snapshots.remove(&id).unwrap_or_else(|| {
                let mut s = DeviceSnapshot::placeholder(
                    &DeviceAddress {
                        path: path.clone(),
                        vendor_id: jbl::VID,
                        product_id: *pid,
                        device_index: hidpp::DEVICE_INDEX_WIRED,
                        port: None,
                    },
                    "JBL Quantum 910".into(),
                    DeviceKind::Headset,
                );
                s.capabilities.jbl = true;
                s.capabilities.lighting = false;
                s.protocol_version = "jbl".into();
                s
            });
            snapshot.id = id.clone();
            snapshot.connection = Connection::Wireless;
            apply_jbl_status(&mut snapshot, status);
            self.snapshots.insert(id.clone(), snapshot);
            seen.push(id);
        }

        // Drop anything that disappeared, preserving the order of what remains.
        self.handles.retain(|id, _| seen.contains(id));
        self.wheels.retain(|id, _| seen.contains(id));
        self.aula.retain(|id, _| seen.contains(id));
        self.jbl.retain(|id, _| seen.contains(id));
        self.aula_rx.retain(|id, _| seen.contains(id));
        self.plans.retain(|id, _| seen.contains(id));
        self.spy_index.retain(|id, _| seen.contains(id));
        self.gkey_index.retain(|id, _| seen.contains(id));
        self.onboard_written.retain(|id, _| seen.contains(id));
        self.snapshots.retain(|id, _| seen.contains(id));
        self.aliases.retain(|_, id| seen.contains(id));
        self.reopened.retain(|id| seen.contains(id));
        self.order = seen;

        if self.order.is_empty() {
            // Nothing usable. Work out *why* — the fix is completely different
            // for "no Logitech gear" versus "gear is there but root-only".
            let reason = if !found_endpoints {
                EmptyReason::NoHardware
            } else if !unopenable.is_empty() {
                EmptyReason::PermissionDenied { devices: unopenable }
            } else {
                EmptyReason::NoResponse
            };
            log::info!("no HID++ devices available ({reason:?}) — falling back to demo devices");
            self.empty_reason = Some(reason);
            self.demo = true;
            self.auto_demo = true;
            self.load_demo();
        } else {
            if self.auto_demo {
                log::info!("real devices found; leaving the demo list");
            }
            self.empty_reason = None;
            self.auto_demo = false;
        }
    }

    fn refresh_one(&mut self, id: &str) -> Result<DeviceSnapshot> {
        if self.demo {
            return self.snapshots.get(id).cloned().ok_or(Error::NotConnected);
        }
        let mut snapshot = self.snapshots.get(id).cloned().ok_or(Error::NotConnected)?;
        let handle = self.handles.get_mut(id).ok_or(Error::NotConnected)?;
        read_dynamic_state(handle, &mut snapshot);
        self.snapshots.insert(id.to_string(), snapshot.clone());
        Ok(snapshot)
    }

    /// An AULA keyboard, over the cable or its 2.4 GHz receiver.
    fn aula_link(&self, id: &str) -> Option<&dyn aula::AulaLink> {
        match self.aula.get(id) {
            Some(h) => Some(h as &dyn aula::AulaLink),
            None => self.aula_rx.get(id).map(|h| h as &dyn aula::AulaLink),
        }
    }

    fn with_handle<T>(&mut self, id: &str, f: impl FnOnce(&mut Handle) -> Result<T>) -> Result<T> {
        // Not HID++: say so without marking the keyboard offline, which the
        // NotConnected path below would do.
        if self.aula.contains_key(id) || self.jbl.contains_key(id) || self.aula_rx.contains_key(id) {
            return Err(Error::other("this device does not speak HID++"));
        }
        let result = match self.handles.get_mut(id) {
            Some(handle) => f(handle),
            None => Err(Error::NotConnected),
        };
        // Moved between cable and receiver: the old path is gone ("no such
        // device") or answers "busy" for the device that left it. Find the
        // device again — its id does not change — so the next call reaches it.
        if matches!(&result, Err(e) if connection_lost(e)) {
            log::info!("{id}: connection changed, rescanning");
            self.handles.remove(id);
            self.refresh();
            return result;
        }
        if let Err(Error::NotConnected) = result {
            self.handles.remove(id);
            if let Some(snap) = self.snapshots.get_mut(id) {
                snap.online = false;
            }
        }
        if let Err(e) = &result {
            if let Some(snap) = self.snapshots.get_mut(id) {
                snap.last_error = Some(e.to_string());
            }
        }
        result
    }

    /// Caches a JBL reading on the snapshot; an I/O error means the dongle
    /// was unplugged, so its handle goes and the next scan finds it again.
    fn jbl_result(&mut self, id: &str, result: Result<jbl::Status>) -> Result<jbl::Status> {
        match &result {
            Ok(status) => {
                if let Some(snap) = self.snapshots.get_mut(id) {
                    apply_jbl_status(snap, status.clone());
                    snap.last_error = None;
                }
            }
            Err(Error::Hid(_)) => {
                self.jbl.remove(id);
                if let Some(snap) = self.snapshots.get_mut(id) {
                    snap.online = false;
                }
            }
            Err(e) => {
                if let Some(snap) = self.snapshots.get_mut(id) {
                    snap.last_error = Some(e.to_string());
                }
            }
        }
        result
    }

    /// Caches a good AULA reading on the snapshot; on an I/O error the board
    /// was unplugged, so drop its handle and let the next scan find it again.
    fn aula_result(&mut self, id: &str, result: Result<aula::Lighting>) -> Result<aula::Lighting> {
        match &result {
            Ok(l) => {
                if let Some(snap) = self.snapshots.get_mut(id) {
                    snap.aula_lighting = Some(l.clone());
                    snap.last_error = None;
                }
            }
            Err(Error::Hid(_)) => {
                self.aula.remove(id);
                if let Some(snap) = self.snapshots.get_mut(id) {
                    snap.online = false;
                }
            }
            Err(e) => {
                if let Some(snap) = self.snapshots.get_mut(id) {
                    snap.last_error = Some(e.to_string());
                }
            }
        }
        result
    }

    // -- demo -------------------------------------------------------------

    fn load_demo(&mut self) {
        if self.order.iter().any(|id| self.snapshots.get(id).map(|s| s.demo).unwrap_or(false)) {
            return; // already populated
        }
        let devices = crate::demo::catalogue();
        self.order = devices.iter().map(|d| d.id.clone()).collect();
        self.snapshots = devices.into_iter().map(|d| (d.id.clone(), d)).collect();
    }

    fn demo_battery(&mut self, id: &str) -> Option<BatteryState> {
        let snap = self.snapshots.get_mut(id)?;
        let battery = snap.battery.as_mut()?;
        // Drift slowly so the UI's live updates are visibly working.
        battery.percentage = match battery.status {
            features::ChargeStatus::Charging => (battery.percentage + 1).min(100),
            _ => battery.percentage.saturating_sub(1).max(1),
        };
        Some(battery.clone())
    }

    fn demo_set_dpi(&mut self, id: &str, dpi: u16) -> Result<DpiState> {
        let snap = self.snapshots.get_mut(id).ok_or(Error::NotConnected)?;
        let state = snap.dpi.as_mut().ok_or(Error::UnsupportedFeature(features::dpi::ID))?;
        state.current = dpi.clamp(state.min.max(1), state.max.max(1));
        Ok(state.clone())
    }

    fn demo_set_rate(&mut self, id: &str, hz: u32) -> Result<ReportRateState> {
        let snap = self.snapshots.get_mut(id).ok_or(Error::NotConnected)?;
        let state = snap
            .report_rate
            .as_mut()
            .ok_or(Error::UnsupportedFeature(features::report_rate::ID))?;
        if let Some(best) = state.available_hz.iter().copied().min_by_key(|v| v.abs_diff(hz)) {
            state.current_hz = best;
        }
        Ok(state.clone())
    }
}

/// Fills in everything about a device: identity first, then live state.
/// The factory button descriptors for a product, read from the oldest backup
/// OpenGHub took of it — the first backup happens before the first write, so
/// it is the table the mouse shipped with. Empty when there is no backup.
/// The button table of the oldest backup of any of `product_ids` — the state
/// before OpenGHub first wrote anything. A device has one id per connection
/// (a G915 is `c33e` wired and `b354` wireless), and the oldest backup may
/// have been taken under either.
pub fn factory_buttons(product_ids: &[u16], count: usize) -> Vec<crate::hidpp::onboard::Button> {
    use crate::hidpp::onboard::{self, Button, BUTTONS_OFFSET};
    let Some(dir) = crate::artwork::dir().parent().map(|d| d.join("backups")) else {
        return vec![];
    };
    // `<pid>-<unix seconds>.json`; the oldest stamp wins across ids.
    let stamp_of = |p: &std::path::Path| -> Option<(u64, u16)> {
        let name = p.file_stem()?.to_str()?;
        let (pid, stamp) = name.split_once('-')?;
        let pid = u16::from_str_radix(pid, 16).ok()?;
        product_ids.contains(&pid).then_some(())?;
        Some((stamp.parse().ok()?, pid))
    };
    let oldest = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter_map(|p| stamp_of(&p).map(|s| (s, p)))
                .min_by_key(|(s, _)| s.0)
                .map(|(_, p)| p)
        })
        .ok()
        .flatten();
    let Some(oldest) = oldest else {
        return vec![];
    };
    let Ok(text) = std::fs::read_to_string(oldest) else {
        return vec![];
    };
    let Ok(backup) = serde_json::from_str::<onboard::MemoryBackup>(&text) else {
        return vec![];
    };
    let unhex = |h: &str| -> Vec<u8> { (0..h.len()).step_by(2).filter_map(|i| u8::from_str_radix(&h[i..i + 2], 16).ok()).collect() };
    let Some(dir_sector) = backup.sectors.first() else {
        return vec![];
    };
    let directory = onboard::parse_directory(&unhex(dir_sector));
    let Some(entry) = directory.iter().find(|e| e.enabled) else {
        return vec![];
    };
    let Some(profile) = backup.sectors.get(entry.sector as usize) else {
        return vec![];
    };
    let bytes = unhex(profile);
    (0..count)
        .filter_map(|i| {
            let at = BUTTONS_OFFSET + i * 4;
            bytes.get(at..at + 4).map(|b| Button::decode([b[0], b[1], b[2], b[3]]))
        })
        .collect()
}

/// Makes the device re-read its profile after a sector write: a round trip
/// through host mode reloads it. Only done when the device is in onboard mode.
fn reload_onboard_profile(h: &mut Handle) -> Result<()> {
    if matches!(features::read_onboard_mode(h), Ok(features::onboard::MODE_ONBOARD)) {
        features::write_onboard_mode(h, features::onboard::MODE_HOST)?;
        features::write_onboard_mode(h, features::onboard::MODE_ONBOARD)?;
    }
    Ok(())
}

/// Writes an onboard-memory backup to the data directory and returns its path.
pub fn write_backup(backup: &crate::hidpp::onboard::MemoryBackup) -> Result<std::path::PathBuf> {
    let dir = crate::artwork::dir()
        .parent()
        .map(|d| d.join("backups"))
        .ok_or_else(|| Error::other("could not resolve the data directory"))?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| Error::other(format!("could not create {}: {e}", dir.display())))?;
    // Identical to the newest backup of this product: nothing new to keep.
    let prefix = format!("{:04x}-", backup.product_id);
    let newest = std::fs::read_dir(&dir).ok().and_then(|rd| {
        rd.flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix)))
            .max()
    });
    if let Some(path) = newest {
        let same = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str::<crate::hidpp::onboard::MemoryBackup>(&t).ok())
            .is_some_and(|old| old.sectors == backup.sectors);
        if same {
            return Ok(path);
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("{:04x}-{stamp}.json", backup.product_id));
    let json = serde_json::to_string_pretty(backup)
        .map_err(|e| Error::other(format!("could not serialise the backup: {e}")))?;
    std::fs::write(&path, json)
        .map_err(|e| Error::other(format!("could not write {}: {e}", path.display())))?;
    Ok(path)
}

/// The evdev nodes the kernel created for the HID interface behind a hidraw
/// path (`/dev/hidrawN` → `/sys/class/hidraw/hidrawN/device/input/*/event*`).
fn wheel_evdev_nodes(hidraw_path: &str) -> Vec<String> {
    let Some(node) = std::path::Path::new(hidraw_path).file_name().and_then(|n| n.to_str()) else {
        return vec![];
    };
    let input_dir = std::path::PathBuf::from("/sys/class/hidraw").join(node).join("device/input");
    let mut out = Vec::new();
    if let Ok(inputs) = std::fs::read_dir(&input_dir) {
        for input in inputs.flatten() {
            if let Ok(entries) = std::fs::read_dir(input.path()) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with("event") {
                        out.push(format!("/dev/input/{name}"));
                    }
                }
            }
        }
    }
    out
}

/// A keyboard's M-key state; see `Inner::mkeys`.
struct MKeys {
    index: Option<u8>,
    /// 0x8030, the MR key.
    mr: Option<u8>,
    count: u8,
    state: u8,
    assignments: Vec<Assignment>,
    macros: Vec<MacroDef>,
}

/// How [`DeviceManager::sync_dpi`] went.
#[derive(Debug)]
pub enum DpiSync {
    /// Already right.
    InPlace,
    /// Changed, and confirmed by reading it back. `reverted`: the device had
    /// gone back to its on-board profile.
    Applied { from: u16, to: u16, reverted: bool },
    /// Nothing was learned: asleep, out of range or just reconnected.
    Unreachable(Error),
    /// The device answers but did not take the DPI.
    Refused(Error),
}

/// What one pass over the JBL headsets found.
#[derive(Debug, Default)]
pub struct JblPoll {
    /// Something on a card changed.
    pub changed: bool,
    /// Headsets that were just switched on (or first seen switched on).
    pub switched_on: Vec<String>,
}

/// Copies a JBL reading onto its card: online with the headset, battery as
/// the headset reports it (the dongle never says whether it is charging).
fn apply_jbl_status(snapshot: &mut DeviceSnapshot, status: jbl::Status) {
    snapshot.online = status.connected;
    snapshot.battery = status.battery.filter(|_| status.connected).map(|percentage| BatteryState {
        percentage,
        approximate: false,
        status: features::ChargeStatus::Discharging,
        charge_level: None,
        level_count: None,
        voltage_mv: None,
    });
    if snapshot.serial.is_none() {
        snapshot.serial = status.serial.clone();
    }
    snapshot.jbl_status = Some(status);
}

/// Errors that mean the handle no longer reaches the device.
pub fn connection_lost(e: &Error) -> bool {
    matches!(e, Error::NotConnected | Error::Hid(_))
        || matches!(e, Error::Protocol(p) if p.0 == hidpp::ProtocolError::BUSY)
}

/// A connection-independent id: the device's own highest model id (its wired
/// product id — `c095` for a G502 X PLUS, `c33e` for a G915), in the form a
/// wired connection always had, so existing profiles keep working.
fn device_identity(snapshot: &DeviceSnapshot) -> Option<String> {
    snapshot.model_ids.iter().max().map(|pid| format!("046d:{pid:04x}:255"))
}

fn probe(handle: &mut Handle, snapshot: &mut DeviceSnapshot, endpoint: &hidpp::Endpoint) {
    snapshot.model_ids = features::read_model_ids(handle).unwrap_or_default();

    // Through a receiver the address carries the dongle's product id, which
    // identifies neither the model nor its artwork. Prefer what the device says
    // about itself.
    let pid = if endpoint.is_receiver {
        snapshot.model_ids.first().copied().unwrap_or(handle.address.product_id)
    } else {
        handle.address.product_id
    };
    snapshot.product_id = pid;

    if snapshot.name.is_empty() {
        // Curated name first: devices report their full marketing string via
        // 0x0005 ("G502 LIGHTSPEED Wireless Gaming Mouse") where G HUB shows the
        // short form. Unknown hardware still gets a correct name from the device.
        // Try every id the device claims, so a model listed under its wired id
        // is still recognised when it turns up wirelessly.
        snapshot.name = std::iter::once(pid)
            .chain(snapshot.model_ids.iter().copied())
            .find_map(registry::name_for)
            .map(str::to_owned)
            .or_else(|| features::read_device_name(handle).ok())
            .or_else(|| endpoint.hid_product.clone())
            .unwrap_or_else(|| format!("Logitech {pid:04x}"));
    }

    snapshot.kind = features::read_device_type(handle)
        .ok()
        .map(DeviceKind::from_hidpp_type)
        .filter(|k| *k != DeviceKind::Other)
        .or_else(|| {
            std::iter::once(pid)
                .chain(snapshot.model_ids.iter().copied())
                .find_map(registry::kind_for)
        })
        .unwrap_or(DeviceKind::Other);

    snapshot.serial = endpoint.serial.clone();
    snapshot.connection = if endpoint.is_receiver {
        Connection::Receiver
    } else if handle.address.device_index == hidpp::DEVICE_INDEX_WIRED {
        Connection::Wired
    } else {
        Connection::Wireless
    };
    let (major, minor) = handle.protocol_version;
    snapshot.protocol_version = format!("{major}.{minor}");
    if snapshot.firmware.is_empty() {
        snapshot.firmware = features::read_firmware(handle).unwrap_or_default();
    }
    snapshot.online = true;
    snapshot.demo = false;

    snapshot.capabilities = Capabilities {
        dpi: handle.supports(features::dpi::ID),
        report_rate: handle.supports(features::report_rate::ID)
            || handle.supports(features::report_rate::ID_EXTENDED),
        battery: handle.supports(features::battery::ID_UNIFIED)
            || handle.supports(features::battery::ID_LEVEL_STATUS)
            || handle.supports(features::battery::ID_VOLTAGE),
        lighting: handle.supports(features::lighting::ID_COLOR_LED_EFFECTS)
            || handle.supports(features::lighting::ID_RGB_EFFECTS),
        onboard_memory: handle.supports(0x8100),
        per_key: handle.supports(features::per_key::ID) && snapshot.kind == DeviceKind::Keyboard,
        // Done in software (gamemode.rs), so any keyboard can have it.
        game_mode: snapshot.kind == DeviceKind::Keyboard,
        wheel: false,
        g_keys: read_gkey_count(handle),
        m_keys: handle.supports(features::mkeys::ID),
        aula: false,
        jbl: false,
        aula_receiver: false,
    };

    read_dynamic_state(handle, snapshot);
}

/// How many G-keys `0x8010` reports, or 0 without the feature.
fn read_gkey_count(handle: &mut Handle) -> u8 {
    if !handle.supports(features::gkeys::ID) {
        return 0;
    }
    handle
        .feature_index(features::gkeys::ID)
        .and_then(|idx| handle.call(idx, features::gkeys::FN_GET_COUNT, &[], ReportKind::Long))
        .map(|r| r.param(0))
        .unwrap_or_else(|e| {
            log::warn!("G-key count not read: {e}");
            0
        })
}

/// The parts that change while the device is plugged in.
fn read_dynamic_state(handle: &mut Handle, snapshot: &mut DeviceSnapshot) {
    if handle.supports(features::onboard::ID) {
        snapshot.onboard_mode = features::read_onboard_mode(handle).ok().map(|m| m == features::onboard::MODE_ONBOARD);
    }
    snapshot.last_error = None;

    if snapshot.capabilities.battery {
        match features::read_battery(handle) {
            Ok(b) => snapshot.battery = Some(b),
            Err(e) => log::debug!("battery read failed for {}: {e}", snapshot.name),
        }
    }
    if snapshot.capabilities.dpi {
        match features::read_dpi(handle, 0) {
            Ok(d) => snapshot.dpi = Some(d),
            Err(e) => log::debug!("dpi read failed for {}: {e}", snapshot.name),
        }
    }
    if snapshot.capabilities.report_rate {
        match features::read_report_rate(handle) {
            Ok(r) => snapshot.report_rate = Some(r),
            Err(e) => log::debug!("report rate read failed for {}: {e}", snapshot.name),
        }
    }
    if snapshot.capabilities.lighting {
        snapshot.lighting_zones = features::lighting_zone_count(handle).unwrap_or(1);
    }
}

fn rx_battery(b: crate::aula_rx::Battery) -> BatteryState {
    BatteryState {
        percentage: b.level,
        approximate: false,
        status: if b.charging { features::ChargeStatus::Charging } else { features::ChargeStatus::Discharging },
        charge_level: None,
        level_count: None,
        voltage_mv: None,
    }
}

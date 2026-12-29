//! Profile storage.
//!
//! G HUB keys settings on an application ("Desktop", a game, …). We mirror that:
//! a profile holds one [`DeviceProfile`] per device id, and the active profile is
//! what the UI edits. Everything lives in a single JSON file under the user's
//! config directory so it is trivial to inspect, back up or hand-edit.

use std::fs;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::hidpp::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightingSettings {
    /// `off` | `fixed` | `breathing` | `cycle` | `wave` | `ripple` |
    /// `screen` | `audio`
    pub effect: String,
    /// `#rrggbb`
    pub color: String,
    pub brightness: u8,
    pub rate_ms: u16,
    /// Parameters of a software effect (`screen` / `audio`), run by the app.
    #[serde(default)]
    pub software: Option<crate::lightsync::SoftwareEffect>,
    /// Colour wave direction code (1 = horizontal).
    #[serde(default)]
    pub direction: Option<u8>,
}

impl Default for LightingSettings {
    fn default() -> Self {
        LightingSettings {
            effect: "fixed".into(),
            color: "#00b8fc".into(),
            brightness: 100,
            rate_ms: 5000,
            software: None,
            direction: None,
        }
    }
}

/// A macro the user has recorded. Stored here rather than on the device, so
/// OpenGHub can rebuild the device's macro sector from scratch every time and
/// never leaves orphaned macros behind.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroDef {
    pub id: String,
    pub name: String,
    /// What the device plays: the flattened sequence.
    pub steps: Vec<crate::hidpp::onboard::MacroStep>,
    /// G HUB's macro type: `noRepeat`, `repeatWhileHolding`, `toggle` or
    /// `sequence`. Only affects how the editor presents the steps; the device
    /// always receives `steps`.
    #[serde(default)]
    pub kind: Option<String>,
    /// Sequence macros keep their three sections for editing.
    #[serde(default)]
    pub sections: Option<MacroSections>,
    #[serde(default)]
    pub use_standard_delays: Option<bool>,
    #[serde(default)]
    pub standard_delay_ms: Option<u32>,
    #[serde(default)]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MacroSections {
    #[serde(default)]
    pub on_press: Vec<crate::hidpp::onboard::MacroStep>,
    #[serde(default)]
    pub while_holding: Vec<crate::hidpp::onboard::MacroStep>,
    #[serde(default)]
    pub on_release: Vec<crate::hidpp::onboard::MacroStep>,
}

/// A zone glow's placement on the artwork, 0-1 in each axis.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZonePosition {
    pub x: f32,
    pub y: f32,
    /// Blob radius as a fraction of the art width.
    pub r: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    /// Physical control id, e.g. `button-4`.
    pub control: String,
    /// Command category: `command` | `key` | `action` | `macro` | `system`.
    pub category: String,
    pub label: String,
    /// Payload interpreted by the category, e.g. a keysym name.
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceProfile {
    /// DPI stages shown on the sensitivity screen, in ascending order.
    #[serde(default)]
    pub dpi_stages: Vec<u16>,
    #[serde(default)]
    pub active_stage: usize,
    /// G HUB's "DPI shift" speed: the stage a DPI-shift button jumps to while
    /// held. `None` when no stage is marked.
    #[serde(default)]
    pub shift_stage: Option<usize>,
    #[serde(default)]
    pub report_rate_hz: Option<u32>,
    /// Fallback used for devices with a single zone, and as the seed for new
    /// zones. Kept separate from `lighting_zones` so older configs still load.
    #[serde(default)]
    pub lighting: Option<LightingSettings>,
    /// Per-zone settings, keyed by zone index as a string (JSON object keys).
    #[serde(default)]
    pub lighting_zones: std::collections::HashMap<String, LightingSettings>,
    /// HID++ location names per zone index (`["Primary", "Logo"]`), cached from
    /// the device so the dashboard can draw per-zone lighting without asking
    /// the hardware for every card.
    #[serde(default)]
    pub zone_names: Vec<String>,
    /// Where each zone's glow sits on this device's artwork, as fractions of the
    /// art box. Only the user can know this: the device reports no position, and
    /// a different product photo moves everything.
    #[serde(default)]
    pub zone_positions: std::collections::HashMap<String, ZonePosition>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
    /// Recorded macros, referenced by assignments whose category is `macro`.
    #[serde(default)]
    pub macros: Vec<MacroDef>,
    /// Steering wheel settings, for wheels.
    #[serde(default)]
    pub wheel: Option<crate::wheel::WheelSettings>,
    /// Freestyle colours by LED id (as a string key), `#rrggbb`. Shown when
    /// a zone's effect is `freestyle`; keys not listed are off.
    #[serde(default)]
    pub per_key: std::collections::HashMap<String, String>,
    /// Game Mode: HID keyboard usages to disable while it is on. `None` means
    /// G HUB's default, the Windows and Menu keys.
    #[serde(default)]
    pub game_mode_keys: Option<Vec<u8>>,
    /// The keyboard animation, shown when a zone's effect is `animation`.
    #[serde(default)]
    pub animation: Option<crate::animation::Animation>,
    /// Command lighting colours chosen by the user, by command group; an
    /// empty string is G HUB's NO COLOR. Groups not listed use the game's own.
    #[serde(default)]
    pub command_colors: std::collections::HashMap<String, String>,
    /// AULA keyboards: the lighting for this profile, every field filled in.
    #[serde(default)]
    pub aula_lighting: Option<crate::aula::LightingRequest>,
    /// JBL headsets: the lighting for this profile.
    #[serde(default)]
    pub jbl_lighting: Option<crate::jbl::Lighting>,
    /// Headsets equalized on the PC: the equalizer for this profile.
    #[serde(default)]
    pub equalizer: Option<crate::equalizer::EqSettings>,
}

/// Copies the fields of one lockable feature from `from` into `to`.
pub fn copy_feature(from: &DeviceProfile, to: &mut DeviceProfile, feature: &str) {
    match feature {
        "lighting" => {
            to.lighting = from.lighting.clone();
            to.lighting_zones = from.lighting_zones.clone();
            to.per_key = from.per_key.clone();
            to.animation = from.animation.clone();
            to.command_colors = from.command_colors.clone();
            to.aula_lighting = from.aula_lighting.clone();
            to.jbl_lighting = from.jbl_lighting.clone();
        }
        "assignments" => {
            to.assignments = from.assignments.clone();
            to.macros = from.macros.clone();
        }
        "dpi" => {
            to.dpi_stages = from.dpi_stages.clone();
            to.active_stage = from.active_stage;
            to.shift_stage = from.shift_stage;
            to.report_rate_hz = from.report_rate_hz;
        }
        "gamemode" => to.game_mode_keys = from.game_mode_keys.clone(),
        _ => {}
    }
}

impl Config {
    /// A per-device value from the active profile, or from the desktop
    /// default when the active profile has none, as a new G HUB profile
    /// starts from the default's settings.
    pub fn device_setting<T>(&self, device_id: &str, pick: impl Fn(&DeviceProfile) -> Option<T>) -> Option<T> {
        let get = |id: &str| self.profiles.iter().find(|p| p.id == id).and_then(|p| p.devices.get(device_id)).and_then(&pick);
        get(&self.active_profile).or_else(|| get("default"))
    }

    /// Changes a per-device value in the active profile.
    pub fn set_device_setting(&mut self, device_id: &str, change: impl FnOnce(&mut DeviceProfile)) {
        let active = self.active_profile.clone();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == active) {
            change(p.devices.entry(device_id.to_string()).or_default());
        }
        self.propagate_locks(device_id, &active);
    }

    /// The JBL lighting for this profile; before lighting followed profiles
    /// it was kept per headset, which still counts as the fallback.
    pub fn jbl_lighting(&self, device_id: &str) -> Option<crate::jbl::Lighting> {
        self.device_setting(device_id, |d| d.jbl_lighting.clone()).or_else(|| self.settings.jbl_lighting.get(device_id).cloned())
    }

    /// The equalizer for this profile, with the same fallback.
    pub fn equalizer(&self, device_id: &str) -> Option<crate::equalizer::EqSettings> {
        self.device_setting(device_id, |d| d.equalizer.clone()).or_else(|| self.settings.equalizer.get(device_id).cloned())
    }

    /// Spreads the locked features of `device_id` from profile `source` to
    /// every other profile, creating the device entry where missing.
    pub fn propagate_locks(&mut self, device_id: &str, source: &str) {
        let Some(features) = self.settings.locks.get(device_id).cloned() else { return };
        if features.is_empty() {
            return;
        }
        let Some(from) = self.profiles.iter().find(|p| p.id == source).and_then(|p| p.devices.get(device_id)).cloned() else {
            return;
        };
        for p in self.profiles.iter_mut().filter(|p| p.id != source) {
            let to = p.devices.entry(device_id.to_string()).or_default();
            for f in &features {
                copy_feature(&from, to, f);
            }
        }
    }
}

/// Keys Game Mode always disables when nothing else is chosen: both Windows
/// keys and the Menu key, as in G HUB.
pub const GAME_MODE_DEFAULT_KEYS: [u8; 3] = [0xe3, 0xe7, 0x65];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// `desktop` | `game` | `app` — drives the icon in the profile picker.
    pub kind: String,
    /// Application id from Logitech's database. When that game is detected
    /// running, this profile is activated automatically.
    #[serde(default)]
    pub application_id: Option<String>,
    /// Poster for the picker, cached from the database at bind time.
    #[serde(default)]
    pub poster_url: Option<String>,
    /// A disabled game never has its profile activated, even when detected.
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub devices: std::collections::HashMap<String, DeviceProfile>,
    /// Lua script run while this profile is active (G HUB's Scripting).
    #[serde(default)]
    pub script: Option<String>,
}

impl Profile {
    fn desktop_default() -> Self {
        Profile {
            id: "default".into(),
            name: "Desktop: Default".into(),
            kind: "desktop".into(),
            application_id: None,
            poster_url: None,
            disabled: false,
            devices: Default::default(),
            script: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Off unless asked for: a window that never appears reads as a crash.
    /// The autostart entry passes `--minimized` instead, so a login starts in
    /// the tray whatever this says.
    #[serde(default)]
    pub start_minimised: bool,
    #[serde(default = "default_true")]
    pub show_battery_notifications: bool,
    /// Desktop notifications about restored or failed device settings while
    /// the window is hidden.
    #[serde(default = "default_true")]
    pub show_activity_notifications: bool,
    #[serde(default = "default_battery_warning")]
    pub battery_warning: u8,
    #[serde(default = "default_battery_critical")]
    pub battery_critical: u8,
    #[serde(default = "default_poll_secs")]
    pub battery_poll_seconds: u64,
    #[serde(default)]
    pub illumination_follows_profile: bool,
    /// Switch profiles automatically when a bound game starts or stops.
    #[serde(default = "default_true")]
    pub auto_switch_profiles: bool,
    /// Fetch a device's render and layout from Logitech's CDN on first sight,
    /// as G HUB does. Only possible once a depository has been imported.
    #[serde(default = "default_true")]
    pub auto_fetch_artwork: bool,
    /// The profile used when no bound game is running — G HUB's "persistent
    /// profile". Defaults to the Desktop profile.
    #[serde(default = "default_profile_id")]
    pub persistent_profile: String,
    /// Base URL of the community profile repository (raw file access).
    #[serde(default = "default_community_repo")]
    pub community_repo: String,
    /// Name written into profiles the user shares.
    #[serde(default)]
    pub author_name: String,
    /// Run the userspace force-feedback driver for classic wheels, so games
    /// get force feedback without a kernel module.
    #[serde(default = "default_true")]
    pub wheel_driver: bool,
    /// The desktop portal's restore token for the screen sampler, so the
    /// "share your screen" dialog is shown once.
    #[serde(default)]
    pub screen_restore_token: Option<String>,
    /// Devices the user switched to on-board memory mode: they run their own
    /// stored profile and OpenGHub writes settings into it instead of driving
    /// them live.
    #[serde(default)]
    pub onboard_mode_devices: Vec<String>,
    /// Keyboards with Game Mode switched on.
    #[serde(default)]
    pub game_mode_devices: Vec<String>,
    /// G HUB's per-profile locks: device id → features (`lighting`,
    /// `assignments`, `dpi`, `gamemode`) kept the same in every profile.
    #[serde(default)]
    pub locks: std::collections::HashMap<String, Vec<String>>,
    /// Per-device settings that are not part of a profile (G HUB's device
    /// settings screen): power management, low-battery mode, button layout.
    #[serde(default)]
    pub device_settings: std::collections::HashMap<String, DeviceSettings>,
    /// Application id → the profile to activate for it, when a game has more
    /// than one (G HUB's "active for application"). Set when the user picks one.
    #[serde(default)]
    pub active_profile_per_app: std::collections::HashMap<String, String>,
    /// "Don't ask again" on the first-run device-permissions dialog.
    #[serde(default)]
    pub udev_setup_dismissed: bool,
    /// AULA keyboards: device id → effect colours. The board takes its colour
    /// table write-only, so the app keeps the copy it rewrites each time.
    #[serde(default)]
    pub aula_palettes: std::collections::HashMap<String, crate::aula::Palette>,
    /// AULA key maps and macros, per keyboard. Not per profile: each change
    /// is a write to the keyboard's non-volatile memory.
    #[serde(default)]
    pub aula_keymaps: std::collections::HashMap<String, crate::aula_keymap::Keymap>,
    /// Sound-reactive lighting per AULA keyboard (not per profile).
    #[serde(default)]
    pub aula_sound: std::collections::HashMap<String, crate::aula_fx::SoundSettings>,
    /// JBL headsets: device id → lighting. The headset cannot report its
    /// lighting and drops it when switched off, so the app keeps this copy
    /// and sends it again when the headset comes back.
    #[serde(default)]
    pub jbl_lighting: std::collections::HashMap<String, crate::jbl::Lighting>,
    /// Headsets equalized on the PC: device id → equalizer.
    #[serde(default)]
    pub equalizer: std::collections::HashMap<String, crate::equalizer::EqSettings>,
}

/// G HUB's per-device settings, kept outside the profiles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSettings {
    /// Minutes of inactivity before the device powers off; 0 = never / default.
    #[serde(default)]
    pub auto_sleep_min: u16,
    /// Minutes of inactivity before the lighting goes to sleep; 0 = default.
    #[serde(default)]
    pub inactivity_lighting_min: u16,
    /// Dim the lighting when the battery drops to `low_battery_threshold`.
    #[serde(default)]
    pub low_battery_mode: bool,
    #[serde(default = "default_low_threshold")]
    pub low_battery_threshold: u8,
    /// Brightness (0-100) used while in low-battery mode.
    #[serde(default)]
    pub low_battery_brightness: u8,
    /// Swap primary and secondary click.
    #[serde(default)]
    pub left_handed: bool,
}

fn default_low_threshold() -> u8 {
    15
}

fn default_community_repo() -> String {
    crate::community::DEFAULT_REPO.into()
}

fn default_profile_id() -> String {
    "default".into()
}

fn default_true() -> bool {
    true
}
fn default_battery_warning() -> u8 {
    20
}

fn default_battery_critical() -> u8 {
    10
}

fn default_poll_secs() -> u64 {
    60
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            start_minimised: false,
            show_battery_notifications: true,
            show_activity_notifications: true,
            battery_warning: default_battery_warning(),
            battery_critical: default_battery_critical(),
            battery_poll_seconds: default_poll_secs(),
            illumination_follows_profile: false,
            auto_switch_profiles: true,
            auto_fetch_artwork: true,
            persistent_profile: "default".into(),
            community_repo: crate::community::DEFAULT_REPO.into(),
            author_name: String::new(),
            wheel_driver: true,
            screen_restore_token: None,
            onboard_mode_devices: Vec::new(),
            game_mode_devices: Vec::new(),
            locks: Default::default(),
            device_settings: Default::default(),
            active_profile_per_app: Default::default(),
            udev_setup_dismissed: false,
            aula_palettes: Default::default(),
            aula_keymaps: Default::default(),
            aula_sound: Default::default(),
            jbl_lighting: Default::default(),
            equalizer: Default::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub profiles: Vec<Profile>,
    pub active_profile: String,
    #[serde(default)]
    pub settings: Settings,
    /// Games the user added to the library by hand (any executable).
    #[serde(default)]
    pub manual_games: Vec<crate::games::ManualGame>,
}

pub struct GameBindings {
    pub profiles: std::collections::HashMap<String, String>,
    pub manual: Vec<crate::games::ManualGame>,
    pub persistent: Option<String>,
    pub enabled: bool,
}

impl GameBindings {
    pub fn target(&self, application: Option<&str>) -> Option<&String> {
        if !self.enabled {
            return None;
        }
        application.and_then(|id| self.profiles.get(id)).or(self.persistent.as_ref())
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            profiles: vec![Profile::desktop_default()],
            active_profile: "default".into(),
            settings: Settings::default(),
            manual_games: Vec::new(),
        }
    }
}

pub struct Store {
    path: PathBuf,
    config: Mutex<Config>,
    load_error: Option<String>,
}

impl Store {
    pub fn load() -> Self {
        Self::load_from(config_path())
    }

    fn load_from(path: PathBuf) -> Self {
        let loaded = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.to_string()),
        };
        let (config, load_error) = match loaded {
            Ok(config) => (config, None),
            Err(e) => {
                let message = format!("Could not load {}: {e}. Restore the file and restart OpenGHub to save changes.", path.display());
                log::error!("{message}");
                (Config::default(), Some(message))
            }
        };
        Store { path, config: Mutex::new(config), load_error }
    }

    pub fn ensure_loaded(&self) -> Result<(), Error> {
        match &self.load_error {
            Some(message) => Err(Error::other(message.clone())),
            None => Ok(()),
        }
    }

    /// Copy only detection inputs. Never hold the config lock while scanning /proc.
    pub fn game_bindings(&self) -> GameBindings {
        let cfg = self.config.lock();
        let mut profiles = std::collections::HashMap::new();
        let mut persistent = None;
        for p in cfg.profiles.iter().filter(|p| !p.disabled) {
            if p.id == cfg.settings.persistent_profile || (persistent.is_none() && p.id == "default") {
                persistent = Some(p.id.clone());
            }
            if let Some(app) = &p.application_id {
                if !profiles.contains_key(app) || cfg.settings.active_profile_per_app.get(app) == Some(&p.id) {
                    profiles.insert(app.clone(), p.id.clone());
                }
            }
        }
        GameBindings {
            profiles,
            manual: cfg.manual_games.clone(),
            persistent,
            enabled: cfg.settings.auto_switch_profiles,
        }
    }

    pub fn battery_thresholds(&self) -> Option<(u8, u8)> {
        let cfg = self.config.lock();
        let settings = &cfg.settings;
        let low = settings.battery_warning.clamp(10, 50);
        let critical = settings.battery_critical.clamp(5, low - 5);
        settings.show_battery_notifications.then_some((low, critical))
    }

    pub fn get(&self) -> Config {
        self.config.lock().clone()
    }

    pub fn replace(&self, config: Config) -> Result<Config, Error> {
        self.update(|current| {
            *current = config;
            current.clone()
        })
    }

    pub fn update<T>(&self, f: impl FnOnce(&mut Config) -> T) -> Result<T, Error> {
        self.ensure_loaded()?;
        let mut current = self.config.lock();
        let mut next = current.clone();
        let result = f(&mut next);
        self.persist(&next)?;
        *current = next;
        Ok(result)
    }

    pub fn restore_profiles(&self, backup: crate::profile_backup::ProfileBackup) -> Result<(Config, PathBuf), Error> {
        self.ensure_loaded()?;
        let mut current = self.config.lock();
        let dir = self.path.with_file_name("backups");
        fs::create_dir_all(&dir).map_err(|e| Error::other(e.to_string()))?;
        let recovery = tempfile::Builder::new()
            .prefix("before-restore-")
            .suffix(".json")
            .tempfile_in(dir)
            .map_err(|e| Error::other(e.to_string()))?
            .into_temp_path();
        crate::profile_backup::ProfileBackup::from_config(&current).save(&recovery)?;
        let path = recovery.keep().map_err(|e| Error::other(e.to_string()))?;
        let mut next = current.clone();
        backup.apply(&mut next);
        self.persist(&next)?;
        *current = next.clone();
        Ok((next, path))
    }

    pub fn device_profile(&self, device_id: &str) -> DeviceProfile {
        let cfg = self.config.lock();
        cfg.profiles
            .iter()
            .find(|p| p.id == cfg.active_profile)
            .and_then(|p| p.devices.get(device_id))
            .cloned()
            .unwrap_or_default()
    }

    /// Writes atomically — a truncated config on a crash would lose every profile.
    fn persist(&self, cfg: &Config) -> Result<(), Error> {
        let text = serde_json::to_string_pretty(cfg)
            .map_err(|e| Error::other(format!("could not serialise config: {e}")))?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| Error::other(format!("could not create {}: {e}", dir.display())))?;
        }
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, text)
            .map_err(|e| Error::other(format!("could not write {}: {e}", tmp.display())))?;
        fs::rename(&tmp, &self.path)
            .map_err(|e| Error::other(format!("could not replace {}: {e}", self.path.display())))?;
        Ok(())
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }
}

/// `$XDG_CONFIG_HOME/openghub/config.json`, per the XDG base directory spec.
fn config_path() -> PathBuf {
    directories::ProjectDirs::from("com", "openghub", "OpenGHub")
        .map(|d| d.config_dir().join("config.json"))
        .unwrap_or_else(|| PathBuf::from("openghub-config.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_restore_preserves_machine_settings_and_keeps_a_recovery_copy() {
        use crate::profile_backup::ProfileBackup;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::load_from(dir.path().join("config.json"));
        store.update(|c| {
            c.settings.screen_restore_token = Some("local-only".into());
            c.profiles[0].script = Some("example".into());
        }).unwrap();
        let path = dir.path().join("export.json");
        ProfileBackup::from_config(&store.get()).save(&path).unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("local-only"));
        store.update(|c| {
            c.profiles[0].name = "Newer".into();
            c.settings.author_name = "Local".into();
        }).unwrap();
        let backup = ProfileBackup::parse(&text).unwrap();
        assert_eq!(backup.summary(), (1, 1));
        let (restored, recovery) = store.restore_profiles(backup).unwrap();
        assert_eq!(restored.settings.author_name, "Local");
        assert_eq!(restored.profiles[0].name, "Desktop: Default");
        let prior = ProfileBackup::parse(&fs::read_to_string(recovery).unwrap()).unwrap();
        store.restore_profiles(prior).unwrap();
        assert_eq!(Store::load_from(store.path().clone()).get().profiles[0].name, "Newer");
    }

    #[test]
    fn invalid_backups_are_rejected_before_restore() {
        use crate::profile_backup::ProfileBackup;
        let backup = ProfileBackup::from_config(&Config::default());
        let mut value = serde_json::to_value(backup).unwrap();
        value["activeProfile"] = "missing".into();
        assert!(ProfileBackup::parse(&value.to_string()).is_err());
        value["activeProfile"] = "default".into();
        value["profiles"] = serde_json::json!([value["profiles"][0], value["profiles"][0]]);
        assert!(ProfileBackup::parse(&value.to_string()).is_err());
        assert!(ProfileBackup::parse("{}").is_err());
    }

    #[test]
    fn failed_save_preserves_memory_and_unreadable_config_is_protected() {
        let dir = std::env::temp_dir().join(format!("openghub-save-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let store = Store::load_from(path.clone());
        store.update(|cfg| cfg.active_profile = "original".into()).unwrap();
        let tmp = path.with_extension("json.tmp");
        fs::create_dir(&tmp).unwrap();
        assert!(store.update(|cfg| cfg.active_profile = "changed".into()).is_err());
        assert_eq!(store.get().active_profile, "original");
        assert_eq!(Store::load_from(path.clone()).get().active_profile, "original");
        fs::remove_dir(tmp).unwrap();

        fs::write(&path, b"invalid JSON").unwrap();
        let store = Store::load_from(path.clone());
        assert!(store.replace(Config::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"invalid JSON");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_updates_preserve_all_profiles_on_disk() {
        let dir = std::env::temp_dir().join(format!("openghub-concurrency-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let store = Store::load_from(path.clone());
        std::thread::scope(|scope| {
            for i in 0..8 {
                let store = &store;
                scope.spawn(move || {
                    let mut profile = Profile::desktop_default();
                    profile.id = format!("profile-{i}");
                    store.update(|cfg| cfg.profiles.push(profile)).unwrap();
                });
            }
        });
        let saved = Store::load_from(path).get();
        for i in 0..8 {
            assert!(saved.profiles.iter().any(|p| p.id == format!("profile-{i}")));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_game_profile_falls_back_to_the_default_until_it_has_its_own() {
        let mut cfg = Config::default();
        let mut game = cfg.profiles[0].clone();
        game.id = "game".into();
        game.devices.clear();
        cfg.profiles.push(game);
        let dev = "0ecb:2088:jbl";
        let footsteps = crate::equalizer::EqSettings { enabled: true, preset: "footsteps".into(), gains: crate::equalizer::PRESETS[2].gains };
        cfg.set_device_setting(dev, |d| d.equalizer = Some(crate::equalizer::EqSettings::default()));
        cfg.active_profile = "game".into();
        assert_eq!(cfg.equalizer(dev), Some(crate::equalizer::EqSettings::default()), "inherits the default");
        cfg.set_device_setting(dev, |d| d.equalizer = Some(footsteps.clone()));
        assert_eq!(cfg.equalizer(dev), Some(footsteps));
        cfg.active_profile = "default".into();
        assert_eq!(cfg.equalizer(dev), Some(crate::equalizer::EqSettings::default()), "the default keeps its own");
    }

    #[test]
    fn headset_settings_from_before_profiles_still_count() {
        let mut cfg = Config::default();
        let dev = "0ecb:2088:jbl";
        assert_eq!(cfg.jbl_lighting(dev), None);
        cfg.settings.jbl_lighting.insert(dev.into(), crate::jbl::Lighting::default());
        assert_eq!(cfg.jbl_lighting(dev), Some(crate::jbl::Lighting::default()));
    }

    #[test]
    fn locked_features_spread_to_every_profile() {
        let mut cfg = Config::default();
        let mut game = cfg.profiles[0].clone();
        game.id = "game".into();
        game.devices.clear();
        cfg.profiles.push(game);
        let dev = "046d:c33e:255";
        cfg.profiles[0].devices.insert(dev.into(), DeviceProfile { dpi_stages: vec![800], game_mode_keys: Some(vec![0x39]), ..Default::default() });
        cfg.settings.locks.insert(dev.into(), vec!["gamemode".into()]);
        cfg.propagate_locks(dev, "default");
        let other = &cfg.profiles[1].devices[dev];
        assert_eq!(other.game_mode_keys, Some(vec![0x39]));
        // Unlocked features stay per profile.
        assert!(other.dpi_stages.is_empty());
    }

    #[test]
    fn default_config_has_desktop_profile() {
        let cfg = Config::default();
        assert_eq!(cfg.active_profile, "default");
        assert_eq!(cfg.profiles[0].name, "Desktop: Default");
    }

    #[test]
    fn config_round_trips_through_json() {
        let mut cfg = Config::default();
        cfg.profiles[0].devices.insert(
            "046d:c08b:255".into(),
            DeviceProfile {
                dpi_stages: vec![400, 800, 1600],
                active_stage: 1,
                shift_stage: Some(0),
                report_rate_hz: Some(1000),
                lighting: Some(LightingSettings::default()),
                lighting_zones: Default::default(),
                zone_positions: Default::default(),
                zone_names: vec![],
                assignments: vec![],
                macros: vec![],
                wheel: None,
                per_key: Default::default(),
                game_mode_keys: None,
                animation: None,
                command_colors: Default::default(),
                aula_lighting: None,
                jbl_lighting: None,
                equalizer: None,
            },
        );
        let text = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        let profile = &back.profiles[0].devices["046d:c08b:255"];
        assert_eq!(profile.dpi_stages, vec![400, 800, 1600]);
        assert_eq!(profile.active_stage, 1);
        assert_eq!(profile.shift_stage, Some(0));
    }

    #[test]
    fn per_zone_lighting_round_trips() {
        let mut profile = DeviceProfile::default();
        profile.lighting_zones.insert("0".into(), LightingSettings::default());
        profile.lighting_zones.insert(
            "1".into(),
            LightingSettings { color: "#ff0080".into(), ..LightingSettings::default() },
        );
        let text = serde_json::to_string(&profile).unwrap();
        let back: DeviceProfile = serde_json::from_str(&text).unwrap();
        assert_eq!(back.lighting_zones.len(), 2);
        assert_eq!(back.lighting_zones["1"].color, "#ff0080");
    }

    #[test]
    fn configs_without_zone_lighting_still_load() {
        // Anything written before per-zone support must keep working.
        let json = r##"{"dpiStages":[800],"activeStage":0,"lighting":{"effect":"fixed","color":"#00b5e2","brightness":100,"rateMs":5000}}"##;
        let profile: DeviceProfile = serde_json::from_str(json).unwrap();
        assert!(profile.lighting_zones.is_empty());
        assert_eq!(profile.lighting.unwrap().color, "#00b5e2");
    }

    #[test]
    fn missing_optional_fields_use_defaults() {
        let json = r#"{"profiles":[],"activeProfile":"x"}"#;
        let cfg: Config = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.settings.battery_poll_seconds, 60);
        assert!(cfg.settings.show_battery_notifications);
        assert_eq!(cfg.settings.battery_warning, 20);
        assert_eq!(cfg.settings.battery_critical, 10);
    }
}

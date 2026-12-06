//! Equalizer for headsets whose vendor app does the equalizing on the PC
//! (JBL's QuantumENGINE sends nothing to the headset for it).
//!
//! The equalizer is a PipeWire filter-chain: OpenGHub starts a small
//! `pipewire -c <config>` client that adds an output named after the headset
//! with "(EQ)" behind it. Sound sent to that output runs through ten biquad
//! bands and then on to the headset. Gains change live through `pw-cli`, so
//! dragging a band does not restart anything. Only filters built into
//! PipeWire are used, so nothing extra has to be installed.
//!
//! When the headset was the default output, the EQ output takes its place
//! while the equalizer is on, and hands it back when it is switched off.

use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Band centres in Hz, an octave apart, as graphic equalizers lay them out.
pub const BANDS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// Boost and cut limit per band, in dB.
pub const MAX_GAIN: f32 = 12.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqSettings {
    pub enabled: bool,
    /// The preset the gains came from, or "custom" once a band is moved.
    pub preset: String,
    /// dB per band, -12 to +12.
    pub gains: [f32; 10],
}

impl Default for EqSettings {
    fn default() -> Self {
        EqSettings { enabled: false, preset: "flat".into(), gains: [0.0; 10] }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// "general" (games, films, voice) or "music", for grouping in the UI.
    pub group: &'static str,
    pub gains: [f32; 10],
}

const G: &str = "general";
const M: &str = "music";

/// Bands: 31, 62, 125, 250, 500 Hz, 1, 2, 4, 8, 16 kHz. The music curves are
/// the usual genre shapes, kept within +6 dB so the pre-gain does not make
/// everything much quieter.
pub const PRESETS: [Preset; 14] = [
    Preset { id: "flat", name: "Flat", group: G, gains: [0.0; 10] },
    Preset { id: "bass", name: "Bass boost", group: G, gains: [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    // Footsteps and reloads live around 2-4 kHz; the rumble below hides them.
    Preset { id: "footsteps", name: "Footsteps", group: G, gains: [-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 3.0, 4.0, 3.0, 1.0] },
    Preset { id: "voice", name: "Voice", group: G, gains: [-3.0, -2.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0, 0.0, -1.0] },
    Preset { id: "movies", name: "Movies", group: G, gains: [4.0, 3.0, 1.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 3.0] },
    Preset { id: "treble", name: "Treble boost", group: G, gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 4.0, 5.0] },
    Preset { id: "rock", name: "Rock", group: M, gains: [5.0, 4.0, 3.0, 1.0, -1.0, -1.0, 1.0, 3.0, 4.0, 4.0] },
    Preset { id: "pop", name: "Pop", group: M, gains: [-1.0, 0.0, 2.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0, -1.0] },
    Preset { id: "electronic", name: "Electronic", group: M, gains: [5.0, 4.0, 2.0, 0.0, -2.0, 1.0, 0.0, 2.0, 4.0, 5.0] },
    Preset { id: "hiphop", name: "Hip-hop", group: M, gains: [6.0, 5.0, 2.0, 3.0, -1.0, -1.0, 1.0, 0.0, 2.0, 3.0] },
    Preset { id: "jazz", name: "Jazz", group: M, gains: [3.0, 2.0, 1.0, 2.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0] },
    Preset { id: "classical", name: "Classical", group: M, gains: [4.0, 3.0, 2.0, 1.0, -1.0, -1.0, 0.0, 2.0, 3.0, 4.0] },
    Preset { id: "acoustic", name: "Acoustic", group: M, gains: [4.0, 3.0, 2.0, 1.0, 1.0, 1.0, 2.0, 3.0, 2.0, 1.0] },
    Preset { id: "loudness", name: "Loudness (low volume)", group: M, gains: [6.0, 4.0, 1.0, 0.0, -2.0, 0.0, -1.0, -3.0, 4.0, 2.0] },
];

/// The output's filter nodes: a pre-gain, then one biquad per band (a shelf
/// at each end, peaks in between).
fn band_label(i: usize) -> &'static str {
    match i {
        0 => "bq_lowshelf",
        9 => "bq_highshelf",
        _ => "bq_peaking",
    }
}

/// Linear pre-gain that leaves headroom for the largest boost, so a boosted
/// band does not clip.
fn preamp(gains: &[f32; 10]) -> f32 {
    let boost = gains.iter().copied().fold(0.0f32, f32::max);
    10f32.powf(-boost / 20.0)
}

fn clamp(gains: &[f32; 10]) -> [f32; 10] {
    gains.map(|g| if g.is_finite() { g.clamp(-MAX_GAIN, MAX_GAIN) } else { 0.0 })
}

/// The PipeWire client config for one EQ output.
///
/// The graph's input and output are named: the pre-gain is a mixer with
/// eight inputs, and left to guess, PipeWire wires none of them and the
/// output is silent.
fn config(node: &str, description: &str, target: &str, gains: &[f32; 10]) -> String {
    let mut nodes = format!(
        "          {{ type = builtin name = pre label = mixer control = {{ \"Gain 1\" = {:.4} }} }}\n",
        preamp(gains)
    );
    let mut links = String::from("          { output = \"pre:Out\" input = \"b0:In\" }\n");
    for (i, (freq, gain)) in BANDS.iter().zip(gains).enumerate() {
        let q = if i == 0 || i == 9 { 0.7 } else { 1.0 };
        nodes.push_str(&format!(
            "          {{ type = builtin name = b{i} label = {} control = {{ \"Freq\" = {freq:.1} \"Q\" = {q:.2} \"Gain\" = {gain:.2} }} }}\n",
            band_label(i)
        ));
        if i < 9 {
            links.push_str(&format!("          {{ output = \"b{i}:Out\" input = \"b{}:In\" }}\n", i + 1));
        }
    }
    let quote = |s: &str| s.replace('\\', "").replace('"', "");
    format!(
        r#"context.properties = {{ log.level = 0 }}
context.spa-libs = {{ audio.convert.* = audioconvert/libspa-audioconvert support.* = support/libspa-support }}
context.modules = [
  {{ name = libpipewire-module-rt flags = [ ifexists nofail ] }}
  {{ name = libpipewire-module-protocol-native }}
  {{ name = libpipewire-module-client-node }}
  {{ name = libpipewire-module-adapter }}
  {{ name = libpipewire-module-filter-chain
    args = {{
      node.description = "{desc}"
      media.name = "{desc}"
      filter.graph = {{
        nodes = [
{nodes}        ]
        inputs = [ "pre:In 1" ]
        outputs = [ "b9:Out" ]
        links = [
{links}        ]
      }}
      audio.channels = 2
      audio.position = [ FL FR ]
      capture.props = {{ node.name = "{node}" media.class = Audio/Sink }}
      playback.props = {{ node.name = "{node}.out" node.passive = true target.object = "{target}" }}
    }}
  }}
]
"#,
        desc = quote(description),
        node = quote(node),
        target = quote(target),
    )
}

fn pw_dump() -> Option<Vec<serde_json::Value>> {
    let out = Command::new("pw-dump").stderr(Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn node_props(o: &serde_json::Value) -> Option<&serde_json::Map<String, serde_json::Value>> {
    if o.get("type")?.as_str()? != "PipeWire:Interface:Node" {
        return None;
    }
    o.get("info")?.get("props")?.as_object()
}

/// The headset's own output: an audio sink whose name holds `pattern`.
pub fn find_sink(pattern: &str) -> Option<String> {
    pw_dump()?.iter().filter_map(node_props).find_map(|p| {
        let name = p.get("node.name")?.as_str()?;
        let class = p.get("media.class")?.as_str()?;
        (class == "Audio/Sink" && name.contains(pattern) && !name.starts_with("openghub_eq")).then(|| name.to_string())
    })
}

fn node_id(name: &str) -> Option<u64> {
    pw_dump()?.iter().find_map(|o| {
        let p = node_props(o)?;
        (p.get("node.name")?.as_str()? == name).then(|| o.get("id")?.as_u64()).flatten()
    })
}

fn default_sink() -> Option<String> {
    let out = Command::new("pactl").arg("get-default-sink").stderr(Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

fn set_default_sink(name: &str) {
    let _ = Command::new("pactl").args(["set-default-sink", name]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

struct Running {
    /// What the output is tuned to now.
    settings: EqSettings,
    child: Child,
    node: String,
    target: String,
    config: PathBuf,
}

/// The running EQ outputs, one per device.
#[derive(Default)]
pub struct Equalizer {
    running: Mutex<HashMap<String, Running>>,
}

impl Equalizer {
    /// The settings the equalizer runs with, `None` when it is off.
    pub fn current(&self, device_id: &str) -> Option<EqSettings> {
        if !self.is_running(device_id) {
            return None;
        }
        self.running.lock().get(device_id).map(|r| r.settings.clone())
    }

    pub fn is_running(&self, device_id: &str) -> bool {
        self.running.lock().get_mut(device_id).is_some_and(|r| matches!(r.child.try_wait(), Ok(None)))
    }

    /// Brings the EQ output for `device_id` in line with `settings`: starts
    /// it, retunes it live, or stops it. `sink_pattern` picks the headset's
    /// own output; `description` names the new one.
    pub fn apply(&self, device_id: &str, sink_pattern: &str, description: &str, settings: &EqSettings) -> Result<(), String> {
        if !settings.enabled {
            self.stop(device_id);
            return Ok(());
        }
        let gains = clamp(&settings.gains);
        if self.is_running(device_id) {
            let node = self.running.lock().get(device_id).map(|r| r.node.clone());
            if let Some(node) = node {
                set_gains(&node, &gains)?;
                if let Some(r) = self.running.lock().get_mut(device_id) {
                    r.settings = EqSettings { gains, ..settings.clone() };
                }
                return Ok(());
            }
        }
        self.stop(device_id);
        let target = find_sink(sink_pattern).ok_or("the headset's audio output was not found; is its dongle plugged in?")?;
        let slug: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let node = format!("openghub_eq_{slug}");
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("openghub");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{node}.conf"));
        std::fs::write(&path, config(&node, description, &target, &gains)).map_err(|e| e.to_string())?;
        let mut cmd = Command::new("pipewire");
        cmd.arg("-c").arg(&path).stdout(Stdio::null()).stderr(Stdio::null());
        // Goes away with the app, even if the app crashes.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = cmd.spawn().map_err(|e| format!("could not start PipeWire's filter: {e}"))?;
        let mut up = false;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(100));
            if node_id(&node).is_some() {
                up = true;
                break;
            }
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
        }
        if !up {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&path);
            return Err("PipeWire did not create the equalizer output".into());
        }
        if default_sink().as_deref() == Some(target.as_str()) {
            set_default_sink(&node);
        }
        log::info!("{device_id}: equalizer on, as {node} in front of {target}");
        let settings = EqSettings { gains, ..settings.clone() };
        self.running.lock().insert(device_id.to_string(), Running { settings, child, node, target, config: path });
        Ok(())
    }

    pub fn stop(&self, device_id: &str) {
        let Some(mut r) = self.running.lock().remove(device_id) else { return };
        if default_sink().as_deref() == Some(r.node.as_str()) {
            set_default_sink(&r.target);
        }
        let _ = r.child.kill();
        let _ = r.child.wait();
        let _ = std::fs::remove_file(&r.config);
        log::info!("{device_id}: equalizer off");
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self.running.lock().keys().cloned().collect();
        for id in ids {
            self.stop(&id);
        }
    }
}

/// Retunes a running EQ output without restarting it.
fn set_gains(node: &str, gains: &[f32; 10]) -> Result<(), String> {
    let id = node_id(node).ok_or("the equalizer output has gone")?;
    let mut params = format!("\"pre:Gain 1\" {:.4}", preamp(gains));
    for (i, g) in gains.iter().enumerate() {
        params.push_str(&format!(" \"b{i}:Gain\" {g:.2}"));
    }
    let status = Command::new("pw-cli")
        .args(["set-param", &id.to_string(), "Props", &format!("{{ params = [ {params} ] }}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    status.success().then_some(()).ok_or_else(|| "pw-cli could not change the equalizer".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_stay_within_the_band_limits() {
        for p in PRESETS {
            assert!(p.gains.iter().all(|g| g.abs() <= MAX_GAIN), "{}", p.name);
        }
        assert_eq!(PRESETS[0].id, "flat");
    }

    #[test]
    fn preamp_leaves_room_for_the_largest_boost() {
        assert_eq!(preamp(&[0.0; 10]), 1.0);
        let mut g = [0.0; 10];
        g[3] = 6.0;
        g[5] = -9.0;
        assert!((preamp(&g) - 0.501).abs() < 0.01);
    }

    #[test]
    fn gains_are_clamped_and_nan_becomes_flat() {
        let mut g = [0.0; 10];
        g[0] = 40.0;
        g[1] = f32::NAN;
        g[2] = -40.0;
        let c = clamp(&g);
        assert_eq!((c[0], c[1], c[2]), (MAX_GAIN, 0.0, -MAX_GAIN));
    }

    #[test]
    fn config_chains_every_band_and_cannot_be_broken_by_quotes() {
        let c = config("openghub_eq_x", "JBL \"Quantum\" 910 (EQ)", "alsa_output.x", &[1.0; 10]);
        assert!(c.contains("label = bq_lowshelf") && c.contains("label = bq_highshelf"));
        assert_eq!(c.matches("label = bq_peaking").count(), 8);
        assert!(c.contains("{ output = \"b8:Out\" input = \"b9:In\" }"));
        assert!(c.contains("inputs = [ \"pre:In 1\" ]") && c.contains("outputs = [ \"b9:Out\" ]"));
        assert!(c.contains("node.description = \"JBL Quantum 910 (EQ)\""));
        assert!(c.contains("target.object = \"alsa_output.x\""));
    }
}

//! Sound-reactive lighting for the AULA F75: the system audio, analysed on
//! the host, painted onto the keys as live (`0x08`) frames. Live frames are
//! volatile, so streaming them does not wear the keyboard's flash; once the
//! effect stops, the profile's own lighting is written back.
//!
//! Cable only: over the 2.4 GHz receiver live frames arrive late and out of
//! order.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::Manager;

use crate::aula::{self, KeyColours};
use crate::hidpp::{Error, Result};
use crate::lightsync::{parse_hex, AudioLevels, AudioSource, BANDS};
use crate::state::DeviceManager;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SoundStyle {
    /// The whole keyboard takes the music's colour and loudness.
    #[default]
    Pulse,
    /// Each column is a frequency band, lit from the bottom row up.
    Bars,
    /// The loudness travels from the centre out to both edges.
    Wave,
    /// Each bass hit sends a ring out from the centre.
    Beat,
    /// A volume bar from left to right.
    Meter,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColourMode {
    /// Bass, mids and treble colours.
    #[default]
    Bands,
    /// Hues across the keyboard, slowly turning.
    Rainbow,
    /// Green, yellow, red by height, like a VU meter.
    Level,
    /// The bass colour only.
    Single,
    /// Red to yellow by height.
    Fire,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundSettings {
    pub enabled: bool,
    pub style: SoundStyle,
    pub colour_mode: ColourMode,
    /// Colours for bass, mids and treble, as `#rrggbb`.
    pub low: String,
    pub mid: String,
    pub high: String,
    /// 0–100.
    pub sensitivity: u8,
    /// 0–100.
    pub brightness: u8,
    /// How fast lit keys fall back, 0 (slow) – 100 (instant).
    pub decay: u8,
    /// A marker at the highest point of each bar for a moment (Spectrum, Meter).
    pub peaks: bool,
    /// Bass in the middle of the spectrum, treble at both edges.
    pub mirror: bool,
    /// Colour of the keys the effect leaves dark; none keeps them off.
    pub background: Option<String>,
}

impl Default for SoundSettings {
    fn default() -> Self {
        SoundSettings {
            enabled: false,
            style: SoundStyle::Pulse,
            colour_mode: ColourMode::Bands,
            low: "#ff0040".into(),
            mid: "#00ff80".into(),
            high: "#4060ff".into(),
            sensitivity: 50,
            brightness: 100,
            decay: 50,
            peaks: false,
            mirror: false,
            background: None,
        }
    }
}

/// Rows of the LED matrix (LED index = 6 · column + row, row 0 on top).
const ROWS: u8 = 6;
/// Columns of the matrix (LEDs 0–89).
const COLS: usize = 15;
const CENTRE: f32 = (COLS - 1) as f32 / 2.0;
/// How long a peak marker stays before it falls, seconds.
const PEAK_HOLD: f32 = 0.6;

/// What the effect remembers between frames.
#[derive(Debug, Default)]
pub struct FxState {
    /// Seconds since the start.
    t: f32,
    /// Shown height per column, 0–1, after the fall.
    bars: [f32; COLS],
    /// Peak marker per column: height and seconds left before it falls.
    peaks: [(f32, f32); COLS],
    /// Shown loudness, 0–1.
    level: f32,
    level_peak: (f32, f32),
    /// Recent loudness, newest first, for the wave.
    history: std::collections::VecDeque<f32>,
    /// Age in seconds of each ring of the beat effect.
    rings: Vec<f32>,
    last_beat: Option<f32>,
    bass_avg: f32,
}

fn gain(s: &SoundSettings) -> f32 {
    0.4 + s.sensitivity.min(100) as f32 / 100.0 * 1.6
}

/// Falls towards `target` at the chosen speed; rises at once.
fn fall(shown: f32, target: f32, s: &SoundSettings, dt: f32) -> f32 {
    if target >= shown {
        return target;
    }
    let per_second = 0.6 + s.decay.min(100) as f32 / 100.0 * 9.4;
    (shown - per_second * dt).max(target)
}

fn peak(p: &mut (f32, f32), value: f32, dt: f32) {
    if value >= p.0 {
        *p = (value, PEAK_HOLD);
    } else if p.1 > 0.0 {
        p.1 -= dt;
    } else {
        p.0 = (p.0 - 1.2 * dt).max(value);
    }
}

fn hsv(h: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let (r, g, b) = match h as u32 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let mut out = [0u8; 3];
    for i in 0..3 {
        out[i] = (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    }
    out
}

fn scale(c: [u8; 3], k: f32) -> [u8; 3] {
    c.map(|v| (v as f32 * k.clamp(0.0, 1.0)).round() as u8)
}

/// Colour of a key: `x` is its place along the effect (0–1, such as the
/// column or the distance from the centre), `y` its height or strength (0–1).
fn paint(s: &SoundSettings, x: f32, y: f32, t: f32) -> [u8; 3] {
    let three = |x: f32| {
        let (l, m, h) = (parse_hex(&s.low), parse_hex(&s.mid), parse_hex(&s.high));
        if x < 0.5 { blend(l, m, x * 2.0) } else { blend(m, h, x * 2.0 - 1.0) }
    };
    match s.colour_mode {
        ColourMode::Bands => three(x),
        ColourMode::Rainbow => hsv(x * 0.8 + t * 0.08),
        ColourMode::Level => {
            let (g, yl, r) = ([0, 255, 40], [255, 200, 0], [255, 0, 0]);
            if y < 0.6 { blend(g, yl, y / 0.6) } else { blend(yl, r, (y - 0.6) / 0.4) }
        }
        ColourMode::Single => parse_hex(&s.low),
        ColourMode::Fire => {
            let (r, o, yl) = ([255, 0, 0], [255, 90, 0], [255, 220, 60]);
            if y < 0.5 { blend(r, o, y * 2.0) } else { blend(o, yl, y * 2.0 - 1.0) }
        }
    }
}

/// The band shown in column `col`.
fn band_of(col: usize, mirror: bool) -> usize {
    if mirror {
        let d = (col as f32 - CENTRE).abs() / CENTRE;
        ((d * (BANDS - 1) as f32).round() as usize).min(BANDS - 1)
    } else {
        col.min(BANDS - 1)
    }
}

/// One frame of the effect, `dt` seconds after the last.
pub fn frame(st: &mut FxState, levels: &AudioLevels, s: &SoundSettings, dt: f32) -> KeyColours {
    st.t += dt;
    let g = gain(s);
    let loud = (levels.rms * g).min(1.0);
    st.level = fall(st.level, loud, s, dt);
    peak(&mut st.level_peak, st.level, dt);
    for c in 0..COLS {
        let v = (levels.bands[band_of(c, s.mirror)] * g).min(1.0);
        st.bars[c] = fall(st.bars[c], v, s, dt);
        peak(&mut st.peaks[c], st.bars[c], dt);
    }
    st.history.push_front(st.level);
    st.history.truncate(COLS);
    // Beat: the bass jumps well above its running average.
    let bass = levels.low;
    let threshold = 0.65 - s.sensitivity.min(100) as f32 * 0.003;
    if bass > threshold && bass > st.bass_avg * 1.3 && st.last_beat.is_none_or(|b| st.t - b > 0.18) {
        st.rings.push(0.0);
        st.last_beat = Some(st.t);
    }
    st.bass_avg = st.bass_avg * 0.92 + bass * 0.08;
    for r in st.rings.iter_mut() {
        *r += dt;
    }
    st.rings.retain(|&r| r < 0.9);

    let background = s.background.as_deref().map(parse_hex);
    let bright = s.brightness.min(100) as f32 / 100.0;
    let mut out = KeyColours::new();
    for led in (0..aula::KEY_SLOTS as u8).filter(|&l| aula::is_key_led(l)) {
        let col = (led / ROWS) as usize;
        let up = (ROWS - 1 - led % ROWS) as f32; // 0 = bottom row
        let y = up / (ROWS - 1) as f32;
        let x = col as f32 / (COLS - 1) as f32;
        let dist = (col as f32 - CENTRE).abs() / CENTRE;
        let bar = |height: f32, marker: f32| -> Option<[u8; 3]> {
            let h = height * ROWS as f32;
            let lit = (h - up).clamp(0.0, 1.0);
            let mark = s.peaks && marker > 0.02 && ((marker * ROWS as f32).ceil() - 1.0).max(0.0) == up;
            if mark {
                Some(paint(s, x, y, st.t))
            } else if lit > 0.0 {
                Some(scale(paint(s, x, y, st.t), lit))
            } else {
                None
            }
        };
        let colour = match s.style {
            SoundStyle::Pulse => {
                // The loudest band picks the place on the colour scale.
                let (lo, mi, hi) = (levels.low, levels.mid, levels.high);
                let total = lo + mi + hi;
                let pos = if total > 1e-3 { (mi * 0.5 + hi) / total } else { 0.0 };
                (st.level > 0.01).then(|| scale(paint(s, pos, st.level, st.t), st.level))
            }
            SoundStyle::Bars => bar(st.bars[col], st.peaks[col].0),
            SoundStyle::Meter => {
                // Columns fill left to right; every row of a column together.
                let h = st.level * COLS as f32;
                let lit = (h - col as f32).clamp(0.0, 1.0);
                let mark = s.peaks && st.level_peak.0 > 0.02 && ((st.level_peak.0 * COLS as f32).ceil() as usize).saturating_sub(1) == col;
                if mark {
                    Some(paint(s, x, x, st.t))
                } else {
                    (lit > 0.0).then(|| scale(paint(s, x, x, st.t), lit))
                }
            }
            SoundStyle::Wave => {
                let step = (dist * CENTRE).round() as usize;
                let v = st.history.get(step).copied().unwrap_or(0.0);
                (v > 0.01).then(|| scale(paint(s, dist, v, st.t), v))
            }
            SoundStyle::Beat => {
                let r2 = ((col as f32 - CENTRE).powi(2) + ((up - 2.5) * 1.2).powi(2)).sqrt();
                let v = st
                    .rings
                    .iter()
                    .map(|&age| {
                        let radius = age * 14.0;
                        let fade = 1.0 - age / 0.9;
                        (1.0 - (r2 - radius).abs() / 1.6).max(0.0) * fade
                    })
                    .fold(0.0f32, f32::max);
                (v > 0.01).then(|| scale(paint(s, r2 / 9.0, v, st.t), v))
            }
        };
        let colour = colour.map(|c| scale(c, bright));
        let colour = match (colour, background) {
            (Some(c), Some(bg)) => Some([c[0].max(bg[0]), c[1].max(bg[1]), c[2].max(bg[2])]),
            (None, Some(bg)) => Some(bg),
            (c, None) => c,
        };
        if let Some(c) = colour {
            out.insert(led, c);
        }
    }
    out
}

struct Run {
    stop: Arc<AtomicBool>,
    /// Write the profile's lighting back when the run ends.
    restore: Arc<AtomicBool>,
    settings: Arc<Mutex<SoundSettings>>,
    /// The frame last sent, for the preview in the app.
    shown: Arc<Mutex<KeyColours>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The running effects, by device id.
#[derive(Default)]
pub struct SoundFx {
    runs: Mutex<HashMap<String, Run>>,
}

/// Frame interval: the keyboard's floor for live frames.
const FRAME: Duration = aula::STREAM_GAP;

impl SoundFx {
    pub fn running(&self, id: &str) -> bool {
        self.runs.lock().contains_key(id)
    }

    /// What the running effect last put on the keys.
    pub fn shown(&self, id: &str) -> Option<KeyColours> {
        self.runs.lock().get(id).map(|r| r.shown.lock().clone())
    }

    /// Starts the effect, or changes the settings of the running one.
    pub fn start(&self, app: &tauri::AppHandle, id: &str, settings: SoundSettings) -> Result<()> {
        let mut runs = self.runs.lock();
        if let Some(run) = runs.get(id) {
            *run.settings.lock() = settings;
            return Ok(());
        }
        let manager = app.state::<DeviceManager>();
        if !manager.aula_wired(id) {
            return Err(Error::other("sound-reactive lighting needs the keyboard on its USB cable"));
        }
        let run = Run {
            stop: Arc::new(AtomicBool::new(false)),
            restore: Arc::new(AtomicBool::new(true)),
            settings: Arc::new(Mutex::new(settings)),
            shown: Arc::new(Mutex::new(KeyColours::new())),
            thread: None,
        };
        let (stop, restore, shared) = (Arc::clone(&run.stop), Arc::clone(&run.restore), Arc::clone(&run.settings));
        let shown = Arc::clone(&run.shown);
        runs.insert(id.to_string(), run);
        let (app, id) = (app.clone(), id.to_string());
        let thread_id = id.clone();
        let handle = std::thread::Builder::new()
            .name("aula-sound".into())
            .spawn(move || {
                let id = thread_id;
                let ended = stream(&app, &id, &stop, &shared, &shown);
                if let Err(e) = &ended {
                    // Most likely unplugged: nothing to restore, and no retry.
                    log::warn!("{id}: sound-reactive lighting stopped: {e}");
                }
                let manager = app.state::<DeviceManager>();
                manager.aula_stream_end(&id);
                let fx = app.state::<SoundFx>();
                {
                    let mut runs = fx.runs.lock();
                    if runs.get(&id).is_some_and(|r| Arc::ptr_eq(&r.stop, &stop)) {
                        runs.remove(&id);
                    }
                }
                if ended.is_ok() && restore.load(Ordering::SeqCst) {
                    crate::apply_brand_profiles(&app, Some(&[id.clone()]));
                }
            })
            .map_err(|e| Error::other(format!("could not start the sound effect: {e}")));
        // The thread takes the lock only when it ends, so holding it here is safe.
        match handle {
            Ok(h) => {
                if let Some(run) = runs.get_mut(&id) {
                    run.thread = Some(h);
                }
                Ok(())
            }
            Err(e) => {
                runs.remove(&id);
                Err(e)
            }
        }
    }

    /// Stops the effect. With `restore`, the profile's lighting is written
    /// back; without, the caller is about to write its own. Waits for the
    /// last frame, so nothing is streamed after this returns.
    pub fn stop(&self, id: &str, restore: bool) {
        let run = self.runs.lock().remove(id);
        if let Some(mut run) = run {
            run.restore.store(restore, Ordering::SeqCst);
            run.stop.store(true, Ordering::SeqCst);
            if let Some(h) = run.thread.take() {
                let _ = h.join();
            }
        }
    }
}

/// Ends the effect for good because the user picked other lighting (in the
/// app or the tray): stops it without restoring and saves it as off.
pub fn turn_off_for_lighting(app: &tauri::AppHandle, id: &str) -> Result<()> {
    let store = app.state::<crate::profiles::Store>();
    let fx = app.state::<SoundFx>();
    if store.get().settings.aula_sound.get(id).is_some_and(|s| s.enabled) || fx.running(id) {
        fx.stop(id, false);
        store.update(|c| {
            if let Some(s) = c.settings.aula_sound.get_mut(id) {
                s.enabled = false;
            }
        })?;
    }
    Ok(())
}

/// Puts the keyboard in per-key mode, then streams until told to stop.
fn stream(
    app: &tauri::AppHandle,
    id: &str,
    stop: &AtomicBool,
    settings: &Mutex<SoundSettings>,
    shown: &Mutex<KeyColours>,
) -> Result<()> {
    let manager = app.state::<DeviceManager>();
    // Live frames only show in the per-key effect. The keys start dark; the
    // brightness stays what the keyboard has.
    let request = aula::LightingRequest { effect: aula::EFFECT_CUSTOM, keys: Some(KeyColours::new()), ..Default::default() };
    manager.aula_set_lighting(id, &request, &aula::Palette::default())?;
    let audio = AudioSource::start()?;
    log::info!("{id}: sound-reactive lighting running");
    let mut state = FxState::default();
    let mut last = std::time::Instant::now();
    while !stop.load(Ordering::SeqCst) {
        let started = std::time::Instant::now();
        let dt = started.duration_since(last).as_secs_f32().min(0.25);
        last = started;
        let keys = frame(&mut state, &audio.levels(), &settings.lock().clone(), dt);
        manager.aula_stream(id, &keys)?;
        *shown.lock() = keys;
        if let Some(rest) = FRAME.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit_keys() -> usize {
        (0..126u8).filter(|&k| aula::is_key_led(k)).count()
    }

    #[test]
    fn pulse_paints_every_lit_key_the_same() {
        let l = AudioLevels { rms: 1.0, low: 1.0, ..Default::default() };
        let keys = frame(&mut FxState::default(), &l, &SoundSettings::default(), 0.05);
        assert_eq!(keys.len(), lit_keys());
        assert!(keys.values().all(|c| *c == [255, 0, 64]), "bass colour at full level");
    }

    #[test]
    fn bars_fill_columns_from_the_bottom_row() {
        let mut l = AudioLevels::default();
        l.bands[0] = 0.49; // column 0: Esc ` Tab Caps Shift Ctrl (LEDs 0–5)
        let s = SoundSettings { style: SoundStyle::Bars, sensitivity: 38, ..Default::default() }; // gain ~1.0
        let keys = frame(&mut FxState::default(), &l, &s, 0.05);
        // Half height: rows 5, 4, 3 lit (Ctrl, Shift, Caps), nothing above.
        assert_eq!(keys.keys().copied().collect::<Vec<_>>(), vec![3, 4, 5]);
        assert_eq!(keys[&5], [255, 0, 64], "column 0 is the bass colour");
    }

    #[test]
    fn bars_fall_at_the_decay_speed_and_leave_a_peak() {
        let mut l = AudioLevels::default();
        l.bands[0] = 1.0;
        let s = SoundSettings { style: SoundStyle::Bars, sensitivity: 38, decay: 0, peaks: true, ..Default::default() };
        let mut st = FxState::default();
        frame(&mut st, &l, &s, 0.05);
        l.bands[0] = 0.0;
        let keys = frame(&mut st, &l, &s, 0.05);
        assert!(st.bars[0] > 0.9, "slow decay keeps the bar up");
        assert!(keys.contains_key(&0), "the top key (Esc) still lit");
        // Long after, the bar is gone and the marker has fallen too.
        for _ in 0..100 {
            frame(&mut st, &l, &s, 0.05);
        }
        assert!(frame(&mut st, &l, &s, 0.05).is_empty());
    }

    #[test]
    fn mirror_puts_the_bass_in_the_middle() {
        assert_eq!(band_of(7, true), 0);
        assert_eq!(band_of(0, true), BANDS - 1);
        assert_eq!(band_of(14, true), BANDS - 1);
        assert_eq!(band_of(3, false), 3);
    }

    #[test]
    fn meter_fills_left_to_right() {
        let l = AudioLevels { rms: 0.5, ..Default::default() };
        let s = SoundSettings { style: SoundStyle::Meter, sensitivity: 38, ..Default::default() };
        let keys = frame(&mut FxState::default(), &l, &s, 0.05);
        assert!(keys.contains_key(&0), "column 0");
        assert!(!keys.keys().any(|&k| k / 6 >= 8), "nothing past the middle");
    }

    #[test]
    fn a_bass_hit_starts_a_ring() {
        let s = SoundSettings { style: SoundStyle::Beat, ..Default::default() };
        let mut st = FxState::default();
        let quiet = AudioLevels::default();
        assert!(frame(&mut st, &quiet, &s, 0.05).is_empty());
        let hit = AudioLevels { low: 1.0, rms: 1.0, ..Default::default() };
        frame(&mut st, &hit, &s, 0.05);
        assert_eq!(st.rings.len(), 1);
        assert!(!frame(&mut st, &quiet, &s, 0.05).is_empty(), "the ring is on the keys");
    }

    #[test]
    fn background_fills_the_dark_keys_and_brightness_scales() {
        let s = SoundSettings { style: SoundStyle::Bars, background: Some("#101010".into()), ..Default::default() };
        let keys = frame(&mut FxState::default(), &AudioLevels::default(), &s, 0.05);
        assert_eq!(keys.len(), lit_keys());
        assert!(keys.values().all(|c| *c == [16, 16, 16]));
        let l = AudioLevels { rms: 1.0, low: 1.0, ..Default::default() };
        let half = SoundSettings { brightness: 50, ..Default::default() };
        let keys = frame(&mut FxState::default(), &l, &half, 0.05);
        assert_eq!(keys[&0], [128, 0, 32]);
    }

    #[test]
    fn colour_modes() {
        let s = |m| SoundSettings { colour_mode: m, ..Default::default() };
        assert_eq!(paint(&s(ColourMode::Level), 0.0, 0.0, 0.0), [0, 255, 40]);
        assert_eq!(paint(&s(ColourMode::Level), 0.0, 1.0, 0.0), [255, 0, 0]);
        assert_eq!(paint(&s(ColourMode::Fire), 0.0, 0.0, 0.0), [255, 0, 0]);
        assert_eq!(paint(&s(ColourMode::Single), 0.9, 0.9, 0.0), [255, 0, 64]);
        assert_eq!(paint(&s(ColourMode::Rainbow), 0.0, 0.0, 0.0), [255, 0, 0]);
    }

    #[test]
    fn silence_is_dark() {
        for style in [SoundStyle::Pulse, SoundStyle::Bars, SoundStyle::Wave, SoundStyle::Beat, SoundStyle::Meter] {
            let s = SoundSettings { style, ..Default::default() };
            assert!(frame(&mut FxState::default(), &AudioLevels::default(), &s, 0.05).is_empty(), "{style:?}");
        }
    }

    #[test]
    fn old_saved_settings_still_load() {
        let s: SoundSettings = serde_json::from_str(r##"{"enabled":true,"style":"bars","low":"#ff0000","mid":"#00ff00","high":"#0000ff","sensitivity":40}"##).unwrap();
        assert_eq!(s.brightness, 100);
        assert_eq!(s.colour_mode, ColourMode::Bands);
    }
}

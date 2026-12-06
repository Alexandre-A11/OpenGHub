//! Check of an AULA F75 over the cable: model byte and the lighting in its
//! config block. Read-only unless `--brightness N` (0-9) is given, which
//! changes only the current effect's brightness through the same
//! read-check-write path the app uses.
//!
//!     cargo run --example aula
//!     cargo run --example aula -- --brightness 5
//!     cargo run --example aula -- --keytest
//!     cargo run --example aula -- --remap-test    # Caps Lock types Esc
//!     cargo run --example aula -- --remap-reset   # factory key map
//!     cargo run --example aula -- --stream-test   # 8 s of live frames: a wave
//!
//! `--keytest` selects the per-key effect and paints three keys, to check the
//! colour layout: Esc red, 1 green, Tab blue, everything else dark. (With
//! 128-byte planes instead of 126, Left Ctrl would turn green and Tab stay
//! dark.) Pick another effect in the app afterwards to go back.

use openghub_lib::aula;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let brightness: Option<u8> = args
        .iter()
        .position(|a| a == "--brightness")
        .and_then(|i| args.get(i + 1))
        .map(|v| v.parse().expect("--brightness takes 0-9"));
    let keytest = args.iter().any(|a| a == "--keytest");
    let remap_test = args.iter().any(|a| a == "--remap-test");
    let remap_reset = args.iter().any(|a| a == "--remap-reset");
    let stream_test = args.iter().any(|a| a == "--stream-test");
    let api = hidapi::HidApi::new().expect("hidapi");
    let paths = aula::enumerate(&api);
    if paths.is_empty() {
        println!("no AULA F75 vendor interface found (258a:010c, interface 1)");
        return;
    }
    for path in paths {
        println!("{path}");
        let h = match aula::AulaHandle::open(&api, &path) {
            Ok(h) => h,
            Err(e) => {
                println!("  cannot open: {e}");
                continue;
            }
        };
        match h.model() {
            Ok(m) => println!("  model byte: {m:#04x}{}", if m == aula::MODEL_F75 { " (F75)" } else { "" }),
            Err(e) => println!("  model: {e}"),
        }
        match h.read_config() {
            Ok(cfg) => {
                let l = cfg.lighting();
                println!("  lighting: {l:?} — {}", aula::effect_name(l.effect).unwrap_or("?"));
                let b = cfg.bytes();
                for row in b.chunks(16) {
                    println!("    {}", row.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" "));
                }
            }
            Err(e) => println!("  config: {e}"),
        }
        if keytest {
            let keys = aula::KeyColours::from([(0, [0xff, 0, 0]), (7, [0, 0xff, 0]), (2, [0, 0, 0xff])]);
            let req = aula::LightingRequest { effect: aula::EFFECT_CUSTOM, keys: Some(keys), ..Default::default() };
            match h.set_lighting(&req, &aula::Palette::new()) {
                Ok(after) => println!("  per-key test sent; keyboard now reports {after:?}"),
                Err(e) => println!("  per-key test failed: {e}"),
            }
        }
        if stream_test {
            // Per-key mode first, with Esc white as the stored colours; then a
            // rainbow wave across the columns as live frames.
            let stored = aula::KeyColours::from([(0, [0xff, 0xff, 0xff])]);
            let req = aula::LightingRequest { effect: aula::EFFECT_CUSTOM, keys: Some(stored), ..Default::default() };
            if let Err(e) = h.set_lighting(&req, &aula::Palette::new()) {
                println!("  per-key mode failed: {e}");
                continue;
            }
            let leds: Vec<u8> = aula::LAYOUT.iter().flat_map(|r| r.iter()).filter_map(|(_, l, _)| *l).collect();
            let start = std::time::Instant::now();
            let mut frames = 0;
            while start.elapsed() < std::time::Duration::from_secs(8) {
                let t = start.elapsed().as_secs_f32();
                let keys: aula::KeyColours = leds
                    .iter()
                    .map(|&l| {
                        let hue = ((l / 6) as f32 / 15.0 + t * 0.5).fract();
                        let rgb = |o: f32| ((((hue + o) * 6.0).rem_euclid(6.0) - 3.0).abs() - 1.0).clamp(0.0, 1.0);
                        (l, [(rgb(0.0) * 255.0) as u8, (rgb(2.0 / 3.0) * 255.0) as u8, (rgb(1.0 / 3.0) * 255.0) as u8])
                    })
                    .collect();
                if let Err(e) = h.stream(&keys) {
                    println!("  live frame failed: {e}");
                    break;
                }
                frames += 1;
            }
            println!("  {frames} live frames in 8 s; the keyboard should now show the wave's last frame");
        }
        if remap_test || remap_reset {
            use openghub_lib::aula_keymap::{KeyAction, Keymap};
            let mut map = Keymap::default();
            if remap_test {
                map.base.insert(3, KeyAction::Key { usage: 0x29, mods: 0 });
            }
            match h.write_keymap(&map) {
                Ok(()) => println!("  key map written: {}", if remap_test { "Caps Lock -> Esc" } else { "factory" }),
                Err(e) => println!("  key map failed: {e}"),
            }
        }
        if let Some(b) = brightness {
            let current = match h.lighting() {
                Ok(l) => l,
                Err(e) => {
                    println!("  not writing: {e}");
                    continue;
                }
            };
            let req = aula::LightingRequest { effect: current.effect, brightness: Some(b), ..Default::default() };
            match h.set_lighting(&req, &aula::Palette::new()) {
                Ok(after) => println!("  wrote brightness {b}; keyboard now reports {after:?}"),
                Err(e) => println!("  write failed: {e}"),
            }
        }
    }
}

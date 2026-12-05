//! Check of an AULA F75 over the cable: model byte and the lighting in its
//! config block. Read-only unless `--brightness N` (0-9) is given, which
//! changes only the current effect's brightness through the same
//! read-check-write path the app uses.
//!
//!     cargo run --example aula
//!     cargo run --example aula -- --brightness 5

use openghub_lib::aula;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let brightness: Option<u8> = args
        .iter()
        .position(|a| a == "--brightness")
        .and_then(|i| args.get(i + 1))
        .map(|v| v.parse().expect("--brightness takes 0-9"));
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

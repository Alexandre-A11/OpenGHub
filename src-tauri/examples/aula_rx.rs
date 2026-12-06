//! Check of an AULA F75 through its 2.4 GHz receiver: model byte, settings
//! block (read twice) and any battery message. Read-only unless a flag says:
//!
//!     cargo run --example aula_rx
//!     cargo run --example aula_rx -- --brightness 5   # current effect's brightness
//!     cargo run --example aula_rx -- --remap-test     # Caps Lock types Esc
//!     cargo run --example aula_rx -- --remap-reset    # factory key map

use openghub_lib::aula::{self, AulaLink};

use openghub_lib::aula_rx;

fn main() {
    let api = hidapi::HidApi::new().expect("hidapi");
    let paths = aula_rx::enumerate(&api);
    if paths.is_empty() {
        println!("no 2.4 GHz receiver found (3554:fa09, interface 1)");
    }
    for path in paths {
        println!("{path}");
        let h = match aula_rx::RxHandle::open(&api, &path) {
            Ok(h) => h,
            Err(e) => {
                println!("  cannot open: {e}");
                continue;
            }
        };
        match h.model() {
            Ok(m) => println!("  model byte: {m:#04x}"),
            Err(e) => {
                println!("  model: {e}");
                continue;
            }
        }
        match AulaLink::read_config(&h) {
            Ok(cfg) => {
                println!("  lighting: {:?}, byte 14 = {:#04x}", cfg.lighting(), cfg.bytes()[aula::OFF_LINK]);
                for row in cfg.bytes().chunks(16) {
                    println!("    {}", row.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" "));
                }
            }
            Err(e) => println!("  settings: {e}"),
        }
        let args: Vec<String> = std::env::args().collect();
        if let Some(b) = args.iter().position(|a| a == "--brightness").and_then(|i| args.get(i + 1)) {
            let b: u8 = b.parse().expect("--brightness takes 0-9");
            let effect = AulaLink::read_config(&h).map(|c| c.lighting().effect).unwrap_or(1);
            let req = aula::LightingRequest { effect, brightness: Some(b), ..Default::default() };
            match AulaLink::set_lighting(&h, &req, &aula::Palette::new()) {
                Ok(l) => println!("  brightness {b} written and read back: {l:?}"),
                Err(e) => println!("  brightness failed: {e}"),
            }
        }
        let test = args.iter().any(|a| a == "--remap-test");
        if test || args.iter().any(|a| a == "--remap-reset") {
            use openghub_lib::aula_keymap::{KeyAction, Keymap};
            let mut map = Keymap::default();
            if test {
                map.base.insert(3, KeyAction::Key { usage: 0x29, mods: 0 });
            }
            match AulaLink::write_keymap(&h, &map) {
                Ok(()) => println!("  key map written: {}", if test { "Caps Lock -> Esc" } else { "factory" }),
                Err(e) => println!("  key map failed: {e}"),
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
        println!("  battery: {:?}", h.poll_battery());
    }
}

//! Check of a JBL Quantum 910 through its dongle. Read-only by default: prints
//! what the headset reports, plus the raw bytes of each report read.
//!
//!     cargo run --example jbl
//!     cargo run --example jbl -- --anc on|off|talkthru
//!     cargo run --example jbl -- --sidetone 0-3
//!     cargo run --example jbl -- --lights on|off
//!     cargo run --example jbl -- --spatial off|fixed|headtracking
//!     cargo run --example jbl -- --colour ff6a00 [--effect 0-6]
//!
//! A write flag changes that one setting through the same call the app uses,
//! then reads everything back.

use openghub_lib::jbl;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let api = hidapi::HidApi::new().expect("hidapi");
    let found = jbl::enumerate(&api);
    if found.is_empty() {
        println!("no Quantum 910 dongle found (0ecb:2088 / 0ecb:209c, interface 5)");
        return;
    }
    for (path, pid) in found {
        println!("{path} (0ecb:{pid:04x})");
        let h = match jbl::JblHandle::open(&api, &path, pid) {
            Ok(h) => h,
            Err(e) => {
                println!("  cannot open: {e} (is the udev rule installed?)");
                continue;
            }
        };
        let raw = h.device_raw();
        for (id, bytes) in raw {
            println!("  report {id:#04x}: {bytes}");
        }
        println!("  status: {:#?}", h.status());

        let quote = |s: Option<String>| s.map(|v| serde_json::Value::String(v));
        let mut change = jbl::Change::default();
        if let Some(v) = quote(arg(&args, "--anc")) {
            change.anc = Some(serde_json::from_value(v).expect("--anc takes on, off or talkthru"));
        }
        if let Some(v) = arg(&args, "--sidetone") {
            change.sidetone = Some(v.parse().expect("--sidetone takes 0-3"));
        }
        if let Some(v) = arg(&args, "--lights") {
            change.lights = Some(v == "on");
        }
        if let Some(v) = quote(arg(&args, "--spatial")) {
            change.spatial = Some(
                serde_json::from_value(v).expect("--spatial takes off, fixed or headtracking"),
            );
        }
        if let Some(hex) = arg(&args, "--colour") {
            let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("--colour takes rrggbb");
            let colour = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
            let effect: u8 = arg(&args, "--effect").map(|e| e.parse().expect("--effect takes 0-6")).unwrap_or(jbl::EFFECT_SOLID);
            let zone = jbl::ZoneLighting { effect, speed: 50, brightness: 100, colours: vec![colour] };
            let lighting = jbl::Lighting { logo: jbl::ZoneLighting { effect: if effect > 3 { jbl::EFFECT_SOLID } else { effect }, ..zone.clone() }, ring: zone };
            println!("  sending lighting {lighting:?}");
            match h.set_lighting(&lighting) {
                Ok(()) => println!("  lighting sent, lights on"),
                Err(e) => println!("  lighting failed: {e}"),
            }
        }
        if change.anc.is_some()
            || change.sidetone.is_some()
            || change.lights.is_some()
            || change.spatial.is_some()
        {
            println!("  applying {change:?}");
            match h.apply(&change) {
                Ok(s) => println!("  read back: {s:#?}"),
                Err(e) => println!("  write failed: {e}"),
            }
        }
    }
}

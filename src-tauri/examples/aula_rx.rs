//! Read-only check of an AULA F75 through its 2.4 GHz receiver: model byte,
//! then any battery message within a few seconds. Sends only the info request
//! the vendor app sends at startup.
//!
//!     cargo run --example aula_rx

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
            Err(e) => println!("  model: {e}"),
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
        println!("  battery: {:?}", h.poll_battery());
    }
}

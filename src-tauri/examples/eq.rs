//! Drives the equalizer against an audio output whose PipeWire name holds the
//! given pattern, for testing without the app:
//!
//!     cargo run --example eq -- <sink pattern> <gain at 62 Hz> <seconds>
//!
//! Starts the EQ output, sets the 62 Hz band after one second (live), keeps
//! it up for the given time, then stops it.

use openghub_lib::equalizer::{EqSettings, Equalizer};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pattern = args.get(1).expect("sink pattern");
    let gain: f32 = args.get(2).map(|g| g.parse().expect("gain in dB")).unwrap_or(0.0);
    let secs: u64 = args.get(3).map(|s| s.parse().expect("seconds")).unwrap_or(5);
    let eq = Equalizer::default();
    let mut settings = EqSettings { enabled: true, ..Default::default() };
    eq.apply("test", pattern, "EQ test", &settings).expect("start");
    println!("started");
    std::thread::sleep(std::time::Duration::from_secs(1));
    settings.gains[1] = gain;
    eq.apply("test", pattern, "EQ test", &settings).expect("retune");
    println!("62 Hz band at {gain} dB");
    std::thread::sleep(std::time::Duration::from_secs(secs));
    eq.stop("test");
    println!("stopped");
}

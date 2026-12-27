//! Runtime-evidence harness: boot the managed AVD through the real
//! [`ManagedAvd`] adapter, hold the emulator open until a stop file appears,
//! then release it.
//!
//! It exists so real runtime certification runs (install, launch, observe,
//! screenshot, interaction) can drive the *Nirman-managed* emulator the
//! `ManagedAvd` adapter booted, rather than a hand-started one. It takes no
//! shortcuts: a missing SDK tool, a failed boot, or a boot timeout exits
//! non-zero with the adapter's typed error code.
//!
//! Usage:
//! `cargo run -p nirman-android --example managed_emulator_hold -- <stop-file>`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nirman_android::managed_avd::{AvdPresence, AvdProfile, ManagedAvd};

fn main() {
    let stop_file = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "nirman-emulator-stop".to_string()),
    );
    let local = std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA");
    let sdk = PathBuf::from(local).join("Android").join("Sdk");
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .expect("USERPROFILE")
        .join(".android")
        .join("avd");
    let avd_name =
        std::env::var("NIRMAN_AVD_NAME").unwrap_or_else(|_| "Medium_Phone_API_37.0".into());
    let profile = AvdProfile {
        avd_name,
        ..AvdProfile::managed("android-37", "google_apis_playstore", "x86_64")
    };
    let mut avd = match ManagedAvd::from_sdk(&sdk, &home, profile) {
        Ok(avd) => avd,
        Err(error) => {
            eprintln!("HOLD_FAILED code={} {error}", error.code());
            std::process::exit(2);
        }
    };
    match avd.ensure_avd() {
        Ok(AvdPresence::Existing) => println!("HOLD_AVD existing {}", avd.avd_name()),
        Ok(AvdPresence::Created) => println!("HOLD_AVD created {}", avd.avd_name()),
        Err(error) => {
            eprintln!("HOLD_FAILED code={} {error}", error.code());
            std::process::exit(3);
        }
    }
    let serial = match avd.boot(Duration::from_secs(180)) {
        Ok(serial) => serial.to_string(),
        Err(error) => {
            eprintln!("HOLD_FAILED code={} {error}", error.code());
            std::process::exit(4);
        }
    };
    println!("HOLD_SERIAL {serial}");
    println!("HOLD_READY stop={}", stop_file.display());
    let started = Instant::now();
    let mut timed_out = false;
    while !stop_file.exists() {
        if started.elapsed() > Duration::from_secs(60 * 30) {
            eprintln!("HOLD_TIMEOUT the stop file never appeared");
            timed_out = true;
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    // The emulator is released either way, but a hold that ended by timeout did
    // not complete the requested observation and must never report success.
    match avd.release() {
        Ok(()) => println!("HOLD_RELEASED {serial}"),
        Err(error) => {
            eprintln!("HOLD_RELEASE_FAILED code={} {error}", error.code());
            std::process::exit(5);
        }
    }
    let _ = std::fs::remove_file(&stop_file);
    if timed_out {
        std::process::exit(6);
    }
}

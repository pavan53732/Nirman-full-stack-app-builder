//! Runtime-evidence harness: drive the Nirman-managed emulator through the
//! real [`EmulatorDeviceAdapter`] (the `AndroidDeviceAdapter` contract of
//! TA §73.12) and print the typed observations it returns.
//!
//! Every call lowers to real adb commands run by `StdProcessRunner`; nothing
//! here simulates a device. A failure exits non-zero with the adapter's typed
//! error code.
//!
//! Usage:
//! `cargo run -p nirman-android --example device_adapter_evidence -- <apk> <workspace> <serial> <package> <activity> <tap-x> <tap-y> <environment-fingerprint> <toolchain-lock-id>`
//!
//! The environment fingerprint and toolchain lock id are supplied by the caller
//! (`EnvironmentCapabilityRecord`) rather than invented here: a fabricated
//! identity would misattribute the evidence it stamps.

use std::path::PathBuf;

use nirman_android::build::StdProcessRunner;
use nirman_android::device::{
    AndroidDeviceAdapter, AndroidDeviceAdapterRecord, DeviceAdapterConfig, DeviceDescriptor,
    DeviceKind, EmulatorDeviceAdapter, InteractionInput, SystemClock,
};

fn print<T: serde::Serialize>(label: &str, value: &T) {
    println!(
        "OBSERVE {label} {}",
        serde_json::to_string(value).unwrap_or_else(|_| "null".to_string())
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 9 {
        eprintln!(
            "usage: device_adapter_evidence <apk> <workspace> <serial> <package> <activity> <tap-x> <tap-y> <environment-fingerprint> <toolchain-lock-id>"
        );
        std::process::exit(64);
    }
    let apk = PathBuf::from(&args[0]);
    let workspace = PathBuf::from(&args[1]);
    let serial = args[2].clone();
    let package = args[3].clone();
    let activity = args[4].clone();
    let tap_x: u32 = args[5].parse().expect("tap-x is a number");
    let tap_y: u32 = args[6].parse().expect("tap-y is a number");
    let environment_fingerprint = args[7].clone();
    let toolchain_lock_id = args[8].clone();
    if environment_fingerprint.trim().is_empty() || toolchain_lock_id.trim().is_empty() {
        eprintln!("environment fingerprint and toolchain lock id must not be empty");
        std::process::exit(64);
    }

    let sdk = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
        .join("Android")
        .join("Sdk");
    let adb = sdk.join("platform-tools").join("adb.exe");
    std::fs::create_dir_all(&workspace).expect("workspace directory");

    let record = AndroidDeviceAdapterRecord::emulator("nirman-emulator-adapter", "1.0.0");
    let config = DeviceAdapterConfig::new(
        record,
        adb,
        &workspace,
        &environment_fingerprint,
        &toolchain_lock_id,
        package.clone(),
    )
    .expect("adapter config");
    let mut adapter = EmulatorDeviceAdapter::new(StdProcessRunner, Box::new(SystemClock), config);

    let descriptor = DeviceDescriptor {
        device_id: serial.clone(),
        kind: DeviceKind::Emulator,
        api_level: None,
        abi_family: None,
        form_factor: String::new(),
    };

    macro_rules! step {
        ($label:expr, $call:expr) => {
            match $call {
                Ok(result) => {
                    print($label, &result);
                    result
                }
                Err(error) => {
                    eprintln!("FAILED {} code={} {error}", $label, error.code());
                    std::process::exit(1);
                }
            }
        };
    }

    let acquired = step!("acquire", adapter.acquire(descriptor));
    println!(
        "ACQUIRED device_id={} api={} abi={:?}",
        acquired.device_id, acquired.api_level, acquired.abi_family
    );
    step!("prepare", adapter.prepare());
    step!("wait_ready", adapter.wait_ready(120_000));
    step!("install", adapter.install(&apk.to_string_lossy()));
    step!("launch", adapter.launch(&package, &activity));
    step!("capture_screenshot_before", adapter.capture_screenshot());
    step!(
        "capture_ui_hierarchy_before",
        adapter.capture_ui_hierarchy()
    );
    let tapped = step!(
        "interact_tap",
        adapter.interact(InteractionInput::Tap { x: tap_x, y: tap_y })
    );
    println!(
        "INTERACTED tap=({tap_x},{tap_y}) result={} surfaces={}",
        tapped.result,
        tapped.surfaces.len()
    );
    step!("capture_ui_hierarchy_after", adapter.capture_ui_hierarchy());
    step!("capture_screenshot_after", adapter.capture_screenshot());
    step!("release", adapter.release());
    println!("DONE abi={:?}", acquired.abi_family);
}

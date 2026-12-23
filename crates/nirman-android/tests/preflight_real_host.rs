//! Preflight against the real machine: the observation is written as a durable
//! `EnvironmentCapabilityRecord` under the evidence directory so that a
//! capability classification can be audited after the fact (BS §79.2).

use nirman_android::preflight::{PreflightService, SystemHost};
use std::path::PathBuf;

fn evidence_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("target")
        .join("preflight")
}

#[test]
fn a_real_preflight_produces_a_durable_record_of_this_host() {
    let record = PreflightService::gather(&SystemHost, "environment-self-check", &["x86_64"]);
    assert_eq!(record.validate(), Ok(()), "{record:?}");
    assert!(!record.environment_fingerprint.is_empty());

    let root = evidence_root();
    std::fs::create_dir_all(&root).expect("the evidence directory is creatable");
    let path = root.join(format!(
        "environment-{}.json",
        record.environment_fingerprint
    ));
    let encoded = serde_json::to_vec_pretty(&record).expect("the record serialises");
    std::fs::write(&path, &encoded).expect("the record is writable");

    let written = std::fs::read(&path).expect("the record is readable");
    assert_eq!(written, encoded, "the durable record is byte-identical");
    let decoded: nirman_domain::environment::EnvironmentCapabilityRecord =
        serde_json::from_slice(&written).expect("the durable record round-trips");
    assert_eq!(decoded, record);
    assert_eq!(decoded.host_platform, "windows");
    assert_eq!(decoded.target_platform, "android");
}

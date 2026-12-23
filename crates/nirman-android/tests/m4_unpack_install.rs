//! The whole verified-install sequence against a real source: download, verify,
//! unpack into the toolchain root, record the install (TA §49.4).

use nirman_android::downloader::{NetworkPathResolution, download_pinned};
use nirman_android::provisioning::{
    ComponentPin, DigestVerifier, LicenseAcceptance, ProvisioningComponentOutcome,
    ProvisioningComponentResult, ProvisioningRecordInputs, ProvisioningRun, ProvisioningState,
    Sha256Digester, ToolchainProvisioningManifest,
};
use nirman_android::unpack::unpack_archive;
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// The archive the source serves: one executable and one nested resource.
fn archive() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, body) in [
            ("platform-tools/adb.exe", &b"binary"[..]),
            ("platform-tools/lib/notes.txt", &b"text"[..]),
        ] {
            writer.start_file(name, options).expect("the entry starts");
            writer.write_all(body).expect("the entry writes");
        }
        writer.finish().expect("the archive finishes");
    }
    buffer.into_inner()
}

fn digest(bytes: &[u8]) -> String {
    Sha256Digester.sha256_hex(bytes)
}

fn manifest(bytes: &[u8]) -> ToolchainProvisioningManifest {
    ToolchainProvisioningManifest {
        manifest_version: "2026.12.1".to_string(),
        components: vec![ComponentPin {
            component: "platform-tools".to_string(),
            version: "36.0.0".to_string(),
            url: "https://dl.example.invalid/platform-tools.zip".to_string(),
            sha256: digest(bytes),
            bytes: 1_000_000,
            license: "android-sdk-license".to_string(),
            license_sha256: digest(b"licence text"),
            install_path: "platform-tools".to_string(),
        }],
    }
}

/// Each test owns its root: the two tests run in parallel threads of one process.
fn toolchain_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("nirman-toolchain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("the toolchain root is creatable");
    root
}

async fn serve(body: Vec<u8>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the fixture binds");
    let address = listener.local_addr().expect("the fixture has an address");
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("the fixture accepts");
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        while let Some(line) = lines.next_line().await.expect("the request reads") {
            if line.is_empty() {
                break;
            }
        }
        let mut reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        reply.extend_from_slice(&body);
        write.write_all(&reply).await.expect("the reply writes");
        write.flush().await.expect("the reply flushes");
    });
    address
}

fn downloading(manifest: &ToolchainProvisioningManifest) -> ProvisioningRun {
    let mut run = ProvisioningRun::start(manifest).expect("the manifest is admissible");
    run.accept_license(
        manifest,
        LicenseAcceptance {
            license_sha256: manifest.license_hashes()[0].clone(),
            manifest_version: manifest.manifest_version.clone(),
            accepted_at: "2026-12-10T00:00:00Z".to_string(),
            account: "S-1-5-21-1111111111-2222222222-3333333333-1001".to_string(),
        },
    )
    .expect("the acceptance is the user's own");
    run.disk_gate(manifest, 64 * 1024 * 1024)
        .expect("the disk holds the toolchain");
    assert_eq!(run.state, ProvisioningState::Downloading);
    run
}

fn record(
    run: &ProvisioningRun,
    components: Vec<ProvisioningComponentResult>,
) -> serde_json::Value {
    serde_json::to_value(run.record(ProvisioningRecordInputs {
        provisioning_run_id: "run-1",
        environment_id: "env-1",
        windows_account_sid: "S-1-5-21-1111111111-2222222222-3333333333-1001",
        network_path: "DIRECT",
        proxy_host: None,
        component_results: components,
        started_at: "2026-12-10T00:00:00Z",
        completed_at: Some("2026-12-10T00:05:00Z"),
    }))
    .expect("the record serialises")
}

#[tokio::test]
async fn a_verified_archive_is_downloaded_unpacked_and_recorded_as_installed() {
    let bytes = archive();
    let address = serve(bytes.clone()).await;
    let client = reqwest::Client::new();
    let resolution = NetworkPathResolution::direct("the test reaches the source directly");
    let manifest = manifest(&bytes);
    let pin = ComponentPin {
        url: format!("http://{address}/platform-tools.zip"),
        ..manifest.components[0].clone()
    };

    let outcome = download_pinned(&client, &pin, &resolution)
        .await
        .expect("the source serves the pinned archive");
    let mut run = downloading(&manifest);
    run.verify_component(&manifest, "platform-tools", &outcome.bytes, &Sha256Digester)
        .expect("the archive is the pinned one");

    let root = toolchain_root("install");
    let unpacked = unpack_archive("platform-tools", &outcome.bytes, &root, &pin.install_path)
        .expect("the verified archive unpacks");
    assert_eq!(unpacked.files, 2);
    assert_eq!(
        std::fs::read(unpacked.destination.join("platform-tools/adb.exe")).expect("adb exists"),
        b"binary"
    );
    run.install(&manifest, "platform-tools")
        .expect("a verified component installs");

    let value = record(
        &run,
        vec![ProvisioningComponentResult {
            component_id: "platform-tools".to_string(),
            source: pin.url.clone(),
            expected_sha256: pin.sha256.clone(),
            observed_sha256: Some(outcome.observed_sha256.clone()),
            installed_path: Some(unpacked.destination.to_string_lossy().into_owned()),
            result: ProvisioningComponentOutcome::Installed,
        }],
    );
    assert_eq!(value["state"], "INSTALLING");
    assert_eq!(value["capabilityClassification"], "REPAIRABLE");
    assert_eq!(value["componentResults"][0]["result"], "INSTALLED");
    assert_eq!(value["componentResults"][0]["observedSha256"], pin.sha256);
    let installed = value["componentResults"][0]["installedPath"]
        .as_str()
        .expect("the install path is recorded");
    assert!(
        std::path::Path::new(installed)
            .join("platform-tools/adb.exe")
            .is_file(),
        "the recorded path is the one that holds the files: {installed}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn an_archive_that_fails_verification_is_never_installed() {
    let bytes = archive();
    let address = serve(bytes.clone()).await;
    let client = reqwest::Client::new();
    let resolution = NetworkPathResolution::direct("the test reaches the source directly");

    // The source serves this archive, but the manifest pins a different one, so
    // the download is verified against the arriving archive while the install
    // gate checks the pinned one.
    let pin = ComponentPin {
        url: format!("http://{address}/platform-tools.zip"),
        ..manifest(&bytes).components[0].clone()
    };
    let mut manifest = manifest(&bytes);
    manifest.components[0].sha256 = digest(b"the archive the manifest pins");

    let outcome = download_pinned(&client, &pin, &resolution)
        .await
        .expect("the archive arrives, because the download pin is the arriving one");
    let mut run = downloading(&manifest);
    let defect = run
        .verify_component(&manifest, "platform-tools", &outcome.bytes, &Sha256Digester)
        .expect_err("the arriving archive is not the pinned one");
    assert_eq!(defect.code(), "PROVISIONING_INTEGRITY_FAILURE");
    assert_eq!(run.state, ProvisioningState::FailedIntegrity);

    // An unverified component cannot be installed, so nothing reaches the disk.
    assert!(run.install(&manifest, "platform-tools").is_err());
    let root = toolchain_root("unverified");
    assert!(
        !root.join("platform-tools").exists(),
        "nothing was unpacked for an archive that never verified"
    );
    assert!(run.installed.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

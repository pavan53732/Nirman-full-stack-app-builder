//! The toolchain downloader against real sockets: a direct source, a source
//! behind an authenticating proxy, and one behind a TLS-intercepting proxy
//! (TA §49.4).

use nirman_android::downloader::{
    DownloadDefect, NetworkPath, NetworkPathResolution, classify_netsh_output, download_pinned,
};
use nirman_android::provisioning::{
    ComponentPin, DigestVerifier, LicenseAcceptance, ProvisioningRecordInputs, ProvisioningRun,
    ProvisioningState, Sha256Digester, ToolchainProvisioningManifest,
};
use std::net::SocketAddr;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const BODY: &[u8] = b"nirman pinned archive bytes";

fn digest(bytes: &[u8]) -> String {
    Sha256Digester.sha256_hex(bytes)
}

/// A reachable pin carrying the digest of `BODY`.
fn pin(url: &str, size: u64) -> ComponentPin {
    ComponentPin {
        component: "platform-tools".to_string(),
        version: "1.0.0".to_string(),
        url: url.to_string(),
        sha256: digest(BODY),
        bytes: size,
        license: "android-sdk-license".to_string(),
        license_sha256: digest(b"licence text"),
        install_path: "sdk/component".to_string(),
    }
}

/// The manifest the run is bound to. Its pin is HTTPS, as a manifest requires;
/// each test downloads the same bytes from a local source.
fn manifest() -> ToolchainProvisioningManifest {
    ToolchainProvisioningManifest {
        manifest_version: "2026.12.1".to_string(),
        components: vec![pin("https://dl.example.invalid/platform-tools.zip", 1_000)],
    }
}

/// A run that accepted the licence, so it stands at `DOWNLOADING`.
fn downloading() -> ProvisioningRun {
    let manifest = manifest();
    let mut run = ProvisioningRun::start(&manifest).expect("the manifest is admissible");
    run.accept_license(
        &manifest,
        LicenseAcceptance {
            license_sha256: manifest.license_hashes()[0].clone(),
            manifest_version: manifest.manifest_version.clone(),
            accepted_at: "2026-12-10T00:00:00Z".to_string(),
            account: "S-1-5-21-1111111111-2222222222-3333333333-1001".to_string(),
        },
    )
    .expect("the acceptance is the user's own");
    assert_eq!(run.state, ProvisioningState::Downloading);
    run
}

/// One request against a real listener, then the fixture's reply.
async fn serve_once(reply: Vec<u8>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("the fixture binds");
    let address = listener.local_addr().expect("the fixture has an address");
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("the fixture accepts");
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut head = String::new();
        while let Some(line) = lines.next_line().await.expect("the request reads") {
            if line.is_empty() {
                break;
            }
            head.push_str(&line);
        }
        assert!(!head.is_empty(), "the fixture receives a request line");
        write.write_all(&reply).await.expect("the reply writes");
        write.flush().await.expect("the reply flushes");
    });
    address
}

fn ok_reply(body: &[u8]) -> Vec<u8> {
    let mut reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    reply.extend_from_slice(body);
    reply
}

/// The client a caller builds for the proxy the host discovered.
fn proxy_client(host: SocketAddr) -> reqwest::Client {
    reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://{host}")).expect("the proxy address is usable"))
        .build()
        .expect("the client is built")
}

fn resolution(host: Option<&SocketAddr>) -> NetworkPathResolution {
    match host {
        Some(host) => NetworkPathResolution {
            network_path: NetworkPath::SystemProxy,
            proxy_host: Some(host.to_string()),
            detail: "the test names the proxy".to_string(),
        },
        None => NetworkPathResolution::direct("the test reaches the source directly"),
    }
}

#[tokio::test]
async fn a_direct_download_is_verified_against_the_pinned_digest() {
    let address = serve_once(ok_reply(BODY)).await;
    let client = reqwest::Client::new();
    let pin = pin(&format!("http://{address}/x.zip"), 1_000);
    let outcome = download_pinned(&client, &pin, &resolution(None))
        .await
        .expect("the source serves the pinned archive");
    assert_eq!(outcome.bytes, BODY);
    assert_eq!(outcome.observed_sha256, digest(BODY));
    assert_eq!(outcome.network_path, NetworkPath::Direct);
    assert!(outcome.proxy_host.is_none());
}

#[tokio::test]
async fn an_archive_whose_digest_differs_is_discarded() {
    let address = serve_once(ok_reply(BODY)).await;
    let client = reqwest::Client::new();
    let mut pin = pin(&format!("http://{address}/x.zip"), 1_000);
    pin.sha256 = digest(b"some other archive");
    let defect = download_pinned(&client, &pin, &resolution(None))
        .await
        .expect_err("a different archive is refused");
    assert!(matches!(defect, DownloadDefect::IntegrityMismatch { .. }));
    assert_eq!(defect.code(), "PROVISIONING_INTEGRITY_FAILURE");
}

#[tokio::test]
async fn an_archive_larger_than_the_pin_is_refused() {
    let address = serve_once(ok_reply(BODY)).await;
    let client = reqwest::Client::new();
    let pin = pin(&format!("http://{address}/x.zip"), 4);
    let defect = download_pinned(&client, &pin, &resolution(None))
        .await
        .expect_err("an oversized archive is not the pinned archive");
    assert!(matches!(defect, DownloadDefect::Oversized { .. }));
}

#[tokio::test]
async fn a_verified_download_is_what_the_run_verifies() {
    let address = serve_once(ok_reply(BODY)).await;
    let client = reqwest::Client::new();
    let pin = pin(&format!("http://{address}/x.zip"), 1_000);
    let outcome = download_pinned(&client, &pin, &resolution(None))
        .await
        .expect("the source serves the pinned archive");

    let manifest = manifest();
    let mut run = downloading();
    run.verify_component(&manifest, "platform-tools", &outcome.bytes, &Sha256Digester)
        .expect("the digest the downloader observed is the pinned one");
    assert_eq!(run.verified, vec!["platform-tools".to_string()]);
}

#[tokio::test]
async fn an_authenticating_proxy_ends_the_run_waiting_for_the_network() {
    let address = serve_once(
        b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"corp\"\r\nContent-Length: 0\r\n\r\n"
            .to_vec(),
    )
    .await;
    let client = proxy_client(address);
    let pin = pin(&format!("http://{address}/x.zip"), 1_000);
    let resolution = resolution(Some(&address));
    let defect = download_pinned(&client, &pin, &resolution)
        .await
        .expect_err("the proxy demands credentials");
    assert_eq!(defect.code(), "PROXY_CREDENTIAL_REQUIRED", "{defect:?}");
    assert_eq!(
        defect.proxy_host(),
        Some(address.to_string().as_str()),
        "{defect:?}"
    );

    let mut run = downloading();
    run.wait_for_network(&defect.detail())
        .expect("a downloading run may wait for the network");
    assert_eq!(run.state, ProvisioningState::WaitingNetwork);
    let record = run.record(ProvisioningRecordInputs {
        provisioning_run_id: "run-1",
        environment_id: "env-1",
        windows_account_sid: "S-1-5-21-1",
        network_path: resolution.network_path.as_str(),
        proxy_host: resolution.proxy_host.as_deref(),
        component_results: Vec::new(),
        started_at: "2026-12-10T00:00:00Z",
        completed_at: Some("2026-12-10T00:01:00Z"),
    });
    assert_eq!(record.state, "WAITING_NETWORK");
    assert_eq!(
        record.proxy_host.as_deref(),
        Some(address.to_string().as_str())
    );
    assert_eq!(record.capability_classification, "REPAIRABLE");
    assert!(record.component_results.is_empty(), "nothing was installed");
}

#[tokio::test]
async fn an_intercepting_proxy_ends_the_run_waiting_for_the_network() {
    // A CONNECT tunnel is established and then answered with bytes that are not
    // TLS, which is what an intercepting proxy does.
    let mut reply = b"HTTP/1.1 200 Connection Established\r\n\r\n".to_vec();
    reply.extend_from_slice(b"this is not a TLS record");
    let address = serve_once(reply).await;
    let client = proxy_client(address);
    let pin = pin("https://dl.example.invalid/platform-tools.zip", 1_000);
    let resolution = resolution(Some(&address));
    let defect = download_pinned(&client, &pin, &resolution)
        .await
        .expect_err("the intercepting proxy cannot carry the archive");
    assert_eq!(
        defect.proxy_host(),
        Some(address.to_string().as_str()),
        "{defect:?}"
    );

    let mut run = downloading();
    run.wait_for_network(&defect.detail())
        .expect("a downloading run may wait for the network");
    assert_eq!(run.state, ProvisioningState::WaitingNetwork);
}

#[tokio::test]
async fn a_source_that_is_not_there_is_not_a_proxy_failure() {
    // Nothing listens on this port, and no proxy is configured.
    let closed = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port is found");
    let address = closed.local_addr().expect("the port has an address");
    drop(closed);
    let client = reqwest::Client::new();
    let pin = pin(&format!("http://{address}/x.zip"), 1_000);
    let defect = download_pinned(&client, &pin, &resolution(None))
        .await
        .expect_err("a closed port serves nothing");
    assert!(
        matches!(defect, DownloadDefect::Unreachable { .. }),
        "{defect:?}"
    );
    assert_eq!(defect.code(), "SOURCE_UNREACHABLE");
}

#[test]
fn the_windows_proxy_configuration_is_classified_from_its_own_report() {
    let direct = classify_netsh_output(
        "Current WinHTTP proxy settings:\n\n    Direct access (no proxy server).\n",
    );
    assert_eq!(direct.network_path.as_str(), "DIRECT");
    assert!(direct.proxy_host.is_none());

    let proxied = classify_netsh_output(
        "Current WinHTTP proxy settings:\n\n    Proxy Server(s) : proxy.corp.example:8080\n    Bypass List     : <local>\n",
    );
    assert_eq!(proxied.network_path.as_str(), "SYSTEM_PROXY");
    assert_eq!(
        proxied.proxy_host.as_deref(),
        Some("proxy.corp.example:8080")
    );

    let pac = classify_netsh_output(
        "Current WinHTTP proxy settings:\n\n    Auto Config URL : http://wpad.example/proxy.pac\n",
    );
    assert_eq!(pac.network_path.as_str(), "PAC");
    assert_eq!(
        pac.proxy_host.as_deref(),
        Some("http://wpad.example/proxy.pac")
    );
}

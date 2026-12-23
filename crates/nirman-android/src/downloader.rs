//! The toolchain downloader of technical architecture §49.4: how the host
//! reaches the network, and the download that feeds digest verification.
//!
//! The downloader resolves the Windows system proxy instead of asking for one. A
//! proxy that demands credentials, or one that intercepts TLS, is a condition the
//! user resolves; it is recorded with the proxy host and reported as
//! `WAITING_NETWORK`, never by prompting for a password or by installing a
//! certificate.

use crate::provisioning::{ComponentPin, DigestVerifier, ProvisioningState, Sha256Digester};
use serde::{Deserialize, Serialize};

/// How the host reaches the network (schema §2.88 `networkPath`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NetworkPath {
    /// No proxy is configured.
    Direct,
    /// A proxy is configured for the machine through WinHTTP or Internet Options.
    SystemProxy,
    /// The host fetches a proxy auto-configuration script.
    Pac,
}

impl NetworkPath {
    /// The wire token of the record.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "DIRECT",
            Self::SystemProxy => "SYSTEM_PROXY",
            Self::Pac => "PAC",
        }
    }
}

/// The classified network path, with the proxy host when there is one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkPathResolution {
    /// The path the host reaches the network by.
    pub network_path: NetworkPath,
    /// The proxy host and port, for a record that has to name it.
    pub proxy_host: Option<String>,
    /// How the path was discovered, for the evidence record.
    pub detail: String,
}

impl NetworkPathResolution {
    /// A host with no proxy configured.
    pub fn direct(detail: impl Into<String>) -> Self {
        Self {
            network_path: NetworkPath::Direct,
            proxy_host: None,
            detail: detail.into(),
        }
    }

    /// Resolve a PAC-configured path with an evaluator, when one is available.
    ///
    /// Without an evaluator the path is returned unchanged: still `PAC`, still
    /// `WAITING_NETWORK`, with the typed [`NetworkWaitReason::PacEvaluationRequired`]
    /// reason. A script that selects a proxy becomes a `SYSTEM_PROXY` path
    /// naming it; a script that selects a direct connection becomes `DIRECT`;
    /// a script the evaluator could not evaluate stays a network wait. A path
    /// that is not PAC-configured is returned unchanged.
    pub fn resolve_pac(
        &self,
        evaluator: Option<&dyn PacEvaluator>,
        target_url: &str,
    ) -> NetworkPathResolution {
        if self.network_path != NetworkPath::Pac {
            return self.clone();
        }
        let Some(evaluator) = evaluator else {
            return self.clone();
        };
        match evaluator.evaluate(self.proxy_host.as_deref(), target_url) {
            PacEvaluation::Proxy { proxy_host } => NetworkPathResolution {
                network_path: NetworkPath::SystemProxy,
                proxy_host: Some(proxy_host.clone()),
                detail: format!(
                    "the PAC script {} selected the proxy {proxy_host} for {target_url}",
                    self.pac_script_label()
                ),
            },
            PacEvaluation::Direct => NetworkPathResolution::direct(format!(
                "the PAC script {} selected a direct connection for {target_url}",
                self.pac_script_label()
            )),
            PacEvaluation::Unavailable { detail } => NetworkPathResolution {
                detail: format!(
                    "the PAC script {} could not be evaluated ({detail}); the path stays a network wait",
                    self.pac_script_label()
                ),
                ..self.clone()
            },
        }
    }

    /// How the PAC script identity reads in a detail line.
    fn pac_script_label(&self) -> String {
        match self.proxy_host.as_deref() {
            Some("wpad") => "from WPAD auto-detection".to_string(),
            Some(script) => script.to_string(),
            None => "of unknown location".to_string(),
        }
    }

    /// The provisioning state this path implies before any download starts.
    ///
    /// A PAC-configured host is `WAITING_NETWORK`: the script has to be
    /// evaluated before any proxy is known, so there is nothing to connect
    /// through yet. `DIRECT` and `SYSTEM_PROXY` name a usable path and begin
    /// `DOWNLOADING`.
    pub fn provisioning_state(&self) -> ProvisioningState {
        match self.network_path {
            NetworkPath::Pac => ProvisioningState::WaitingNetwork,
            NetworkPath::Direct | NetworkPath::SystemProxy => ProvisioningState::Downloading,
        }
    }

    /// The typed reason this path cannot carry a request yet, when it cannot.
    ///
    /// Only a PAC-configured path waits. Its proxy is the output of a script
    /// that Nirman has not evaluated, and it is never assumed to be direct.
    pub fn wait_reason(&self) -> Option<NetworkWaitReason> {
        match self.network_path {
            NetworkPath::Pac => Some(NetworkWaitReason::PacEvaluationRequired {
                script: self.proxy_host.clone(),
            }),
            NetworkPath::Direct | NetworkPath::SystemProxy => None,
        }
    }
}

/// Why a discovered network path cannot carry a request yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkWaitReason {
    /// A PAC script is configured and must be evaluated to select a proxy.
    PacEvaluationRequired {
        /// The script URL, or the `wpad` marker for auto-detection.
        script: Option<String>,
    },
}

impl NetworkWaitReason {
    /// The PAC script this reason names, when it names one.
    pub fn script(&self) -> Option<&str> {
        match self {
            Self::PacEvaluationRequired { script } => script.as_deref(),
        }
    }

    /// The condition, in the words the record keeps.
    pub fn detail(&self) -> String {
        match self {
            Self::PacEvaluationRequired { script: Some(script) } => format!(
                "the PAC script {script} must be evaluated to select a proxy; Nirman neither guesses a proxy nor connects direct"
            ),
            Self::PacEvaluationRequired { script: None } => "PAC auto-detection must be evaluated to select a proxy; Nirman neither guesses a proxy nor connects direct".to_string(),
        }
    }
}

/// The decision a PAC evaluation reached for one target URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacEvaluation {
    /// The script selected this explicit proxy for the target.
    Proxy {
        /// The proxy host and port the script selected.
        proxy_host: String,
    },
    /// The script selected a direct connection for the target.
    Direct,
    /// The script could not be evaluated, so no proxy is known.
    Unavailable {
        /// What the evaluator observed.
        detail: String,
    },
}

/// A pluggable PAC evaluator.
///
/// Nirman embeds no JavaScript engine: evaluating a proxy auto-configuration
/// script is a caller-supplied capability. An implementation receives the
/// script identity ([`NetworkWaitReason::script`]: a script URL, the `wpad`
/// marker for auto-detection, or `None`) and the target URL, and returns one
/// [`PacEvaluation`]. It is a decision surface with no authority: its answer is
/// classified like any other observation, and its absence leaves the host
/// `WAITING_NETWORK`, never direct.
pub trait PacEvaluator {
    /// Evaluate the script for one target URL.
    fn evaluate(&self, script: Option<&str>, target_url: &str) -> PacEvaluation;
}

/// The script the host's own resolver is asked to run.
///
/// It evaluates the configured PAC/WPAD configuration through .NET's system
/// proxy machinery for exactly one target URL. The URL arrives in an
/// environment variable, never spliced into the script text, so no caller
/// input is ever part of the command. `GetProxy` returns the target itself
/// when the script selected a direct connection.
const PAC_RESOLUTION_SCRIPT: &str = "$ErrorActionPreference='Stop'; \
$u=[uri]$env:NIRMAN_PAC_TARGET; \
$p=[System.Net.WebRequest]::GetSystemWebProxy().GetProxy($u); \
if ($null -eq $p -or $p.AbsoluteUri -eq $u.AbsoluteUri) { 'DIRECT' } \
else { $p.AbsoluteUri }";

/// The host's PAC evaluator: .NET's system proxy resolver, invoked through
/// PowerShell.
///
/// Nirman embeds no JavaScript engine (TA §49.4). The script is evaluated by the
/// same Windows machinery that honours it for every other application, and the
/// answer is classified like any other host observation: a script that cannot
/// be evaluated leaves the path `WAITING_NETWORK`, never direct.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPacEvaluator;

impl PacEvaluator for SystemPacEvaluator {
    fn evaluate(&self, _script: Option<&str>, target_url: &str) -> PacEvaluation {
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                PAC_RESOLUTION_SCRIPT,
            ])
            .env("NIRMAN_PAC_TARGET", target_url)
            .output();
        match output {
            Ok(output) if output.status.success() => {
                classify_pac_evaluation_output(&String::from_utf8_lossy(&output.stdout), target_url)
            }
            Ok(output) => PacEvaluation::Unavailable {
                detail: format!("the system proxy resolver exited with {}", output.status),
            },
            Err(error) => PacEvaluation::Unavailable {
                detail: format!("the system proxy resolver could not run ({error})"),
            },
        }
    }
}

/// Classify the resolver's output for one target URL.
///
/// The last non-empty line is the answer: `DIRECT`, or the proxy URI the script
/// selected. A proxy URI is reduced to its `host:port` authority, which is what
/// [`NetworkPathResolution::proxy_host`] records. Anything else is
/// [`PacEvaluation::Unavailable`]: an unreadable answer never becomes a proxy
/// and never becomes direct.
pub fn classify_pac_evaluation_output(output: &str, target_url: &str) -> PacEvaluation {
    let Some(line) = output.lines().map(str::trim).rfind(|line| !line.is_empty()) else {
        return PacEvaluation::Unavailable {
            detail: "the system proxy resolver produced no answer".to_string(),
        };
    };
    if line.eq_ignore_ascii_case("direct") {
        return PacEvaluation::Direct;
    }
    if line.eq_ignore_ascii_case(target_url) {
        return PacEvaluation::Direct;
    }
    let authority = line
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(line)
        .split('/')
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return PacEvaluation::Unavailable {
            detail: format!("the system proxy resolver answered {line:?}, which is not a proxy"),
        };
    }
    PacEvaluation::Proxy {
        proxy_host: authority.to_string(),
    }
}

/// Observe the host's proxy configuration: WinHTTP first, then the signed-in
/// user's Internet Options (TA §49.4).
///
/// The WinHTTP view is the machine-wide one the system itself uses. When it
/// reports direct access, the per-user Internet Options are read next, because a
/// proxy configured there still carries the download. Neither view is read from
/// `HTTP_PROXY`/`HTTPS_PROXY`. The commands are read-only, and their output is
/// classified rather than repeated back as truth.
pub fn observe_system_proxy() -> NetworkPathResolution {
    let winhttp = match std::process::Command::new("netsh")
        .args(["winhttp", "show", "proxy"])
        .output()
    {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout);
            classify_netsh_output(&text)
        }
        Ok(output) => NetworkPathResolution::direct(format!(
            "netsh winhttp show proxy exited with {} so no WinHTTP proxy is configured",
            output.status
        )),
        Err(error) => NetworkPathResolution::direct(format!(
            "netsh winhttp show proxy could not run ({error}) so no WinHTTP proxy is configured"
        )),
    };
    prefer_winhttp(winhttp, read_internet_options())
}

/// The proxy path with WinHTTP taking precedence over Internet Options
/// (TA §49.4): the per-user view is consulted only when the machine-wide one is
/// direct.
fn prefer_winhttp(
    winhttp: NetworkPathResolution,
    internet_options: Option<NetworkPathResolution>,
) -> NetworkPathResolution {
    if winhttp.network_path != NetworkPath::Direct {
        return winhttp;
    }
    match internet_options {
        Some(options) if options.network_path != NetworkPath::Direct => NetworkPathResolution {
            detail: format!(
                "WinHTTP reports direct access; Internet Options report {}",
                options.detail
            ),
            ..options
        },
        _ => winhttp,
    }
}

/// Read the signed-in user's Internet Options proxy configuration.
///
/// The registry view is the one the user sees in the Windows proxy dialog. A
/// failed read is `None`, never an assumed direct connection.
fn read_internet_options() -> Option<NetworkPathResolution> {
    let output = std::process::Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Some(classify_internet_settings_output(&text))
}

/// Classify the `reg query` output of the Internet Settings key.
///
/// The precedence is the one TA §49.4 fixes: an explicit proxy, then a PAC
/// script, then WPAD auto-detection. A value the output does not carry is not
/// invented.
pub fn classify_internet_settings_output(output: &str) -> NetworkPathResolution {
    let mut proxy_enable = false;
    let mut proxy_server: Option<String> = None;
    let mut auto_config_url: Option<String> = None;
    let mut auto_detect = false;
    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let Some(name) = fields.next() else {
            continue;
        };
        let Some(kind) = fields.next() else {
            continue;
        };
        let Some(value) = line.split_once(kind).map(|(_, value)| value.trim()) else {
            continue;
        };
        match name.to_ascii_lowercase().as_str() {
            "proxyenable" => proxy_enable = !matches!(value, "0" | "0x0"),
            "proxyserver" if !value.is_empty() => proxy_server = Some(value.to_string()),
            "autoconfigurl" if !value.is_empty() => auto_config_url = Some(value.to_string()),
            "autodetect" => auto_detect = !matches!(value, "0" | "0x0"),
            _ => {}
        }
    }
    classify_internet_options(
        proxy_enable,
        proxy_server.as_deref(),
        auto_config_url.as_deref(),
        auto_detect,
    )
}

/// Classify Internet Options values: explicit proxy, PAC script, WPAD, direct.
pub fn classify_internet_options(
    proxy_enable: bool,
    proxy_server: Option<&str>,
    auto_config_url: Option<&str>,
    auto_detect: bool,
) -> NetworkPathResolution {
    if proxy_enable && let Some(server) = proxy_server.filter(|server| !server.trim().is_empty()) {
        let host = proxy_host_of(server);
        return NetworkPathResolution {
            network_path: NetworkPath::SystemProxy,
            proxy_host: Some(host.clone()),
            detail: format!("Internet Options name the proxy server {host}"),
        };
    }
    if let Some(url) = auto_config_url.filter(|url| !url.trim().is_empty()) {
        return NetworkPathResolution {
            network_path: NetworkPath::Pac,
            proxy_host: Some(url.to_string()),
            detail: format!("Internet Options name the auto-configuration script {url}"),
        };
    }
    if auto_detect {
        return NetworkPathResolution {
            network_path: NetworkPath::Pac,
            proxy_host: Some("wpad".to_string()),
            detail: "Internet Options enable WPAD auto-detection".to_string(),
        };
    }
    NetworkPathResolution::direct("Internet Options report no proxy")
}

/// The host of a `ProxyServer` value, which may be a per-protocol list such as
/// `http=proxy:8080;https=proxy:8080`.
fn proxy_host_of(value: &str) -> String {
    let mut fallback = None;
    for entry in value.split([';', ' ']).filter(|entry| !entry.is_empty()) {
        let (scheme, target) = entry.split_once('=').unwrap_or(("", entry));
        if scheme.eq_ignore_ascii_case("http") {
            return target.to_string();
        }
        if fallback.is_none() {
            fallback = Some(target.to_string());
        }
    }
    fallback.unwrap_or_else(|| value.to_string())
}

/// Read the WinHTTP proxy configuration, as Windows reports it.
///
/// The command is `netsh winhttp show proxy`, whose output is the machine-wide
/// View of the proxy the system itself uses. A host with no WinHTTP proxy falls
/// back to the per-user Internet Options, which the caller passes in as the PAC
/// URL or proxy string.
pub fn classify_netsh_output(output: &str) -> NetworkPathResolution {
    let lowered = output.to_ascii_lowercase();
    if lowered.contains("direct access") || lowered.contains("no proxy server") {
        return NetworkPathResolution::direct("WinHTTP reports direct access");
    }
    for line in output.lines() {
        let line = line.trim();
        let Some((label, value)) = line.split_once(':') else {
            continue;
        };
        let label = label.trim().to_ascii_lowercase();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        if label.contains("proxy server") {
            return NetworkPathResolution {
                network_path: NetworkPath::SystemProxy,
                proxy_host: Some(value.to_string()),
                detail: format!("WinHTTP reports the proxy server {value}"),
            };
        }
        if label.contains("auto config") || label.contains("pac") {
            return NetworkPathResolution {
                network_path: NetworkPath::Pac,
                proxy_host: Some(value.to_string()),
                detail: format!("WinHTTP reports the auto-configuration script {value}"),
            };
        }
    }
    NetworkPathResolution::direct("WinHTTP reports no proxy")
}

/// The client the downloader uses: the system proxy when there is one, and no
/// proxy credential ever attached. A discovered proxy that cannot be used is a
/// refusal, not a silent fallback to a direct connection; a PAC-configured
/// proxy is a [`DownloadDefect::ProxyEvaluationRequired`] wait, because its
/// proxy is not known until the script is evaluated.
pub fn client_for(resolution: &NetworkPathResolution) -> Result<reqwest::Client, DownloadDefect> {
    if let Some(reason) = resolution.wait_reason() {
        return Err(DownloadDefect::ProxyEvaluationRequired {
            script: reason.script().map(str::to_string),
        });
    }
    let mut builder = reqwest::Client::builder();
    if let Some(proxy_host) = resolution.proxy_host.as_deref() {
        let url = if proxy_host.contains("://") {
            proxy_host.to_string()
        } else {
            format!("http://{proxy_host}")
        };
        let proxy =
            reqwest::Proxy::all(&url).map_err(|error| DownloadDefect::ClientBuildFailed {
                detail: format!("the discovered proxy {proxy_host} is not usable: {error}"),
            })?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|error| DownloadDefect::ClientBuildFailed {
            detail: format!("the download client could not be built: {error}"),
        })
}

/// A download outcome that passed digest verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadOutcome {
    /// The archive bytes, as downloaded and verified.
    pub bytes: Vec<u8>,
    /// The SHA-256 observed over those bytes.
    pub observed_sha256: String,
    /// The path the host reached the network by.
    pub network_path: NetworkPath,
    /// The proxy host the download went through, when there was one.
    pub proxy_host: Option<String>,
}

/// Why a download did not produce a verified archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadDefect {
    /// The proxy demanded credentials. Nirman never prompts for them.
    ProxyCredentialsRequired {
        /// The proxy host and port.
        proxy_host: String,
    },
    /// The proxy could not carry the request: interception, refusal, or reset.
    ProxyBlocked {
        /// The proxy host and port.
        proxy_host: String,
        /// The observed transport failure.
        detail: String,
    },
    /// The network path is PAC-configured: the script must be evaluated before
    /// a proxy is known, and Nirman neither guesses one nor connects direct.
    ProxyEvaluationRequired {
        /// The PAC script URL, or the `wpad` marker for auto-detection.
        script: Option<String>,
    },
    /// The download client could not be built for the discovered path.
    ClientBuildFailed {
        /// The observed reason.
        detail: String,
    },
    /// The source itself could not be reached.
    Unreachable {
        /// The URL that was requested.
        url: String,
        /// The observed transport failure.
        detail: String,
    },
    /// The source answered with a status that is not a success.
    Rejected {
        /// The URL that was requested.
        url: String,
        /// The status the source answered with.
        status: u16,
    },
    /// The archive is larger than the manifest pins, so it is not the archive.
    Oversized {
        /// The component name.
        component: String,
    },
    /// The digest did not match the pin, so the archive is discarded.
    IntegrityMismatch {
        /// The expected digest.
        expected: String,
        /// The digest that was observed.
        observed: String,
    },
}

impl DownloadDefect {
    /// A stable code for logs and typed errors.
    pub fn code(&self) -> &'static str {
        match self {
            Self::ProxyCredentialsRequired { .. } => "PROXY_CREDENTIAL_REQUIRED",
            Self::ProxyBlocked { .. } => "PROXY_BLOCKED",
            Self::ProxyEvaluationRequired { .. } => "PROXY_EVALUATION_REQUIRED",
            Self::ClientBuildFailed { .. } => "DOWNLOAD_CLIENT_BUILD_FAILED",
            Self::Unreachable { .. } => "SOURCE_UNREACHABLE",
            Self::Rejected { .. } => "SOURCE_REJECTED",
            Self::Oversized { .. } => "ARCHIVE_OVERSIZED",
            Self::IntegrityMismatch { .. } => "PROVISIONING_INTEGRITY_FAILURE",
        }
    }

    /// The proxy host this failure names, when it names one.
    pub fn proxy_host(&self) -> Option<&str> {
        match self {
            Self::ProxyCredentialsRequired { proxy_host }
            | Self::ProxyBlocked { proxy_host, .. } => Some(proxy_host),
            _ => None,
        }
    }

    /// The condition, in the words the record keeps.
    pub fn detail(&self) -> String {
        match self {
            Self::ProxyCredentialsRequired { proxy_host } => {
                format!("the proxy {proxy_host} demanded credentials, which Nirman never asks for")
            }
            Self::ProxyBlocked { proxy_host, detail } => {
                format!("the proxy {proxy_host} could not carry the request: {detail}")
            }
            Self::ProxyEvaluationRequired { script } => NetworkWaitReason::PacEvaluationRequired {
                script: script.clone(),
            }
            .detail(),
            Self::ClientBuildFailed { detail } => {
                format!("the download client could not be built: {detail}")
            }
            Self::Unreachable { url, detail } => format!("{url} could not be reached: {detail}"),
            Self::Rejected { url, status } => format!("{url} answered with status {status}"),
            Self::Oversized { component } => {
                format!("the archive of {component} is larger than the manifest pins")
            }
            Self::IntegrityMismatch { expected, observed } => {
                format!("the archive digest {observed} does not match the pinned {expected}")
            }
        }
    }
}

/// How many times a broken transfer is resumed from the bytes already received.
const MAX_RESUME_ATTEMPTS: u32 = 1;

/// Download one pinned component and verify it against its digest.
///
/// The body is read in chunks and held to the size the manifest pins, so a
/// source cannot make the host allocate without limit before the check. A
/// transfer that breaks part-way is resumed with a `Range` request from the
/// bytes already received; a source that ignores the range restarts cleanly.
/// The digest is checked before the bytes are returned, so no caller can
/// install an unverified archive.
pub async fn download_pinned(
    client: &reqwest::Client,
    pin: &ComponentPin,
    resolution: &NetworkPathResolution,
) -> Result<DownloadOutcome, DownloadDefect> {
    // A PAC-configured path has no selected proxy yet. Even if the caller
    // handed in a direct client, the request is refused rather than sent
    // around the proxy the host configured.
    if let Some(reason) = resolution.wait_reason() {
        return Err(DownloadDefect::ProxyEvaluationRequired {
            script: reason.script().map(str::to_string),
        });
    }
    let mut collected: Vec<u8> = Vec::new();
    let mut resumes = 0u32;
    loop {
        let mut request = client.get(&pin.url);
        if !collected.is_empty() {
            request = request.header(
                reqwest::header::RANGE,
                format!("bytes={}-", collected.len()),
            );
        }
        let mut response = request
            .send()
            .await
            .map_err(|error| transport_defect(describe(&error), resolution, pin))?;
        let status = response.status();
        if status == reqwest::StatusCode::PROXY_AUTHENTICATION_REQUIRED {
            return Err(DownloadDefect::ProxyCredentialsRequired {
                proxy_host: resolution
                    .proxy_host
                    .clone()
                    .unwrap_or_else(|| "the configured proxy".to_string()),
            });
        }
        if !status.is_success() {
            return Err(DownloadDefect::Rejected {
                url: pin.url.clone(),
                status: status.as_u16(),
            });
        }
        if !collected.is_empty() {
            // A source that ignored the range answers 200 with the whole
            // archive: the partial bytes are dropped rather than appended to a
            // full body.
            if status != reqwest::StatusCode::PARTIAL_CONTENT {
                collected.clear();
            } else if content_range_start(&response) != Some(collected.len() as u64) {
                // A 206 that covers a different range than the one requested
                // cannot be appended to the bytes already held. Restart from
                // the beginning instead of assembling a corrupt archive.
                collected.clear();
                continue;
            }
        }
        if let Some(length) = response.content_length()
            && collected.len() as u64 + length > pin.bytes
        {
            return Err(DownloadDefect::Oversized {
                component: pin.component.clone(),
            });
        }
        let mut failure = None;
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    if collected.len() as u64 + chunk.len() as u64 > pin.bytes {
                        return Err(DownloadDefect::Oversized {
                            component: pin.component.clone(),
                        });
                    }
                    collected.extend_from_slice(&chunk);
                }
                Ok(None) => break,
                Err(error) => {
                    failure = Some(describe(&error));
                    break;
                }
            }
        }
        match failure {
            Some(_) if resumes < MAX_RESUME_ATTEMPTS && !collected.is_empty() => {
                resumes += 1;
                continue;
            }
            Some(detail) => return Err(transport_defect(detail, resolution, pin)),
            None => break,
        }
    }
    let observed_sha256 = Sha256Digester.sha256_hex(&collected);
    if observed_sha256 != pin.sha256 {
        return Err(DownloadDefect::IntegrityMismatch {
            expected: pin.sha256.clone(),
            observed: observed_sha256,
        });
    }
    Ok(DownloadOutcome {
        bytes: collected,
        observed_sha256,
        network_path: resolution.network_path,
        proxy_host: resolution.proxy_host.clone(),
    })
}

/// The first byte position a `206 Partial Content` response covers, from its
/// `Content-Range: bytes START-END/TOTAL` header.
///
/// A resumed transfer may only be appended when this equals the number of
/// bytes already held. A missing or unparsable header is `None`, which is
/// treated as a mismatch: the partial bytes are discarded rather than trusted.
fn content_range_start(response: &reqwest::Response) -> Option<u64> {
    let value = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, _total) = rest.split_once('/')?;
    let (start, _end) = range.split_once('-')?;
    start.trim().parse().ok()
}

/// The defect for a transport failure: when a proxy is in the path it is the
/// proxy's failure, because an intercepting proxy and a refusing one look the
/// same from here and neither is repaired by repeating the request.
fn transport_defect(
    detail: String,
    resolution: &NetworkPathResolution,
    pin: &ComponentPin,
) -> DownloadDefect {
    match resolution.proxy_host.clone() {
        Some(proxy_host) => DownloadDefect::ProxyBlocked { proxy_host, detail },
        None => DownloadDefect::Unreachable {
            url: pin.url.clone(),
            detail,
        },
    }
}

/// The transport failure and its causes, as one line the record can keep.
fn describe(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provisioning::DigestVerifier;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    const BODY: &[u8] = b"nirman pinned archive bytes, long enough to be split";

    fn digest(bytes: &[u8]) -> String {
        Sha256Digester.sha256_hex(bytes)
    }

    fn pin(url: &str, size: u64) -> ComponentPin {
        ComponentPin {
            component: "platform-tools".to_string(),
            version: "1.0.0".to_string(),
            url: url.to_string(),
            sha256: digest(BODY),
            bytes: size,
            license: "android-sdk-license".to_string(),
            license_sha256: digest(b"licence text"),
            install_path: "sdk/platform-tools".to_string(),
        }
    }

    fn direct() -> NetworkPathResolution {
        NetworkPathResolution::direct("the test reaches the source directly")
    }

    /// Read one request head from a connection, returning it as one string.
    async fn request_head(
        lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    ) -> String {
        let mut head = String::new();
        while let Some(line) = lines.next_line().await.expect("the request reads") {
            if line.is_empty() {
                break;
            }
            head.push_str(&line);
            head.push('\n');
        }
        head
    }

    #[test]
    fn winhttp_takes_precedence_over_internet_options() {
        let winhttp = NetworkPathResolution {
            network_path: NetworkPath::SystemProxy,
            proxy_host: Some("machine-proxy:8080".to_string()),
            detail: "WinHTTP names a proxy".to_string(),
        };
        let options = classify_internet_options(true, Some("user-proxy:9090"), None, false);
        let resolution = prefer_winhttp(winhttp, Some(options.clone()));
        assert_eq!(resolution.proxy_host.as_deref(), Some("machine-proxy:8080"));

        let direct_winhttp = NetworkPathResolution::direct("WinHTTP reports direct access");
        let resolution = prefer_winhttp(direct_winhttp, Some(options));
        assert_eq!(resolution.network_path, NetworkPath::SystemProxy);
        assert_eq!(resolution.proxy_host.as_deref(), Some("user-proxy:9090"));
    }

    #[test]
    fn internet_options_are_classified_explicit_then_pac_then_wpad() {
        let explicit = classify_internet_settings_output(
            "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings\n    ProxyEnable    REG_DWORD    0x1\n    ProxyServer    REG_SZ    http=proxy.corp.example:8080;https=proxy.corp.example:8080\n    AutoConfigURL    REG_SZ\n",
        );
        assert_eq!(explicit.network_path, NetworkPath::SystemProxy);
        assert_eq!(
            explicit.proxy_host.as_deref(),
            Some("proxy.corp.example:8080")
        );

        let pac = classify_internet_settings_output(
            "    ProxyEnable    REG_DWORD    0x0\n    AutoConfigURL    REG_SZ    http://wpad.example/proxy.pac\n",
        );
        assert_eq!(pac.network_path, NetworkPath::Pac);
        assert_eq!(
            pac.proxy_host.as_deref(),
            Some("http://wpad.example/proxy.pac")
        );

        let wpad = classify_internet_options(false, None, None, true);
        assert_eq!(wpad.network_path, NetworkPath::Pac);
        assert_eq!(wpad.proxy_host.as_deref(), Some("wpad"));

        let direct = classify_internet_options(false, None, None, false);
        assert_eq!(direct.network_path, NetworkPath::Direct);
        assert!(direct.proxy_host.is_none());
    }

    #[tokio::test]
    async fn a_broken_transfer_resumes_with_a_range_request() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the fixture binds");
        let address = listener.local_addr().expect("the fixture has an address");
        let split = BODY.len() / 2;
        tokio::spawn(async move {
            // First request: the full length is promised, half the body arrives,
            // and the connection drops.
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let first = request_head(&mut lines).await;
            assert!(!first.to_ascii_lowercase().contains("range:"));
            write
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        BODY.len()
                    )
                    .as_bytes(),
                )
                .await
                .expect("the head writes");
            write
                .write_all(&BODY[..split])
                .await
                .expect("the partial body writes");
            write.flush().await.expect("the partial body flushes");
            drop(write);

            // Second request: the client resumes from the bytes it holds.
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let second = request_head(&mut lines).await;
            assert!(
                second
                    .to_ascii_lowercase()
                    .contains(&format!("range: bytes={split}-")),
                "{second}"
            );
            let rest = &BODY[split..];
            write
                .write_all(
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {split}-{}/{}\r\nConnection: close\r\n\r\n",
                        rest.len(),
                        BODY.len() - 1,
                        BODY.len()
                    )
                    .as_bytes(),
                )
                .await
                .expect("the head writes");
            write.write_all(rest).await.expect("the rest writes");
            write.flush().await.expect("the rest flushes");
        });

        let client = reqwest::Client::new();
        let pin = pin(&format!("http://{address}/x.zip"), 1_000);
        let outcome = download_pinned(&client, &pin, &direct())
            .await
            .expect("the resumed archive is the pinned one");
        assert_eq!(outcome.bytes, BODY);
        assert_eq!(outcome.observed_sha256, digest(BODY));
    }

    #[tokio::test]
    async fn a_resumed_response_for_another_range_restarts_instead_of_corrupting() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the fixture binds");
        let address = listener.local_addr().expect("the fixture has an address");
        let split = BODY.len() / 2;
        tokio::spawn(async move {
            // First request: half the body arrives, then the connection drops.
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let _ = request_head(&mut lines).await;
            let _ = write
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        BODY.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = write.write_all(&BODY[..split]).await;
            let _ = write.flush().await;
            drop(write);

            // Second request: the client asks to resume, but the source answers
            // a different range. Appending it would corrupt the archive.
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let second = request_head(&mut lines).await;
            assert!(
                second
                    .to_ascii_lowercase()
                    .contains(&format!("range: bytes={split}-")),
                "{second}"
            );
            let _ = write
                .write_all(
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {split}\r\nContent-Range: bytes 0-{}/{}\r\nConnection: close\r\n\r\n",
                        split - 1,
                        BODY.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = write.write_all(&BODY[..split]).await;
            let _ = write.flush().await;
            drop(write);

            // Third request: the client restarted, so it asks for the whole body.
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let third = request_head(&mut lines).await;
            assert!(
                !third.to_ascii_lowercase().contains("range:"),
                "a restarted transfer asks for the whole body: {third}"
            );
            let _ = write
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        BODY.len()
                    )
                    .as_bytes(),
                )
                .await;
            let _ = write.write_all(BODY).await;
            let _ = write.flush().await;
        });

        let client = reqwest::Client::new();
        let pin = pin(&format!("http://{address}/x.zip"), 1_000);
        let outcome = download_pinned(&client, &pin, &direct())
            .await
            .expect("the restarted archive is the pinned one");
        assert_eq!(outcome.bytes, BODY);
    }

    #[tokio::test]
    async fn an_oversized_stream_is_stopped_before_the_whole_body_is_held() {
        // No Content-Length: only the streaming cap can stop this body.
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("the fixture binds");
        let address = listener.local_addr().expect("the fixture has an address");
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("the fixture accepts");
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let _ = request_head(&mut lines).await;
            write
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
                .await
                .expect("the head writes");
            // Many times the pinned size, written in bounded chunks.
            for _ in 0..64 {
                if write.write_all(&[0u8; 1024]).await.is_err() {
                    break;
                }
            }
            let _ = write.flush().await;
        });

        let client = reqwest::Client::new();
        let pin = pin(&format!("http://{address}/x.zip"), 4);
        let defect = download_pinned(&client, &pin, &direct())
            .await
            .expect_err("an archive larger than the pin is refused");
        assert!(
            matches!(defect, DownloadDefect::Oversized { .. }),
            "{defect:?}"
        );
    }

    #[test]
    fn a_pac_configured_proxy_is_waiting_for_the_network_and_never_direct() {
        use crate::provisioning::ProvisioningState;

        let pac =
            classify_internet_options(false, None, Some("http://wpad.example/proxy.pac"), false);
        assert_eq!(pac.network_path, NetworkPath::Pac);
        assert_eq!(pac.provisioning_state(), ProvisioningState::WaitingNetwork);
        assert_eq!(
            pac.wait_reason(),
            Some(NetworkWaitReason::PacEvaluationRequired {
                script: Some("http://wpad.example/proxy.pac".to_string())
            })
        );
        let reason = pac.wait_reason().expect("the PAC path waits");
        assert!(
            reason
                .detail()
                .contains("neither guesses a proxy nor connects direct"),
            "{}",
            reason.detail()
        );
        let defect = client_for(&pac).expect_err("a PAC path has no proxy to connect through");
        assert_eq!(defect.code(), "PROXY_EVALUATION_REQUIRED");

        // WPAD auto-detection is the same wait: the script is not known yet.
        let wpad = classify_internet_options(false, None, None, true);
        assert_eq!(wpad.provisioning_state(), ProvisioningState::WaitingNetwork);
        assert!(client_for(&wpad).is_err());

        // And a PAC script reported by WinHTTP is classified the same way.
        let winhttp = classify_netsh_output(
            "Current WinHTTP proxy settings:\n\n    Auto Config URL : http://wpad.example/proxy.pac\n",
        );
        assert_eq!(
            winhttp.provisioning_state(),
            ProvisioningState::WaitingNetwork
        );
    }

    #[test]
    fn direct_and_explicit_proxy_paths_build_a_client() {
        use crate::provisioning::ProvisioningState;

        let direct = NetworkPathResolution::direct("no proxy");
        assert_eq!(direct.provisioning_state(), ProvisioningState::Downloading);
        assert!(direct.wait_reason().is_none());
        client_for(&direct).expect("a direct client is built");

        let explicit =
            classify_internet_options(true, Some("proxy.corp.example:8080"), None, false);
        assert_eq!(explicit.network_path, NetworkPath::SystemProxy);
        assert_eq!(
            explicit.provisioning_state(),
            ProvisioningState::Downloading
        );
        client_for(&explicit).expect("an explicit-proxy client is built");
    }

    #[tokio::test]
    async fn a_pac_resolution_refuses_the_download_before_connecting() {
        let pac =
            classify_internet_options(false, None, Some("http://wpad.example/proxy.pac"), false);
        let pin = pin("https://dl.example.invalid/platform-tools.zip", 1_000);
        let defect = download_pinned(&reqwest::Client::new(), &pin, &pac)
            .await
            .expect_err("a PAC path is not downloaded direct");
        assert!(
            matches!(defect, DownloadDefect::ProxyEvaluationRequired { .. }),
            "{defect:?}"
        );
        assert_eq!(defect.code(), "PROXY_EVALUATION_REQUIRED");
    }

    /// A PAC evaluator that answers with a fixed decision and records what it
    /// was asked.
    struct FakePacEvaluator {
        decision: PacEvaluation,
        seen: std::cell::RefCell<Vec<(Option<String>, String)>>,
    }

    impl FakePacEvaluator {
        fn answering(decision: PacEvaluation) -> Self {
            Self {
                decision,
                seen: std::cell::RefCell::new(Vec::new()),
            }
        }
    }

    impl PacEvaluator for FakePacEvaluator {
        fn evaluate(&self, script: Option<&str>, target_url: &str) -> PacEvaluation {
            self.seen
                .borrow_mut()
                .push((script.map(str::to_string), target_url.to_string()));
            self.decision.clone()
        }
    }

    fn pac() -> NetworkPathResolution {
        classify_internet_options(false, None, Some("http://wpad.example/proxy.pac"), false)
    }

    #[test]
    fn a_pac_path_without_an_evaluator_stays_waiting_for_the_network() {
        use crate::provisioning::ProvisioningState;

        let unresolved = pac().resolve_pac(None, "https://dl.example.invalid/x.zip");
        assert_eq!(
            unresolved,
            pac(),
            "nothing was observed, so nothing changes"
        );
        assert_eq!(unresolved.network_path, NetworkPath::Pac);
        assert_eq!(
            unresolved.provisioning_state(),
            ProvisioningState::WaitingNetwork
        );
        assert_eq!(
            unresolved.wait_reason(),
            Some(NetworkWaitReason::PacEvaluationRequired {
                script: Some("http://wpad.example/proxy.pac".to_string())
            })
        );
    }

    #[test]
    fn a_pac_evaluator_resolves_the_script_to_an_explicit_proxy() {
        use crate::provisioning::ProvisioningState;

        let evaluator = FakePacEvaluator::answering(PacEvaluation::Proxy {
            proxy_host: "proxy.corp.example:8080".to_string(),
        });
        let target = "https://dl.example.invalid/platform-tools.zip";
        let resolved = pac().resolve_pac(Some(&evaluator), target);

        // The evaluator was given the script identity and the target URL.
        assert_eq!(
            *evaluator.seen.borrow(),
            vec![(
                Some("http://wpad.example/proxy.pac".to_string()),
                target.to_string()
            )]
        );
        assert_eq!(resolved.network_path, NetworkPath::SystemProxy);
        assert_eq!(
            resolved.proxy_host.as_deref(),
            Some("proxy.corp.example:8080")
        );
        assert!(resolved.detail.contains(target), "{}", resolved.detail);
        assert_eq!(
            resolved.provisioning_state(),
            ProvisioningState::Downloading
        );
        assert!(resolved.wait_reason().is_none());
        // The resolved path carries a usable client, and the proxy is in it.
        client_for(&resolved).expect("the evaluated proxy builds a client");
    }

    #[test]
    fn a_pac_evaluator_that_selects_direct_is_recorded_as_direct() {
        let evaluator = FakePacEvaluator::answering(PacEvaluation::Direct);
        let resolved = pac().resolve_pac(Some(&evaluator), "https://dl.example.invalid/x.zip");
        assert_eq!(resolved.network_path, NetworkPath::Direct);
        assert!(resolved.proxy_host.is_none());
        assert!(resolved.detail.contains("direct connection"));
    }

    #[test]
    fn a_pac_evaluator_that_cannot_evaluate_leaves_the_typed_wait() {
        let evaluator = FakePacEvaluator::answering(PacEvaluation::Unavailable {
            detail: "the script calls an unsupported function".to_string(),
        });
        let unresolved = pac().resolve_pac(Some(&evaluator), "https://dl.example.invalid/x.zip");
        assert_eq!(unresolved.network_path, NetworkPath::Pac);
        assert_eq!(
            unresolved.wait_reason(),
            Some(NetworkWaitReason::PacEvaluationRequired {
                script: Some("http://wpad.example/proxy.pac".to_string())
            }),
            "a failed evaluation is never an assumed direct connection"
        );
        assert!(
            unresolved.detail.contains("unsupported function"),
            "{}",
            unresolved.detail
        );
    }

    #[test]
    fn a_non_pac_path_is_unchanged_by_pac_resolution() {
        let evaluator = FakePacEvaluator::answering(PacEvaluation::Proxy {
            proxy_host: "proxy.corp.example:8080".to_string(),
        });
        let direct = NetworkPathResolution::direct("no proxy");
        assert_eq!(
            direct.resolve_pac(Some(&evaluator), "https://dl.example.invalid/x.zip"),
            direct
        );
        assert!(
            evaluator.seen.borrow().is_empty(),
            "an evaluator is not consulted when the path is not PAC"
        );
    }

    #[test]
    fn the_system_resolver_answer_is_classified_not_trusted() {
        let target = "https://dl.example.invalid/x.zip";
        // The resolver answers with a proxy URI; only its authority is kept.
        assert_eq!(
            classify_pac_evaluation_output("http://proxy.corp.example:8080/\r\n", target),
            PacEvaluation::Proxy {
                proxy_host: "proxy.corp.example:8080".to_string()
            }
        );
        assert_eq!(
            classify_pac_evaluation_output("proxy.corp.example:8080\n", target),
            PacEvaluation::Proxy {
                proxy_host: "proxy.corp.example:8080".to_string()
            }
        );
        // A direct selection is the explicit token, or the target itself.
        assert_eq!(
            classify_pac_evaluation_output("DIRECT\n", target),
            PacEvaluation::Direct
        );
        assert_eq!(
            classify_pac_evaluation_output(target, target),
            PacEvaluation::Direct
        );
    }

    #[test]
    fn an_unreadable_resolver_answer_is_unavailable_never_direct() {
        let target = "https://dl.example.invalid/x.zip";
        for output in ["", "   \r\n", "an error occurred", "not a proxy uri"] {
            assert!(
                matches!(
                    classify_pac_evaluation_output(output, target),
                    PacEvaluation::Unavailable { .. }
                ),
                "{output:?}"
            );
        }
    }
}

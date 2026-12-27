//! `NirmanSupervisor.exe` — the authoritative local control plane (TA §57.2).
//!
//! M2 scope: the durable ledger, the task scheduler, the event stream, the
//! restart recovery scan, and the `SupervisorConnection` command loop over a
//! Windows named pipe.
//!
//! The supervisor owns task state. The UI sends commands and receives
//! projections; it never writes state.

mod android;
// The M5 tool surface: `workspace.apply_patch` is wired to the command registry
// now, and the remaining tools are exercised by the broker's unit tests until
// the agent loop claims them. Keeping them compiled here is deliberate.
#[allow(dead_code)]
mod tools;
// `artifact.build`: the policy-authorized, workspace-contained Gradle build
// recorded as durable events (M5/M10).
mod artifact_build;
// `artifact.export`: the canonical local deployment export served by the
// single-threaded artifact exporter (BS §78, TA §83).
mod export;
// `settings.update_provider`: profile validation, keychain credential storage,
// and profile persistence (BS §11.2; ADR-208).
mod settings;
// The per-user discovery record and singleton lifecycle (TA §57.3, §57.4).
mod instance;
// Event-stream replay and snapshot cutover (BS §76.3).
mod replay;
// The §76.2 sensitive-field policy, driven by the command registry.
mod redaction;
// Startup rehydration and the idempotent execution tick (TA §7.1, §57.4).
mod runtime;
// Terminal sessions and sequenced output (BS §76.1, TA §57.7).
use nirman_supervisor::terminal_commands;
// The bounded single-worker agent cycle behind `agent.loop.run`; it hosts a
// real `NirmanWorker.exe` over a named pipe, so it is a Windows-only path.
#[cfg(windows)]
mod agent_loop;

use instance::DiscoveryRecord;
use nirman_control_plane::{Ledger, LedgerError, TaskScheduler};
use nirman_domain::lifecycle::TaskExecutionState;
use nirman_domain::provider::{ProviderFailure, ProviderProfile};
use nirman_ipc::{
    CommandSpec, EventRange, SCHEMA_VERSION, SUPERVISOR_PIPE_NAME, TransactionDomain,
    UICommandEnvelope, UIErrorCode, UIErrorEnvelope, UIResponseEnvelope, UIResponseStatus,
    WorkerRole, resolve_command_kind,
};
use nirman_provider::credential::OsCredentialStore;
use nirman_provider::{ModelRequest, ProviderRuntime};
use nirman_supervisor::orchestration;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

/// How often a running provider call re-reads its task's ledger state.
const CANCELLATION_POLL_INTERVAL: Duration = Duration::from_millis(200);

/// The supervisor's shared state.
struct State {
    ledger: Ledger,
    provider: ProviderRuntime<OsCredentialStore>,
    /// Cancelled when the supervisor shuts down; every provider call derives
    /// its own child token from it.
    shutdown: CancellationToken,
    /// One async lock per idempotency key, so a key's lookup, execution, and
    /// store cannot interleave with another command carrying the same key.
    idempotency_locks: IdempotencyLocks,
    /// One async lock per project: a project's commands serialize while
    /// different projects proceed concurrently (TA §45.3, §7.2).
    project_locks: ProjectLocks,
    /// The execution service: startup rehydration and the idempotent tick.
    runtime: runtime::RuntimeService,
    /// The stable per-installation identity this supervisor was started under.
    /// It is what a `SupervisorConnection` handshake must present (TA §57.3).
    installation_id: String,
    /// Identity of this supervisor instance, echoed to a handshake client.
    supervisor_instance_id: String,
    /// The string form of this supervisor's own token user SID, the value a
    /// connecting peer's user must match (TA §57.3; ADR-267 rule 5).
    authenticated_user_sid: String,
    /// The Windows session this supervisor serves.
    session_id: u32,
    /// Which client image this installation admits on its pipe (TA §57.3).
    peer_policy: PeerPolicy,
    /// The single-threaded artifact exporter behind `artifact.export`.
    exports: export::ExportService,
    /// Live terminal sessions and their sequenced output.
    terminals: terminal_commands::TerminalManager,
}

/// The per-key idempotency locks.
#[derive(Default)]
struct IdempotencyLocks {
    inner: AsyncMutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl IdempotencyLocks {
    /// Acquire the lock for one idempotency key, creating it on first use.
    async fn lock(&self, key: &str) -> OwnedMutexGuard<()> {
        let mutex = {
            let mut map = self.inner.lock().await;
            Arc::clone(map.entry(key.to_owned()).or_default())
        };
        mutex.lock_owned().await
    }
}

/// The per-project command locks.
///
/// TA §45.3 serializes writes per project revision while independent read-only
/// analysis proceeds concurrently, and TA §7.2 requires that no project starve
/// another. One lock per project gives exactly that: commands of one project
/// run one at a time, commands of different projects never wait for each
/// other. The map is small (one entry per open project) and never evicted,
/// because evicting a lock another command still holds would create two locks
/// for one project.
#[derive(Default)]
struct ProjectLocks {
    inner: AsyncMutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl ProjectLocks {
    /// The lock entry for one project, creating it on first use.
    async fn entry(&self, project: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.inner.lock().await;
        Arc::clone(map.entry(project.to_owned()).or_default())
    }

    /// Acquire the lock for one project.
    async fn lock(&self, project: &str) -> OwnedMutexGuard<()> {
        self.entry(project).await.lock_owned().await
    }
}

/// The parsed command line.
enum Invocation {
    /// Serve the control plane against the optional ledger path.
    Run { db: Option<PathBuf> },
    /// Print the version and exit.
    Version,
    /// Print usage and exit.
    Help,
}

/// Parse the supervisor arguments.
///
/// TA §57.3: the pipe name is discovered from the supervisor's per-user
/// discovery record, so it is never accepted from the command line (or the
/// environment). There is deliberately no `--pipe` option.
fn parse_args(args: &[String]) -> Result<Invocation, String> {
    let mut db: Option<PathBuf> = None;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--version" | "-V" => return Ok(Invocation::Version),
            "--help" | "-h" => return Ok(Invocation::Help),
            "--db" => {
                index += 1;
                db = args.get(index).map(PathBuf::from);
            }
            other => return Err(format!("unknown argument {other}")),
        }
        index += 1;
    }
    Ok(Invocation::Run { db })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db = match parse_args(&args) {
        Ok(Invocation::Version) => {
            println!("NirmanSupervisor {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Ok(Invocation::Help) => {
            println!("NirmanSupervisor — Nirman local control plane");
            println!("usage: NirmanSupervisor [--db <path>]");
            return;
        }
        Ok(Invocation::Run { db }) => db,
        Err(error) => {
            eprintln!("NirmanSupervisor: {error}");
            std::process::exit(2);
        }
    };

    let db_path = db.unwrap_or_else(default_db_path);
    let identity = match supervisor_identity() {
        Ok(identity) => identity,
        Err(error) => {
            eprintln!("NirmanSupervisor: cannot resolve the installation identity: {error}");
            std::process::exit(6);
        }
    };
    // TA §57.3: the supervisor's own authenticated identity is resolved once,
    // before the pipe exists, and every accepted peer is compared with it.
    let own = match own_peer_identity(identity.session_id) {
        Ok(own) => own,
        Err(error) => {
            eprintln!("NirmanSupervisor: cannot resolve its own Windows identity: {error}");
            std::process::exit(6);
        }
    };

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("NirmanSupervisor: cannot start the runtime: {error}");
            std::process::exit(5);
        }
    };

    // TA §57.4: the singleton is acquired before the ledger is opened. A
    // second supervisor for this user and installation exits here, having
    // touched neither the ledger nor the running instance's discovery record.
    // The pipe is a Tokio resource, so the acquire runs inside the runtime
    // context even though no task is spawned yet.
    #[cfg(windows)]
    let server = {
        let _enter = runtime.enter();
        match acquire_singleton_pipe(&identity.pipe_name) {
            Ok(server) => server,
            Err(error) => {
                eprintln!(
                    "NirmanSupervisor: another supervisor already owns installation pipe '{}': {error}",
                    identity.pipe_name
                );
                std::process::exit(6);
            }
        }
    };
    #[cfg(not(windows))]
    let _ = &identity;

    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ledger = match Ledger::open(&db_path) {
        Ok(ledger) => ledger,
        Err(error) => {
            eprintln!("NirmanSupervisor: cannot open the ledger: {error}");
            std::process::exit(4);
        }
    };

    // TA §57.4's recovery scan: reconcile workers, effects, terminals,
    // devices, and previews from durable state, then emit the recovery stream
    // events and run one fair-share tick per project.
    let runtime_service = runtime::RuntimeService::default();
    let now = runtime::now_epoch_seconds();
    match runtime_service.rehydrate(&ledger, now) {
        Ok(report) => {
            if !report.is_empty() {
                println!("NirmanSupervisor: recovery reconciled {}", report.summary());
            }
            if let Err(error) = runtime_service.record_rehydration(&ledger, &report, now) {
                eprintln!("NirmanSupervisor: the recovery events could not be recorded: {error}");
            }
            if let Err(error) = runtime_service.tick_all(&ledger, now) {
                eprintln!("NirmanSupervisor: the startup runtime tick failed: {error}");
            }
        }
        Err(error) => eprintln!("NirmanSupervisor: recovery scan failed: {error}"),
    }

    let provider = match ProviderRuntime::new(OsCredentialStore::new()) {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("NirmanSupervisor: cannot build the provider runtime: {error}");
            std::process::exit(4);
        }
    };

    let shutdown = CancellationToken::new();
    let export_root = default_export_root();
    if let Err(error) = std::fs::create_dir_all(&export_root) {
        eprintln!(
            "NirmanSupervisor: cannot create the export root {}: {error}",
            export_root.display()
        );
        std::process::exit(4);
    }
    let record = identity.record;
    let state = Arc::new(State {
        ledger,
        provider,
        shutdown: shutdown.clone(),
        idempotency_locks: IdempotencyLocks::default(),
        project_locks: ProjectLocks::default(),
        runtime: runtime_service,
        installation_id: record.installation_id.clone(),
        supervisor_instance_id: record.supervisor_instance_id.clone(),
        authenticated_user_sid: own.authenticated_user_sid,
        session_id: own.session_id,
        peer_policy: own.peer_policy,
        exports: export::ExportService::new(export_root),
        terminals: terminal_commands::TerminalManager::default(),
    });

    #[cfg(windows)]
    {
        // Publish only now that the singleton pipe exists, and read it back so
        // a half-written record fails startup instead of leaving `Nirman.exe`
        // unable to discover the pipe.
        let record_path = discovery_record_path();
        let published = write_discovery_record_at(&record_path, &record)
            .and_then(|()| read_discovery_record_at(&record_path))
            .map(|read_back| read_back == record);
        match published {
            Ok(true) => println!(
                "NirmanSupervisor discovery record {} names pipe {}",
                record_path.display(),
                record.pipe_name
            ),
            Ok(false) | Err(_) => {
                eprintln!(
                    "NirmanSupervisor: cannot publish the discovery record {}",
                    record_path.display()
                );
                std::process::exit(6);
            }
        }
        runtime.block_on(serve(state, server, &identity.pipe_name));
        shutdown.cancel();
        // Only the owner removes the record: a later instance may already
        // have replaced it after a crash, and it is not ours to delete.
        if let Err(error) =
            instance::clear_record_if_owned(&record_path, &record.supervisor_instance_id)
        {
            eprintln!("NirmanSupervisor: the discovery record could not be cleared: {error}");
        }
    }
    #[cfg(not(windows))]
    {
        runtime.block_on(serve(state));
        shutdown.cancel();
    }
}

/// The per-user data root.
fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn default_db_path() -> PathBuf {
    local_app_data().join("Nirman").join("state.db")
}

/// The supervisor-owned root every local deployment export must stay inside.
///
/// The documented default is `<LOCALAPPDATA>\Nirman\exports`. It is
/// configuration of this process, never a command payload field: a caller can
/// name a destination, but only a destination under this root is approved.
/// Tests override it by constructing [`export::ExportService`] with a
/// temporary root; there is no user-facing switch, because the only supported
/// deployment destination is the approved local filesystem location.
fn default_export_root() -> PathBuf {
    local_app_data().join("Nirman").join("exports")
}

/// Read or create the stable per-installation identity.
fn installation_id() -> std::io::Result<String> {
    let path = local_app_data().join("Nirman").join("installation-id");
    if let Ok(value) = std::fs::read_to_string(&path) {
        let value = value.trim();
        if !value.is_empty() {
            return Ok(value.to_owned());
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let value = unique_token();
    std::fs::write(&path, &value)?;
    Ok(value)
}

/// Derive the production pipe name from the installation identity, the user's
/// data root, and the current Windows session (TA §57.3).
///
/// `SUPERVISOR_PIPE_NAME` is only the base: it is the record's default and the
/// test fixture, never the production name by itself. Two users on one host
/// (different data roots), two installations (different identities), and two
/// sessions of one user never share a name. The session is read through
/// `ProcessIdToSessionId` at startup (ADR-267) and is part of both the digest
/// and the readable suffix, so an operator can tell which session a published
/// name belongs to.
fn supervisor_pipe_name(installation_id: &str, user_root: &Path, session_id: u32) -> String {
    let mut hasher = Sha256::new();
    hasher.update(installation_id.as_bytes());
    hasher.update(b"\0");
    hasher.update(user_root.to_string_lossy().as_bytes());
    hasher.update(b"\0");
    hasher.update(session_id.to_le_bytes());
    let digest = hasher.finalize();
    let mut prefix = [0u8; 8];
    prefix.copy_from_slice(&digest[..8]);
    format!(
        "{SUPERVISOR_PIPE_NAME}-s{session_id}-{:016x}",
        u64::from_be_bytes(prefix)
    )
}

/// The Windows session this supervisor serves (TA §57.3, ADR-267).
#[cfg(windows)]
fn current_session_discriminator() -> std::io::Result<u32> {
    nirman_supervisor::win32_pipe::current_session_id()
}

/// The session discriminator on a host with no Windows sessions.
#[cfg(not(windows))]
fn current_session_discriminator() -> std::io::Result<u32> {
    Ok(0)
}

/// The supervisor's own authenticated identity, resolved once at startup.
struct SupervisorPeerIdentity {
    /// The string form of this process's token user SID (TA §57.3).
    authenticated_user_sid: String,
    /// The Windows session this supervisor serves.
    session_id: u32,
    /// Which client image this installation admits on its pipe.
    peer_policy: PeerPolicy,
}

/// Resolve the supervisor's own user SID and the peer policy of its own image.
///
/// The SID comes from this process's token through the ADR-267 module, and the
/// policy comes from where this image lives ([`peer_policy`]). Neither is read
/// from the environment or from a caller.
#[cfg(windows)]
fn own_peer_identity(session_id: u32) -> std::io::Result<SupervisorPeerIdentity> {
    let authenticated_user_sid = nirman_supervisor::win32_pipe::current_user_sid()?;
    let image = std::env::current_exe()?;
    Ok(SupervisorPeerIdentity {
        authenticated_user_sid,
        session_id,
        peer_policy: peer_policy(&image),
    })
}

/// The peer identity of a host with no Windows sessions.
#[cfg(not(windows))]
fn own_peer_identity(session_id: u32) -> std::io::Result<SupervisorPeerIdentity> {
    Ok(SupervisorPeerIdentity {
        authenticated_user_sid: String::new(),
        session_id,
        peer_policy: PeerPolicy::Installed {
            ui_image: PathBuf::new(),
        },
    })
}

/// The per-user discovery record path.
fn discovery_record_path() -> PathBuf {
    local_app_data()
        .join("Nirman")
        .join("supervisor-discovery.json")
}

/// The identity this supervisor instance would serve under.
struct SupervisorIdentity {
    /// The Windows session the pipe name is discriminated by (TA §57.3).
    session_id: u32,
    /// The pipe name derived from the installation and user root.
    pipe_name: String,
    /// The record to publish once the singleton pipe exists.
    record: DiscoveryRecord,
}

/// Compute this instance's identity without touching the discovery record.
///
/// TA §57.4: a second supervisor must terminate before it opens the ledger, so
/// the record is published only after the singleton pipe is held (see
/// [`main`]). Computing the identity is side-effect free apart from creating
/// the installation identity file.
fn supervisor_identity() -> std::io::Result<SupervisorIdentity> {
    let installation_id = installation_id()?;
    let user_root = local_app_data();
    let session_id = current_session_discriminator()?;
    let pipe_name = supervisor_pipe_name(&installation_id, &user_root, session_id);
    Ok(SupervisorIdentity {
        session_id,
        record: DiscoveryRecord {
            pipe_name: pipe_name.clone(),
            supervisor_instance_id: unique_token(),
            installation_id,
            protocol_version: SCHEMA_VERSION,
            written_at: timestamp_now(),
        },
        pipe_name,
    })
}

fn write_discovery_record_at(path: &Path, record: &DiscoveryRecord) -> std::io::Result<()> {
    instance::publish_record(path, record)
}

fn read_discovery_record_at(path: &Path) -> std::io::Result<DiscoveryRecord> {
    instance::read_record(path)
}

/// Create the singleton pipe instance.
///
/// TA §57.3–§57.4: the supervisor is a per-user singleton, and the pipe is
/// where that is enforced. The instance is created through the one Win32 module
/// that ADR-267 licenses, so its DACL carries exactly one access-allowed ACE for
/// the invoking user and nothing is inherited; `first_pipe_instance` then fails
/// when another supervisor already owns the name, so the caller exits before
/// opening the ledger.
#[cfg(windows)]
fn acquire_singleton_pipe(
    pipe: &str,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    nirman_supervisor::win32_pipe::create_supervisor_pipe(pipe, true)
}

/// Which client image may open this installation's supervisor pipe (TA §57.3).
///
/// The rule is derived from where this supervisor itself runs, never from the
/// environment, the command line, or a caller:
///
/// - A **production installation** admits only the installed `Nirman.exe`
///   beside the supervisor image.
/// - A **Cargo build** (a supervisor image inside `target\debug` or
///   `target\release`) admits an image from that same build directory. That is
///   where the supervisor's own integration tests connect from, and it is a
///   distinction an installed build can never satisfy, because an installed
///   image never lives under a Cargo target directory.
///
/// The user SID and the session are checked in both cases.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PeerPolicy {
    /// An installed build: exactly one admitted client image.
    Installed {
        /// The installed `Nirman.exe` for this installation.
        ui_image: PathBuf,
    },
    /// A development build: any image from the same Cargo build directory.
    Development {
        /// The Cargo target directory this build was produced under.
        build_root: PathBuf,
    },
}

/// The peer policy of a supervisor running from `supervisor_image`.
///
/// TA §57.3: the admitted client is the installed `Nirman.exe` for this
/// installation, which is the UI image installed beside the supervisor image.
fn peer_policy(supervisor_image: &Path) -> PeerPolicy {
    let directory = supervisor_image.parent().unwrap_or(Path::new(""));
    let is_cargo_build = directory.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case("debug") || name.eq_ignore_ascii_case("release")
    }) && directory
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name.eq_ignore_ascii_case("target"));
    if is_cargo_build {
        PeerPolicy::Development {
            build_root: directory.parent().unwrap_or(Path::new("")).to_path_buf(),
        }
    } else {
        PeerPolicy::Installed {
            ui_image: directory.join("Nirman.exe"),
        }
    }
}

/// Whether two Windows paths name the same location, compared
/// case-insensitively and without a trailing separator.
fn same_path(left: &Path, right: &Path) -> bool {
    let left = left.to_string_lossy();
    let right = right.to_string_lossy();
    left.trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim_end_matches(['\\', '/']))
}

/// Whether `path` is `root` or lies beneath it.
fn is_under(path: &Path, root: &Path) -> bool {
    let path = path.to_string_lossy().to_ascii_lowercase();
    let mut root = root.to_string_lossy().to_ascii_lowercase();
    if path == root {
        return true;
    }
    if !root.ends_with(['\\', '/']) {
        root.push('\\');
    }
    path.starts_with(&root)
}

/// The supervisor's verdict on an observed peer (TA §57.3; ADR-267 rule 4).
///
/// The Win32 module reports the observation; this decides. A peer is admitted
/// only when its token user SID is this supervisor's own, its session is this
/// supervisor's session, and its image is the one [`PeerPolicy`] admits.
///
/// A refusal carries a safe message that names no SID, no path, and no raw
/// diagnostic.
fn peer_refusal(
    policy: &PeerPolicy,
    own_user_sid: &str,
    own_session: u32,
    peer: &nirman_supervisor::win32_pipe::PeerIdentity,
) -> Option<String> {
    if !own_user_sid.is_empty() && !peer.user_sid.eq_ignore_ascii_case(own_user_sid) {
        return Some(
            "the connecting process does not run as this supervisor's Windows user".to_owned(),
        );
    }
    if peer.session_id != own_session {
        return Some("the connecting process is in another Windows session".to_owned());
    }
    match policy {
        PeerPolicy::Installed { ui_image } => {
            if same_path(&peer.image_path, ui_image) {
                None
            } else {
                Some("the connecting image is not this installation's Nirman.exe".to_owned())
            }
        }
        PeerPolicy::Development { build_root } => {
            if is_under(&peer.image_path, build_root) {
                None
            } else {
                Some("the connecting image is not from this development build directory".to_owned())
            }
        }
    }
}

/// Verify an accepted connection's peer before a byte of protocol is read.
///
/// TA §57.3: the verification is a check of the connected process, not of the
/// fact that a connection arrived, and it happens before the handshake. A peer
/// that cannot be identified is refused as an authentication failure; the
/// reason is recorded in the refusal log, and the client receives a safe
/// message.
#[cfg(windows)]
fn verify_peer(
    state: &State,
    server: &tokio::net::windows::named_pipe::NamedPipeServer,
) -> Option<HandshakeRefused> {
    let (code, message) = match nirman_supervisor::win32_pipe::peer_identity(server) {
        Ok(peer) => {
            let message = peer_refusal(
                &state.peer_policy,
                &state.authenticated_user_sid,
                state.session_id,
                &peer,
            )?;
            (HandshakeRefusalCode::AuthenticationFailed, message)
        }
        Err(_) => (
            HandshakeRefusalCode::AuthenticationFailed,
            "the connecting process identity could not be verified".to_owned(),
        ),
    };
    record_connection_refusal(&ConnectionRefusalRecord {
        recorded_at: timestamp_now(),
        code,
        safe_message: message.clone(),
        ui_instance_id: None,
        project_scope: None,
    });
    Some(HandshakeRefused::new(
        code,
        message,
        &state.supervisor_instance_id,
    ))
}

#[cfg(windows)]
async fn serve(
    state: Arc<State>,
    mut server: tokio::net::windows::named_pipe::NamedPipeServer,
    pipe: &str,
) {
    use tokio::io::AsyncWriteExt as _;

    let pipe_path = nirman_supervisor::win32_pipe::pipe_path(pipe);
    println!("NirmanSupervisor listening on {pipe_path}");

    // A terminating signal ends the accept loop so the discovery record this
    // instance owns is cleared on the way out (TA §57.4 records graceful and
    // abnormal shutdown).
    let mut terminate = std::pin::pin!(tokio::signal::ctrl_c());
    loop {
        let accepted = tokio::select! {
            result = server.connect() => result,
            _ = state.shutdown.cancelled() => break,
            _ = &mut terminate => break,
        };
        if let Err(error) = accepted {
            eprintln!("NirmanSupervisor: accept failed: {error}");
            continue;
        }
        let mut connected = server;
        // The next instance is created before the peer is verified, so a
        // refusal never stalls the accept loop, and every instance carries the
        // same explicit one-ACE DACL (TA §57.3).
        server = match nirman_supervisor::win32_pipe::create_supervisor_pipe(pipe, false) {
            Ok(next) => next,
            Err(error) => {
                eprintln!("NirmanSupervisor: cannot create the next pipe instance: {error}");
                std::process::exit(6);
            }
        };
        // TA §57.3: the peer is verified after accept and before the handshake.
        if let Some(refusal) = verify_peer(&state, &connected) {
            let mut payload = serde_json::to_string(&WireResponse::Refused(refusal))
                .unwrap_or_else(|_| "{}".to_owned());
            payload.push('\n');
            let _ = connected.write_all(payload.as_bytes()).await;
            let _ = connected.flush().await;
            continue;
        }
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            if let Err(error) = handle_connection(connected, state).await {
                eprintln!("NirmanSupervisor: connection ended: {error}");
            }
        });
    }
}

#[cfg(not(windows))]
async fn serve(_state: Arc<State>, _pipe: &str) {
    eprintln!(
        "NirmanSupervisor: the SupervisorConnection is a Windows named pipe; this host is not supported."
    );
    std::process::exit(7);
}

#[cfg(windows)]
async fn handle_connection(
    stream: tokio::net::windows::named_pipe::NamedPipeServer,
    state: Arc<State>,
) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    let mut connection = ConnectionState::default();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let response = dispatch_line(&state, &mut connection, &line).await;
        let close = connection.close_requested;
        let mut payload = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_owned());
        payload.push('\n');
        writer.write_all(payload.as_bytes()).await?;
        writer.flush().await?;
        if close {
            break;
        }
    }
    Ok(())
}

/// One response on a `SupervisorConnection`.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum WireResponse {
    /// A successful command response.
    Ok(UIResponseEnvelope),
    /// A typed command failure.
    Err(UIErrorEnvelope),
    /// An accepted handshake.
    Welcome(HandshakeWelcome),
    /// A refused handshake.
    Refused(HandshakeRefused),
}

/// The per-connection state of one `SupervisorConnection` (TA §57.3).
///
/// The binding is established by the explicit handshake, or implicitly by the
/// first command envelope on a connection that predates the handshake (the
/// compatibility path the current host still uses). Once bound, every later
/// message must agree with it.
#[derive(Default)]
struct ConnectionState {
    /// The authenticated scope of this connection, once bound.
    binding: Option<ConnectionBinding>,
    /// Set when the next response closes the connection (a refused handshake).
    close_requested: bool,
}

/// How a connection's scope was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BindingMode {
    /// The explicit `SupervisorConnection` handshake.
    Handshake,
    /// The first command envelope, for clients that do not handshake yet.
    Implicit,
}

/// The scope one connection is bound to.
///
/// The fields are exactly the identity-bearing fields of the canonical
/// `SupervisorConnection` schema (SCHEMAS §2.135): the connection and UI
/// instance identities, the installation identity, the authenticated user
/// scope, the project scope, and the durable event cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConnectionBinding {
    /// How the binding was established.
    mode: BindingMode,
    /// The supervisor-issued connection identity (handshake only).
    connection_id: Option<String>,
    /// The UI instance identity (handshake only).
    ui_instance_id: Option<String>,
    /// The installation identity the connection presented.
    installation_identity: String,
    /// The authenticated user scope of the connection.
    user_scope: String,
    /// The project the connection is bound to.
    project_scope: String,
    /// The last durable event sequence the client holds.
    last_event_sequence: u64,
}

impl ConnectionBinding {
    /// The binding the explicit handshake established.
    fn from_handshake(request: &HandshakeRequest, connection_id: String) -> Self {
        Self {
            mode: BindingMode::Handshake,
            connection_id: Some(connection_id),
            ui_instance_id: Some(request.ui_instance_id.clone()),
            installation_identity: request.installation_identity.clone(),
            user_scope: request.authenticated_user_scope.clone(),
            project_scope: request.project_scope.clone(),
            last_event_sequence: request.last_event_sequence,
        }
    }

    /// The binding the first command envelope establishes on a legacy
    /// connection that did not handshake.
    fn from_command(envelope: &UICommandEnvelope) -> Self {
        Self {
            mode: BindingMode::Implicit,
            connection_id: None,
            ui_instance_id: None,
            installation_identity: envelope.installation_id.clone(),
            user_scope: envelope.user_scope.clone(),
            project_scope: envelope.project_scope.clone(),
            last_event_sequence: 0,
        }
    }

    /// The typed refusal when a command's scope disagrees with the bound one.
    ///
    /// A connection cannot impersonate another installation, user, or project
    /// (TA §57.3): the installation and user are authentication, the project is
    /// authorization.
    fn scope_refusal(&self, envelope: &UICommandEnvelope) -> Option<UIErrorEnvelope> {
        if envelope.installation_id != self.installation_identity
            || envelope.user_scope != self.user_scope
        {
            return Some(error_envelope(
                &envelope.correlation_id,
                UIErrorCode::AuthenticationFailed,
                "the command's installation or user scope does not match the authenticated connection"
                    .to_owned(),
                false,
            ));
        }
        if envelope.project_scope != self.project_scope {
            return Some(error_envelope(
                &envelope.correlation_id,
                UIErrorCode::ProjectScopeRejected,
                format!(
                    "the command addresses project '{}', but the connection is bound to '{}'",
                    envelope.project_scope, self.project_scope
                ),
                false,
            ));
        }
        None
    }
}

/// The wire discriminator of a handshake request.
const HANDSHAKE_MESSAGE_KIND: &str = "SUPERVISOR_HANDSHAKE";
/// The wire discriminator of an accepted handshake.
const WELCOME_MESSAGE_KIND: &str = "SUPERVISOR_WELCOME";
/// The wire discriminator of a refused handshake.
const HANDSHAKE_REFUSED_MESSAGE_KIND: &str = "SUPERVISOR_HANDSHAKE_REFUSED";

/// The client half of the `SupervisorConnection` handshake (SCHEMAS §2.135,
/// TA §57.3).
///
/// The identity fields are the schema's client-owned ones. The supervisor-owned
/// fields (`supervisorInstanceId`, `connectionId`, `heartbeatState`,
/// `supervisorHealth`, `reconnectPolicy`) are answered in [`HandshakeWelcome`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeRequest {
    /// Always [`HANDSHAKE_MESSAGE_KIND`].
    message_kind: String,
    /// The protocol version the client speaks.
    protocol_version: u32,
    /// The installation identity the client read from the discovery record.
    installation_identity: String,
    /// The identity of this UI instance.
    ui_instance_id: String,
    /// The user scope the client was authenticated as.
    authenticated_user_scope: String,
    /// The project the client asks to be bound to.
    project_scope: String,
    /// The last durable event sequence the client holds.
    #[serde(default)]
    last_event_sequence: u64,
}

/// The supervisor half of an accepted handshake (SCHEMAS §2.135).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeWelcome {
    /// Always [`WELCOME_MESSAGE_KIND`].
    message_kind: String,
    /// The supervisor-issued connection identity.
    connection_id: String,
    /// The UI instance this connection belongs to.
    ui_instance_id: String,
    /// Identity of the supervisor instance.
    supervisor_instance_id: String,
    /// The protocol version both sides speak.
    protocol_version: u32,
    /// The installation identity the handshake presented.
    installation_identity: String,
    /// The authenticated user scope of the connection.
    authenticated_user_scope: String,
    /// The project the connection is bound to.
    project_scope: String,
    /// The durable event cursor the connection starts from.
    last_event_sequence: u64,
    /// The connection heartbeat state.
    heartbeat_state: String,
    /// The supervisor's health at acceptance.
    supervisor_health: String,
    /// The policy a dropped client follows on reconnect.
    reconnect_policy: String,
}

/// The stable codes of a refused handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum HandshakeRefusalCode {
    /// The client speaks a protocol version this supervisor does not.
    ProtocolVersionMismatch,
    /// The presented installation identity is not this installation's.
    InstallationIdentityMismatch,
    /// The user scope is missing or disagrees with the connection.
    AuthenticationFailed,
    /// The project scope is missing or not the connection's.
    ProjectScopeRejected,
    /// The handshake message is malformed or out of order.
    HandshakeInvalid,
}

/// A refused handshake (SCHEMAS §2.135).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeRefused {
    /// Always [`HANDSHAKE_REFUSED_MESSAGE_KIND`].
    message_kind: String,
    /// The stable refusal code.
    code: HandshakeRefusalCode,
    /// A safe explanation. Never a secret or raw diagnostic.
    safe_message: String,
    /// Whether the client may retry the handshake unchanged.
    retryable: bool,
    /// The protocol version this supervisor speaks.
    protocol_version: u32,
    /// Identity of the supervisor instance that refused.
    supervisor_instance_id: String,
}

impl HandshakeRefused {
    fn new(code: HandshakeRefusalCode, safe_message: String, supervisor_instance_id: &str) -> Self {
        Self {
            message_kind: HANDSHAKE_REFUSED_MESSAGE_KIND.to_owned(),
            code,
            safe_message,
            retryable: false,
            protocol_version: SCHEMA_VERSION,
            supervisor_instance_id: supervisor_instance_id.to_owned(),
        }
    }
}

/// The outcome of evaluating a handshake, before any side effect.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HandshakeOutcome {
    /// The handshake is acceptable; the binding carries its scope.
    Accepted(ConnectionBinding),
    /// The handshake is refused with a code and a safe message.
    Refused {
        code: HandshakeRefusalCode,
        safe_message: String,
    },
}

/// Evaluate a handshake against this supervisor's identity (TA §57.3).
///
/// A protocol-version mismatch is refused rather than negotiated downward. The
/// installation identity must be the one this supervisor published. The user
/// and project scopes must be present: without the Win32 peer-token APIs (which
/// this workspace's `unsafe_code = "forbid"` blocks) the supervisor can bind
/// the asserted scope and enforce it for the connection, but cannot
/// independently authenticate the OS user.
fn evaluate_handshake(request: &HandshakeRequest, installation_id: &str) -> HandshakeOutcome {
    if request.message_kind != HANDSHAKE_MESSAGE_KIND {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::HandshakeInvalid,
            safe_message: "the message is not a SupervisorConnection handshake".to_owned(),
        };
    }
    if request.protocol_version != SCHEMA_VERSION {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::ProtocolVersionMismatch,
            safe_message: format!(
                "protocol version {} is not supported; this supervisor speaks {SCHEMA_VERSION}",
                request.protocol_version
            ),
        };
    }
    if request.installation_identity != installation_id {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::InstallationIdentityMismatch,
            safe_message: "the presented installation identity is not this installation's"
                .to_owned(),
        };
    }
    if request.authenticated_user_scope.trim().is_empty() {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::AuthenticationFailed,
            safe_message: "the handshake carries no authenticated user scope".to_owned(),
        };
    }
    if request.project_scope.trim().is_empty() {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::ProjectScopeRejected,
            safe_message: "the handshake carries no project scope".to_owned(),
        };
    }
    if request.ui_instance_id.trim().is_empty() {
        return HandshakeOutcome::Refused {
            code: HandshakeRefusalCode::HandshakeInvalid,
            safe_message: "the handshake carries no UI instance identity".to_owned(),
        };
    }
    let binding =
        ConnectionBinding::from_handshake(request, format!("connection-{}", unique_token()));
    HandshakeOutcome::Accepted(binding)
}

/// The welcome answered for an accepted binding.
fn handshake_welcome(
    binding: &ConnectionBinding,
    supervisor_instance_id: &str,
) -> HandshakeWelcome {
    HandshakeWelcome {
        message_kind: WELCOME_MESSAGE_KIND.to_owned(),
        connection_id: binding.connection_id.clone().unwrap_or_default(),
        ui_instance_id: binding.ui_instance_id.clone().unwrap_or_default(),
        supervisor_instance_id: supervisor_instance_id.to_owned(),
        protocol_version: SCHEMA_VERSION,
        installation_identity: binding.installation_identity.clone(),
        authenticated_user_scope: binding.user_scope.clone(),
        project_scope: binding.project_scope.clone(),
        last_event_sequence: binding.last_event_sequence,
        heartbeat_state: "ACTIVE".to_owned(),
        supervisor_health: "READY".to_owned(),
        reconnect_policy: "RESUME_FROM_LAST_EVENT_SEQUENCE".to_owned(),
    }
}

/// One refused handshake an audit log line describes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionRefusalRecord {
    /// When the refusal happened.
    recorded_at: String,
    /// The stable refusal code.
    code: HandshakeRefusalCode,
    /// The safe message shown to the client.
    safe_message: String,
    /// The UI instance that attempted the handshake, when it named one.
    ui_instance_id: Option<String>,
    /// The project the handshake asked for, when it named one.
    project_scope: Option<String>,
}

/// The audit log of refused connections, beside the discovery record.
///
/// No canonical authentication-failure record exists in the Rust tree, so this
/// is an operational JSONL log under the supervisor's per-user data root, not a
/// product schema or an authority. It never carries credentials or project
/// content.
fn connection_refusal_log_path() -> PathBuf {
    local_app_data()
        .join("Nirman")
        .join("supervisor-connection-refusals.jsonl")
}

/// Append one refusal to the audit log. A log failure is reported, never
/// allowed to turn a refusal into an acceptance.
fn record_connection_refusal(record: &ConnectionRefusalRecord) {
    if let Err(error) = append_connection_refusal(&connection_refusal_log_path(), record) {
        eprintln!("NirmanSupervisor: the connection refusal could not be recorded: {error}");
    }
}

fn append_connection_refusal(path: &Path, record: &ConnectionRefusalRecord) -> std::io::Result<()> {
    use std::io::Write as _;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_vec(record).map_err(std::io::Error::other)?;
    line.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(&line)
}

/// Whether a refusal code is an authentication or authorization failure that
/// the audit log records.
fn is_security_refusal(code: HandshakeRefusalCode) -> bool {
    matches!(
        code,
        HandshakeRefusalCode::InstallationIdentityMismatch
            | HandshakeRefusalCode::AuthenticationFailed
            | HandshakeRefusalCode::ProjectScopeRejected
    )
}

/// Handle a handshake line, if the message is one.
fn dispatch_handshake(
    connection: &mut ConnectionState,
    value: &Value,
    kind: &str,
    supervisor_instance_id: &str,
    installation_id: &str,
) -> WireResponse {
    if kind != HANDSHAKE_MESSAGE_KIND {
        connection.close_requested = true;
        return WireResponse::Refused(HandshakeRefused::new(
            HandshakeRefusalCode::HandshakeInvalid,
            format!("'{kind}' is not a known connection message kind"),
            supervisor_instance_id,
        ));
    }
    if let Some(binding) = &connection.binding {
        connection.close_requested = true;
        return WireResponse::Refused(HandshakeRefused::new(
            HandshakeRefusalCode::HandshakeInvalid,
            format!(
                "the connection is already bound to project '{}'",
                binding.project_scope
            ),
            supervisor_instance_id,
        ));
    }
    let request: HandshakeRequest = match serde_json::from_value(value.clone()) {
        Ok(request) => request,
        Err(error) => {
            connection.close_requested = true;
            return WireResponse::Refused(HandshakeRefused::new(
                HandshakeRefusalCode::HandshakeInvalid,
                format!("the handshake is malformed: {error}"),
                supervisor_instance_id,
            ));
        }
    };
    match evaluate_handshake(&request, installation_id) {
        HandshakeOutcome::Accepted(binding) => {
            let welcome = handshake_welcome(&binding, supervisor_instance_id);
            connection.binding = Some(binding);
            WireResponse::Welcome(welcome)
        }
        HandshakeOutcome::Refused { code, safe_message } => {
            if is_security_refusal(code) {
                record_connection_refusal(&ConnectionRefusalRecord {
                    recorded_at: timestamp_now(),
                    code,
                    safe_message: safe_message.clone(),
                    ui_instance_id: (!request.ui_instance_id.is_empty())
                        .then(|| request.ui_instance_id.clone()),
                    project_scope: (!request.project_scope.is_empty())
                        .then(|| request.project_scope.clone()),
                });
            }
            connection.close_requested = true;
            WireResponse::Refused(HandshakeRefused::new(
                code,
                safe_message,
                supervisor_instance_id,
            ))
        }
    }
}

async fn dispatch_line(
    state: &Arc<State>,
    connection: &mut ConnectionState,
    line: &str,
) -> WireResponse {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            return WireResponse::Err(error_envelope(
                "unknown",
                UIErrorCode::InvalidPayload,
                format!("the message is not valid JSON: {error}"),
                false,
            ));
        }
    };
    if let Some(kind) = value.get("messageKind").and_then(Value::as_str) {
        return dispatch_handshake(
            connection,
            &value,
            kind,
            &state.supervisor_instance_id,
            &state.installation_id,
        );
    }
    let envelope: UICommandEnvelope = match serde_json::from_value(value) {
        Ok(envelope) => envelope,
        Err(error) => {
            return WireResponse::Err(error_envelope(
                "unknown",
                UIErrorCode::InvalidPayload,
                format!("the command envelope is not valid: {error}"),
                false,
            ));
        }
    };
    // An envelope with no installation or user identity is not an
    // authenticated command: the handshake refuses an empty user scope, and
    // the compatibility path must not bind a connection to an empty identity
    // just because it arrived first.
    if let Some(refusal) = identity_refusal(&envelope) {
        return WireResponse::Err(refusal);
    }
    // A connection that has not handshaken is bound by its first command, so
    // existing clients keep working; every later command on that connection is
    // checked against the same binding.
    if connection.binding.is_none() {
        connection.binding = Some(ConnectionBinding::from_command(&envelope));
    }
    let binding = connection
        .binding
        .clone()
        .expect("the connection is bound above");
    if let Some(refusal) = binding.scope_refusal(&envelope) {
        return WireResponse::Err(refusal);
    }
    if let Some(refusal) = project_entitlement_refusal(&binding, &envelope, &state.ledger) {
        return WireResponse::Err(refusal);
    }
    // TA §81.1: the causation is validated against the durable record it claims
    // before any use case is invoked.
    match causation_refusal(&state.ledger, &envelope) {
        Ok(Some(refusal)) => return WireResponse::Err(redact_error(&envelope, refusal)),
        Ok(None) => {}
        Err(error) => return WireResponse::Err(internal(&envelope, error)),
    }
    let response = dispatch(state, envelope.clone(), &binding).await;
    match response {
        // BS §76.2: no field the registry marks sensitive reaches a diagnostic.
        WireResponse::Err(error) => WireResponse::Err(redact_error(&envelope, error)),
        other => other,
    }
}

/// The typed refusal for a command envelope that carries no identity.
///
/// The authenticated installation and user scope are what a connection binds
/// to (TA §57.3); an empty value is not an identity, so it is refused before it
/// can become one.
fn identity_refusal(envelope: &UICommandEnvelope) -> Option<UIErrorEnvelope> {
    if !envelope.installation_id.trim().is_empty() && !envelope.user_scope.trim().is_empty() {
        return None;
    }
    Some(error_envelope(
        &envelope.correlation_id,
        UIErrorCode::AuthenticationFailed,
        "the command carries no installation or user identity".to_owned(),
        false,
    ))
}

/// The typed refusal when a command addresses a task of another project.
///
/// The project scope of the authenticated connection is the boundary of every
/// command it sends (build spec §76.4: "commands outside the authenticated
/// project scope are rejected before a domain transaction begins"). A task id
/// is a global ledger identity, so without this check a connection bound to one
/// project could pause, cancel, patch, or build a task of another. A task that
/// does not exist yet is not refused here: `task.start` creates it, and a
/// command naming an unknown task is answered by the use case's own
/// `TASK_NOT_FOUND`.
fn task_scope_refusal(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
) -> Result<Option<UIErrorEnvelope>, LedgerError> {
    let Some(task_id) = task_id_of(envelope) else {
        return Ok(None);
    };
    let Some(task) = ledger.task(&task_id)? else {
        return Ok(None);
    };
    if task.project_id == envelope.project_scope {
        return Ok(None);
    }
    Ok(Some(error_envelope(
        &envelope.correlation_id,
        UIErrorCode::ProjectScopeRejected,
        format!(
            "task '{task_id}' belongs to project '{}', but the command is scoped to '{}'",
            task.project_id, envelope.project_scope
        ),
        false,
    )))
}

/// The durable record a `causationId` claims (TA §81.1).
///
/// The canonical envelope types the field as `causationId: string` and the host
/// documents it as "the identity of the event or command this one answers", so
/// the value must resolve to a record the supervisor can read back. Two forms
/// are resolvable in this build, and both name a record the ledger already
/// owns:
///
/// - `event:<projectId>:<sequence>` — a durable event of the project;
/// - `transition:<taskId>:<transitionId>` — a committed task transition.
///
/// The parsed value is returned as an enum so the resolver never re-parses a
/// string it has already validated.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CausationRef {
    /// A durable project event.
    Event {
        /// The project the event belongs to.
        project_id: String,
        /// Its per-project sequence.
        sequence: u64,
    },
    /// A committed task transition.
    Transition {
        /// The task the transition belongs to.
        task_id: String,
        /// The transition identity.
        transition_id: String,
    },
}

/// Parse a `causationId` into the record form it claims.
///
/// Returns `None` for anything this supervisor cannot resolve: an unqualified
/// identifier, an unknown prefix, a non-numeric sequence, or an empty
/// component. A `causationId` that names nothing is never treated as "no
/// causation".
fn parse_causation(causation: &str) -> Option<CausationRef> {
    let (kind, rest) = causation.split_once(':')?;
    match kind {
        "event" => {
            let (project_id, sequence) = rest.rsplit_once(':')?;
            if project_id.trim().is_empty() {
                return None;
            }
            Some(CausationRef::Event {
                project_id: project_id.to_owned(),
                sequence: sequence.parse().ok()?,
            })
        }
        "transition" => {
            let (task_id, transition_id) = rest.rsplit_once(':')?;
            if task_id.trim().is_empty() || transition_id.trim().is_empty() {
                return None;
            }
            Some(CausationRef::Transition {
                task_id: task_id.to_owned(),
                transition_id: transition_id.to_owned(),
            })
        }
        _ => None,
    }
}

/// The typed refusal when a command's `causationId` names no durable record.
///
/// TA §81.1 lists causation among what the Rust boundary validates before a use
/// case runs. Accepting an unknown causation would let a caller claim a causal
/// parent that never existed, so the command is refused rather than
/// re-anchored.
fn causation_refusal(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
) -> Result<Option<UIErrorEnvelope>, LedgerError> {
    let Some(causation) = envelope
        .causation_id
        .as_deref()
        .map(str::trim)
        .filter(|causation| !causation.is_empty())
    else {
        return Ok(None);
    };
    let refuse = |message: String| {
        Some(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::InvalidPayload,
            message,
            false,
        ))
    };
    match parse_causation(causation) {
        Some(CausationRef::Event {
            project_id,
            sequence,
        }) => {
            if project_id != envelope.project_scope {
                return Ok(refuse(format!(
                    "causationId '{causation}' names an event of another project"
                )));
            }
            let preceding = sequence.saturating_sub(1);
            let events = ledger.events_after(&project_id, preceding)?;
            let resolves = events
                .first()
                .is_some_and(|event| event.sequence == sequence);
            if resolves {
                Ok(None)
            } else {
                Ok(refuse(format!(
                    "causationId '{causation}' names no durable event of this project"
                )))
            }
        }
        Some(CausationRef::Transition {
            task_id,
            transition_id,
        }) => {
            let Some(task) = ledger.task(&task_id)? else {
                return Ok(refuse(format!(
                    "causationId '{causation}' names no task of this project"
                )));
            };
            if task.project_id != envelope.project_scope {
                return Ok(refuse(format!(
                    "causationId '{causation}' names a task of another project"
                )));
            }
            let resolves = ledger
                .task_transitions(&task_id)?
                .iter()
                .any(|transition| transition.transition_id.to_string() == transition_id);
            if resolves {
                Ok(None)
            } else {
                Ok(refuse(format!(
                    "causationId '{causation}' names no committed transition"
                )))
            }
        }
        None => Ok(refuse(
            "causationId names no durable record; use event:<projectId>:<sequence> \
             or transition:<taskId>:<transitionId>"
                .to_owned(),
        )),
    }
}

/// Validate the envelope on the async side, then run every ledger call on a
/// blocking thread.
///
/// `rusqlite` is synchronous, so a ledger call inside an async handler would
/// hold a Tokio worker thread for the whole SQLite transaction. The ledger work
/// therefore runs in `spawn_blocking`, which keeps the runtime free to accept
/// connections and serve other commands.
///
/// The idempotency-key lock is taken here and held until the response is
/// complete, so one key's lookup, execution, and store form a single critical
/// section even though the ledger itself only offers separate calls.
async fn dispatch(
    state: &Arc<State>,
    envelope: UICommandEnvelope,
    binding: &ConnectionBinding,
) -> WireResponse {
    if envelope.schema_version != SCHEMA_VERSION {
        return WireResponse::Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::SchemaMismatch,
            format!(
                "schema version {} is not supported; this supervisor speaks {SCHEMA_VERSION}",
                envelope.schema_version
            ),
            false,
        ));
    }
    let Some(spec) = resolve_command_kind(&envelope.command_kind) else {
        return WireResponse::Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::UnknownCommand,
            format!("command kind '{}' is not registered", envelope.command_kind),
            false,
        ));
    };
    if envelope.project_scope.trim().is_empty() {
        return WireResponse::Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::ProjectScopeRejected,
            "the command carries no project scope".to_owned(),
            false,
        ));
    }

    // One project's commands serialize; another project's never wait behind
    // them (TA §45.3, §7.2). The order is always project then idempotency key,
    // on every path, so the two locks cannot deadlock.
    let _project_guard = state.project_locks.lock(&envelope.project_scope).await;
    let _idempotency_guard = match envelope.idempotency_key.as_deref() {
        Some(key) => Some(state.idempotency_locks.lock(key).await),
        None => None,
    };

    let kind = spec.kind;
    match command_route(spec) {
        CommandRoute::Provider => dispatch_provider(state, envelope, kind).await,
        // A device-domain command that this build serves runs on its own
        // blocking path: it owns a device transaction and never mutates a local
        // ledger projection on the local path (BS §76.4, TA §36.5).
        CommandRoute::Device => match orchestration::disposition(&envelope.command_kind) {
            Some(disposition) if disposition.is_served() => {
                let correlation_id = envelope.correlation_id.clone();
                let state = Arc::clone(state);
                let cursor = binding.last_event_sequence;
                match tokio::task::spawn_blocking(move || {
                    dispatch_blocking(&state, envelope, kind, cursor, CommandRoute::Device)
                })
                .await
                {
                    Ok(response) => response,
                    Err(error) => WireResponse::Err(error_envelope(
                        &correlation_id,
                        UIErrorCode::Internal,
                        format!("the device worker stopped before it answered: {error}"),
                        true,
                    )),
                }
            }
            Some(orchestration::CommandDisposition::Unavailable { reason }) => {
                WireResponse::Err(error_envelope(
                    &envelope.correlation_id,
                    UIErrorCode::Unavailable,
                    format!("command '{kind}' is unavailable: {reason}"),
                    false,
                ))
            }
            _ => WireResponse::Err(error_envelope(
                &envelope.correlation_id,
                UIErrorCode::Unavailable,
                format!(
                    "command '{kind}' is unavailable: this build has no device transaction path"
                ),
                false,
            )),
        },
        CommandRoute::AgentLoop => {
            #[cfg(windows)]
            {
                dispatch_agent_loop(state, envelope).await
            }
            #[cfg(not(windows))]
            {
                WireResponse::Err(error_envelope(
                    &envelope.correlation_id,
                    UIErrorCode::Unavailable,
                    "the worker host requires Windows".to_owned(),
                    false,
                ))
            }
        }
        CommandRoute::Ledger => {
            let correlation_id = envelope.correlation_id.clone();
            let state = Arc::clone(state);
            let cursor = binding.last_event_sequence;
            match tokio::task::spawn_blocking(move || {
                dispatch_blocking(&state, envelope, kind, cursor, CommandRoute::Ledger)
            })
            .await
            {
                Ok(response) => response,
                Err(error) => WireResponse::Err(error_envelope(
                    &correlation_id,
                    UIErrorCode::Internal,
                    format!("the ledger worker stopped before it answered: {error}"),
                    true,
                )),
            }
        }
    }
}

/// Where a registered command executes (build spec §76.4).
///
/// The registered transaction domain decides the path; the command kind
/// separates the two local sub-paths. A command dispatched on any other path is
/// rejected, so a provider command can never run as a local ledger mutation and
/// a device command can never run on the ledger path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandRoute {
    /// External-domain commands through the provider bridge.
    Provider,
    /// Device-domain commands through the Android device path.
    Device,
    /// The worker-hosting agent loop.
    AgentLoop,
    /// Local ledger transactions.
    Ledger,
}

fn command_route(spec: &CommandSpec) -> CommandRoute {
    match spec.domain {
        TransactionDomain::External => CommandRoute::Provider,
        TransactionDomain::Device => CommandRoute::Device,
        // `LocalOrDevice` is a declared-domain qualifier, not a third
        // transaction domain (TA §36.5): the use case resolves exactly one
        // physical domain per execution before the transaction begins. The
        // command enters through the ledger path, which owns that resolution.
        TransactionDomain::Local | TransactionDomain::LocalOrDevice => match spec.kind {
            "agent.loop.run" => CommandRoute::AgentLoop,
            _ => CommandRoute::Ledger,
        },
    }
}

/// The typed rejection when a command reached a path its registered domain does
/// not own.
fn wrong_route(spec: &CommandSpec, reached: CommandRoute, correlation_id: &str) -> UIErrorEnvelope {
    error_envelope(
        correlation_id,
        UIErrorCode::InvalidPayload,
        format!(
            "command '{}' is registered in the {:?} transaction domain and cannot execute on the {reached:?} path",
            spec.kind, spec.domain
        ),
        false,
    )
}

/// The outcome of consulting the idempotency record and the projection revision.
///
/// The replay variant carries a full envelope, but the value lives on one
/// stack frame for the length of one command, so the size difference is not
/// worth an indirection.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
enum IdempotencyDecision {
    /// No prior outcome exists and the revision is acceptable; execute.
    Proceed {
        /// The project projection revision at decision time.
        revision: u64,
    },
    /// A prior outcome exists for this key and fingerprint; replay it.
    Replay(StoredOutcome),
    /// The caller's expected revision is not the current one.
    Stale {
        /// The revision the caller asserted.
        expected: u64,
        /// The revision the project is actually at.
        current: u64,
    },
    /// A prior outcome exists but cannot be decoded; never re-execute.
    Undecodable,
}

/// A stored idempotent outcome: the prior success or typed failure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum StoredOutcome {
    /// A prior successful response.
    Response(UIResponseEnvelope),
    /// A prior typed failure, including an `UNKNOWN` provider outcome.
    Error(UIErrorEnvelope),
}

fn replay(outcome: StoredOutcome) -> WireResponse {
    match outcome {
        StoredOutcome::Response(response) => WireResponse::Ok(response),
        StoredOutcome::Error(error) => WireResponse::Err(error),
    }
}

fn decode_stored(prior: &str) -> Option<StoredOutcome> {
    serde_json::from_str::<StoredOutcome>(prior).ok()
}

/// The request fingerprint: the command kind, project, and payload.
///
/// The payload is redacted with the command's own registry row
/// (`sensitiveFields`, BS §76.1) before it is hashed, because the fingerprint is
/// stored durably beside the idempotent outcome: every value the row marks
/// sensitive is replaced by its SHA-256 digest, so the fingerprint still
/// distinguishes two different values while the ledger holds no secret
/// (BS §76.2; AGENTS.md §12).
fn fingerprint(kind: &str, envelope: &UICommandEnvelope) -> String {
    let hidden = redaction::hidden_fields(kind);
    format!(
        "{}|{}|{}",
        kind,
        envelope.project_scope,
        serde_json::to_string(&redaction::fingerprint_payload(&envelope.payload, &hidden))
            .unwrap_or_default()
    )
}

/// Apply the §76.2 sensitive-field policy to a typed failure.
///
/// BS §76.2: a field the registry marks sensitive is "never copied into an event
/// or error message". A use case can name a payload value in a safe message (a
/// credential reference, a destination), so the message is scrubbed of exactly
/// the hidden values the caller supplied, and the envelope records that
/// sensitive data was omitted.
fn redact_error(envelope: &UICommandEnvelope, error: UIErrorEnvelope) -> UIErrorEnvelope {
    let hidden = redaction::hidden_fields(&envelope.command_kind);
    if hidden.is_empty() {
        return error;
    }
    let safe_message = redaction::scrub_message(&error.safe_message, &envelope.payload, &hidden);
    if safe_message == error.safe_message {
        return error;
    }
    UIErrorEnvelope {
        safe_message,
        sensitive_data_omitted: true,
        ..error
    }
}

/// Consult the idempotency record, then the expected projection revision.
///
/// A caller that has just opened a project asserts revision `0`; that is the
/// fresh-caller convention and asserts no expectation, so no staleness check
/// applies. Any non-zero value must equal the current projection revision.
fn check_idempotency(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    fingerprint: &str,
) -> Result<IdempotencyDecision, LedgerError> {
    if let Some(key) = &envelope.idempotency_key
        && let Some(prior) = ledger.lookup_idempotent(key, fingerprint)?
    {
        return Ok(match decode_stored(&prior) {
            Some(outcome) => IdempotencyDecision::Replay(outcome),
            None => IdempotencyDecision::Undecodable,
        });
    }
    let current = ledger.projection_revision(&envelope.project_scope)?;
    let expected = envelope.expected_projection_revision;
    if expected != 0 && expected != current {
        return Ok(IdempotencyDecision::Stale { expected, current });
    }
    Ok(IdempotencyDecision::Proceed { revision: current })
}

/// Insert an outcome if the key is absent, keeping an existing row.
///
/// The fingerprint is checked at write time: an existing row with a different
/// fingerprint is a conflict and is never overwritten.
fn store_outcome(
    ledger: &Ledger,
    key: &str,
    fingerprint: &str,
    outcome: &StoredOutcome,
) -> Result<(), LedgerError> {
    let serialized =
        serde_json::to_string(outcome).expect("the idempotent outcome is JSON-serializable");
    match ledger.lookup_idempotent(key, fingerprint)? {
        Some(_) => Ok(()),
        None => ledger.store_idempotent(key, fingerprint, &serialized),
    }
}

/// The durable event range a command produced.
fn event_range(before: u64, after: u64) -> Option<EventRange> {
    (after > before).then(|| EventRange {
        from_sequence: before + 1,
        to_sequence: after,
    })
}

/// The task identity carried by a command payload.
fn task_id_of(envelope: &UICommandEnvelope) -> Option<String> {
    envelope
        .payload
        .get("taskId")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Resolve a caller-supplied worker role.
///
/// An absent role is `None`; a label outside the twenty-one canonical roles is
/// rejected with a safe message.
fn requested_worker_role(payload: &Value) -> Result<Option<WorkerRole>, String> {
    match payload.get("role").and_then(Value::as_str) {
        Some(role) => WorkerRole::parse(role)
            .map(Some)
            .ok_or_else(|| format!("'{role}' is not a canonical worker role")),
        None => Ok(None),
    }
}

/// Whether the task is in `CANCEL_REQUESTED`.
fn task_is_cancel_requested(ledger: &Ledger, task_id: &str) -> bool {
    ledger
        .task(task_id)
        .ok()
        .flatten()
        .is_some_and(|task| task.state == TaskExecutionState::CancelRequested)
}

/// The cancellation token for one provider call, and an optional watcher that
/// cancels it when the task enters `CANCEL_REQUESTED` while the call runs.
async fn task_cancellation(
    state: &Arc<State>,
    envelope: &UICommandEnvelope,
) -> (CancellationToken, Option<tokio::task::JoinHandle<()>>) {
    let token = state.shutdown.child_token();
    let Some(task_id) = task_id_of(envelope) else {
        return (token, None);
    };
    if task_is_cancel_requested(&state.ledger, &task_id) {
        token.cancel();
        return (token, None);
    }
    let watcher = {
        let token = token.clone();
        let state = Arc::clone(state);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CANCELLATION_POLL_INTERVAL).await;
                if token.is_cancelled() {
                    break;
                }
                let ledger_state = Arc::clone(&state);
                let id = task_id.clone();
                let requested = tokio::task::spawn_blocking(move || {
                    task_is_cancel_requested(&ledger_state.ledger, &id)
                })
                .await
                .unwrap_or(false);
                if requested {
                    token.cancel();
                    break;
                }
            }
        })
    };
    (token, Some(watcher))
}

/// The asynchronous half of `dispatch` for provider commands.
///
/// A provider request is a network round trip with a deterministic timeout, so
/// it runs on the Tokio runtime. Everything it produces is then written as one
/// durable attempt, one external effect, its usage records, and one project
/// event. A failure is recorded the same way, and an `UNKNOWN` outcome
/// (timeout, cancellation, post-send transport failure) is stored under its
/// idempotency key so a retry cannot silently re-issue the request.
async fn dispatch_provider(
    state: &Arc<State>,
    envelope: UICommandEnvelope,
    kind: &'static str,
) -> WireResponse {
    // Defense in depth: the router already chose this path from the registered
    // domain, and the handler re-checks that its command belongs here.
    let spec = resolve_command_kind(kind).expect("a routed command is registered");
    if command_route(spec) != CommandRoute::Provider {
        return WireResponse::Err(wrong_route(
            spec,
            CommandRoute::Provider,
            &envelope.correlation_id,
        ));
    }
    let fingerprint = fingerprint(kind, &envelope);
    let before = {
        let state = Arc::clone(state);
        let checked_envelope = envelope.clone();
        let checked_fingerprint = fingerprint.clone();
        match tokio::task::spawn_blocking(move || {
            check_idempotency(&state.ledger, &checked_envelope, &checked_fingerprint)
        })
        .await
        {
            Ok(Ok(IdempotencyDecision::Proceed { revision })) => revision,
            Ok(Ok(IdempotencyDecision::Replay(outcome))) => return replay(outcome),
            Ok(Ok(IdempotencyDecision::Stale { expected, current })) => {
                return WireResponse::Err(stale_projection(&envelope, expected, current));
            }
            Ok(Ok(IdempotencyDecision::Undecodable)) => {
                return WireResponse::Err(undecodable(&envelope));
            }
            Ok(Err(error)) => return WireResponse::Err(idempotency_ledger_error(&envelope, error)),
            Err(error) => return WireResponse::Err(join_error(&envelope, error)),
        }
    };
    // A provider command may name a task only for its cancellation signal; the
    // task must still be one of this connection's project.
    {
        let state = Arc::clone(state);
        let checked_envelope = envelope.clone();
        match tokio::task::spawn_blocking(move || {
            task_scope_refusal(&state.ledger, &checked_envelope)
        })
        .await
        {
            Ok(Ok(Some(refusal))) => return WireResponse::Err(refusal),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => return WireResponse::Err(internal(&envelope, error)),
            Err(error) => return WireResponse::Err(join_error(&envelope, error)),
        }
    }

    let (profile, request, persist_profile) = match provider_call(state, &envelope, kind).await {
        Ok(call) => call,
        Err(error) => return WireResponse::Err(error),
    };

    let (cancel, watcher) = task_cancellation(state, &envelope).await;
    let outcome = state.provider.execute(&profile, &request, cancel).await;
    if let Some(watcher) = watcher {
        watcher.abort();
    }

    let project_id = envelope.project_scope.clone();
    let correlation_id = envelope.correlation_id.clone();

    match outcome {
        Ok(outcome) => {
            // ADR-208: a tested profile is persisted only after a validated
            // successful response, never before the request executes.
            if persist_profile {
                let save_state = Arc::clone(state);
                let saved = profile.clone();
                match tokio::task::spawn_blocking(move || {
                    save_state.ledger.save_provider_profile(&saved)
                })
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        return WireResponse::Err(error_envelope(
                            &correlation_id,
                            UIErrorCode::Internal,
                            format!("provider profile could not be stored: {error}"),
                            false,
                        ));
                    }
                    Err(error) => {
                        return WireResponse::Err(error_envelope(
                            &correlation_id,
                            UIErrorCode::Internal,
                            format!("the ledger worker stopped before it answered: {error}"),
                            true,
                        ));
                    }
                }
            }
            let event_payload = json!({
                "requestId": outcome.response.request_id,
                "providerProfileId": profile.provider_profile_id,
                "modelId": outcome.response.model_id,
                "latencyMs": outcome.response.latency_ms,
                "outcome": "COMPLETED",
                "usage": outcome.usage,
            });
            if let Err(error) = record_provider_request(
                state,
                &project_id,
                "provider.request.completed",
                &outcome.attempt,
                &outcome.effect,
                &outcome.usage,
                event_payload,
            )
            .await
            {
                return WireResponse::Err(error_envelope(
                    &correlation_id,
                    UIErrorCode::Internal,
                    error,
                    false,
                ));
            }
            let after = state
                .ledger
                .projection_revision(&project_id)
                .unwrap_or(before);
            let response = match response_envelope(
                &state.ledger,
                &envelope,
                kind,
                UIResponseStatus::Completed,
                json!({
                    "profile": profile,
                    "response": outcome.response,
                    "attempt": outcome.attempt,
                    "effect": outcome.effect,
                    "usage": outcome.usage,
                }),
                event_range(before, after),
                after,
            ) {
                Ok(response) => response,
                Err(error) => return WireResponse::Err(decision_ref_error(&envelope, error)),
            };
            if let Some(key) = &envelope.idempotency_key {
                let store_state = Arc::clone(state);
                let key = key.clone();
                let stored_fingerprint = fingerprint.clone();
                let stored = StoredOutcome::Response(response.clone());
                match tokio::task::spawn_blocking(move || {
                    store_outcome(&store_state.ledger, &key, &stored_fingerprint, &stored)
                })
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        return WireResponse::Err(idempotency_ledger_error(&envelope, error));
                    }
                    Err(error) => return WireResponse::Err(join_error(&envelope, error)),
                }
            }
            WireResponse::Ok(response)
        }
        Err(error) => {
            if let (Some(attempt), Some(effect)) = (&error.attempt, &error.effect) {
                let event_payload = json!({
                    "requestId": request.request_id,
                    "providerProfileId": profile.provider_profile_id,
                    "modelId": attempt.model_id,
                    "outcome": error.failure.code(),
                    "failureClass": attempt.attempt_state.as_str(),
                    "detail": error.failure.detail(),
                });
                let _ = record_provider_request(
                    state,
                    &project_id,
                    "provider.request.failed",
                    attempt,
                    effect,
                    &[],
                    event_payload,
                )
                .await;
            }
            let mut typed = provider_failure_envelope(&correlation_id, &error.failure);
            if is_unknown_outcome(&error.failure) {
                typed = unknown_outcome_envelope(typed);
                if let Some(key) = &envelope.idempotency_key {
                    let store_state = Arc::clone(state);
                    let key = key.clone();
                    let stored_fingerprint = fingerprint.clone();
                    let stored = StoredOutcome::Error(typed.clone());
                    match tokio::task::spawn_blocking(move || {
                        store_outcome(&store_state.ledger, &key, &stored_fingerprint, &stored)
                    })
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => {
                            eprintln!(
                                "NirmanSupervisor: the UNKNOWN outcome was not stored: {error}"
                            );
                        }
                        Err(error) => {
                            eprintln!(
                                "NirmanSupervisor: the UNKNOWN outcome was not stored: {error}"
                            );
                        }
                    }
                }
            }
            WireResponse::Err(typed)
        }
    }
}

/// The asynchronous half of `dispatch` for `agent.loop.run`.
///
/// One command hosts one worker attempt through the real `NirmanWorker.exe`
/// transport. The response is stored under the idempotency key, so a retry
/// returns the prior cycle instead of spawning a second worker.
#[cfg(windows)]
async fn dispatch_agent_loop(state: &Arc<State>, envelope: UICommandEnvelope) -> WireResponse {
    let kind = "agent.loop.run";
    let spec = resolve_command_kind(kind).expect("agent.loop.run is registered");
    if command_route(spec) != CommandRoute::AgentLoop {
        return WireResponse::Err(wrong_route(
            spec,
            CommandRoute::AgentLoop,
            &envelope.correlation_id,
        ));
    }
    let fingerprint = fingerprint(kind, &envelope);
    let before = {
        let state = Arc::clone(state);
        let checked_envelope = envelope.clone();
        let checked_fingerprint = fingerprint.clone();
        match tokio::task::spawn_blocking(move || {
            check_idempotency(&state.ledger, &checked_envelope, &checked_fingerprint)
        })
        .await
        {
            Ok(Ok(IdempotencyDecision::Proceed { revision })) => revision,
            Ok(Ok(IdempotencyDecision::Replay(outcome))) => return replay(outcome),
            Ok(Ok(IdempotencyDecision::Stale { expected, current })) => {
                return WireResponse::Err(stale_projection(&envelope, expected, current));
            }
            Ok(Ok(IdempotencyDecision::Undecodable)) => {
                return WireResponse::Err(undecodable(&envelope));
            }
            Ok(Err(error)) => return WireResponse::Err(idempotency_ledger_error(&envelope, error)),
            Err(error) => return WireResponse::Err(join_error(&envelope, error)),
        }
    };

    // A role named by the caller must be one of the twenty-one canonical roles.
    // The agent loop resolves the same role for the launch intent, so the
    // worker runs as the role the caller asked for.
    if let Err(message) = requested_worker_role(&envelope.payload) {
        return WireResponse::Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::InvalidPayload,
            message,
            false,
        ));
    }

    // The agent loop has no cancellation token of its own, so a task already in
    // CANCEL_REQUESTED is refused at the boundary instead of started.
    if let Some(task_id) = task_id_of(&envelope)
        && task_is_cancel_requested(&state.ledger, &task_id)
    {
        return WireResponse::Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::Cancelled,
            "the task is CANCEL_REQUESTED".to_owned(),
            false,
        ));
    }

    let cancel = state.shutdown.child_token();
    match agent_loop::execute(&state.ledger, &state.provider, &envelope, &cancel).await {
        Ok(result) => {
            let after = state
                .ledger
                .projection_revision(&envelope.project_scope)
                .unwrap_or(before);
            let response = match response_envelope(
                &state.ledger,
                &envelope,
                kind,
                UIResponseStatus::Completed,
                result,
                event_range(before, after),
                after,
            ) {
                Ok(response) => response,
                Err(error) => return WireResponse::Err(decision_ref_error(&envelope, error)),
            };
            if let Some(key) = &envelope.idempotency_key {
                let store_state = Arc::clone(state);
                let key = key.clone();
                let stored_fingerprint = fingerprint.clone();
                let stored = StoredOutcome::Response(response.clone());
                match tokio::task::spawn_blocking(move || {
                    store_outcome(&store_state.ledger, &key, &stored_fingerprint, &stored)
                })
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        return WireResponse::Err(idempotency_ledger_error(&envelope, error));
                    }
                    Err(error) => return WireResponse::Err(join_error(&envelope, error)),
                }
            }
            WireResponse::Ok(response)
        }
        Err(error) => WireResponse::Err(map_agent_error(&envelope, error)),
    }
}

/// Map an agent-loop failure to the typed UI error contract.
#[cfg(windows)]
fn map_agent_error(
    envelope: &UICommandEnvelope,
    error: agent_loop::AgentLoopError,
) -> UIErrorEnvelope {
    use agent_loop::AgentLoopError;
    let (code, retryable, message) = match &error {
        AgentLoopError::Invalid { .. } => (UIErrorCode::InvalidPayload, false, error.to_string()),
        AgentLoopError::Worker { .. } => (UIErrorCode::Unavailable, true, error.to_string()),
        AgentLoopError::Ledger(ledger) => {
            let (code, retryable) = ledger_ui_error(ledger);
            (code, retryable, error.to_string())
        }
        AgentLoopError::Tool(tools::ToolError::Denied { .. }) => {
            (UIErrorCode::PermissionDenied, false, error.to_string())
        }
        AgentLoopError::Tool(tools::ToolError::Invalid { .. }) => {
            (UIErrorCode::InvalidPayload, false, error.to_string())
        }
        AgentLoopError::Tool(tools::ToolError::Ledger(ledger)) => {
            let (code, retryable) = ledger_ui_error(ledger);
            (code, retryable, error.to_string())
        }
        AgentLoopError::Tool(tools::ToolError::Io(_)) => {
            (UIErrorCode::Internal, true, error.to_string())
        }
    };
    error_envelope(&envelope.correlation_id, code, message, retryable)
}

/// Resolve the profile and request for a provider command.
///
/// The returned flag says whether the profile is persisted after a validated
/// successful response (ADR-208); a failed test persists nothing.
// The error is a full envelope with the same rationale as the provider runtime:
// boxing it would ripple through every caller for no measurable gain.
#[allow(clippy::result_large_err)]
async fn provider_call(
    state: &Arc<State>,
    envelope: &UICommandEnvelope,
    kind: &str,
) -> Result<(ProviderProfile, ModelRequest, bool), UIErrorEnvelope> {
    match kind {
        "provider.test" => {
            let profile: ProviderProfile = match envelope.payload.get("profile") {
                Some(value) => serde_json::from_value(value.clone()).map_err(|error| {
                    error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        format!("provider profile is malformed: {error}"),
                        false,
                    )
                })?,
                None => {
                    return Err(error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        "provider.test requires a \"profile\" payload".to_owned(),
                        false,
                    ));
                }
            };
            let prompt = envelope
                .payload
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("Reply with the single word: ready")
                .to_owned();
            let request_id = envelope
                .payload
                .get("requestId")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("provider-test-{}", now_millis()));
            let task_id = envelope
                .payload
                .get("taskId")
                .and_then(Value::as_str)
                .unwrap_or("provider-connection-test")
                .to_owned();
            let request = ModelRequest::text(&request_id, &task_id, "supervisor", &prompt);
            Ok((profile, request, true))
        }
        "provider.execute" => {
            let profile_id = envelope
                .payload
                .get("providerProfileId")
                .or_else(|| envelope.payload.get("profileId"))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        "provider.execute requires a providerProfileId".to_owned(),
                        false,
                    )
                })?
                .to_owned();
            let profile = state
                .ledger
                .provider_profile(&profile_id)
                .map_err(|error| internal(envelope, error))?
                .ok_or_else(|| {
                    error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        format!("provider profile '{profile_id}' is not configured"),
                        false,
                    )
                })?;
            let request: ModelRequest = match envelope.payload.get("request") {
                Some(value) => serde_json::from_value(value.clone()).map_err(|error| {
                    error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        format!("model request is malformed: {error}"),
                        false,
                    )
                })?,
                None => {
                    return Err(error_envelope(
                        &envelope.correlation_id,
                        UIErrorCode::InvalidPayload,
                        "provider.execute requires a \"request\" payload".to_owned(),
                        false,
                    ));
                }
            };
            Ok((profile, request, false))
        }
        other => Err(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::UnknownCommand,
            format!("command '{other}' is not a provider command"),
            false,
        )),
    }
}

/// Record one provider attempt, its effect, its usage, and its event.
async fn record_provider_request(
    state: &Arc<State>,
    project_id: &str,
    event_type: &'static str,
    attempt: &nirman_domain::attempt::ProviderRequestAttempt,
    effect: &nirman_domain::effects::ExternalEffectRecord,
    usage: &[nirman_domain::provider::UsageRecord],
    event_payload: Value,
) -> Result<(), String> {
    let state = Arc::clone(state);
    let project_id = project_id.to_owned();
    let attempt = attempt.clone();
    let effect = effect.clone();
    let usage = usage.to_vec();
    match tokio::task::spawn_blocking(move || {
        state
            .ledger
            .record_provider_request(&attempt, &effect, &usage)?;
        state
            .ledger
            .record_event(&project_id, event_type, None, event_payload)?;
        Ok::<(), LedgerError>(())
    })
    .await
    {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(format!("provider records could not be stored: {error}")),
        Err(error) => Err(format!(
            "the ledger worker stopped before it answered: {error}"
        )),
    }
}

/// Whether the failure leaves the external effect `UNKNOWN`.
///
/// A timeout, a caller cancellation, and a transport failure after the request
/// may have been sent all mean the provider may have processed it. They are
/// never retried until reconciliation resolves the effect (TA §36.4).
fn is_unknown_outcome(failure: &ProviderFailure) -> bool {
    matches!(
        failure,
        ProviderFailure::Timeout { .. }
            | ProviderFailure::Cancelled
            | ProviderFailure::TransportUnknown { .. }
    )
}

/// Mark a typed failure as an `UNKNOWN` outcome that requires reconciliation.
fn unknown_outcome_envelope(mut envelope: UIErrorEnvelope) -> UIErrorEnvelope {
    envelope.retryable = false;
    envelope.recovery_action_optional =
        Some("reconcile the external effect before retrying".to_owned());
    envelope.safe_message = format!(
        "{}; the outcome is UNKNOWN and must be reconciled before retry",
        envelope.safe_message
    );
    envelope
}

/// Map a provider failure to the typed UI error contract.
fn provider_failure_envelope(correlation_id: &str, failure: &ProviderFailure) -> UIErrorEnvelope {
    let code = match failure {
        ProviderFailure::Authentication { .. } => UIErrorCode::AuthenticationFailed,
        ProviderFailure::Cancelled => UIErrorCode::Cancelled,
        ProviderFailure::InvalidResponse { .. } | ProviderFailure::Configuration { .. } => {
            UIErrorCode::InvalidPayload
        }
        ProviderFailure::Timeout { .. }
        | ProviderFailure::Transport { .. }
        | ProviderFailure::TransportUnknown { .. }
        | ProviderFailure::RateLimited { .. } => UIErrorCode::Unavailable,
    };
    error_envelope(
        correlation_id,
        code,
        format!("{}: {}", failure.code(), failure.detail()),
        failure.is_retryable(),
    )
}

/// The blocking half of `dispatch`: every ledger read and write happens here,
/// on a thread that the Tokio runtime does not schedule.
fn dispatch_blocking(
    state: &State,
    envelope: UICommandEnvelope,
    kind: &'static str,
    last_event_sequence: u64,
    route: CommandRoute,
) -> WireResponse {
    let spec = resolve_command_kind(kind).expect("a routed command is registered");
    if command_route(spec) != route {
        return WireResponse::Err(wrong_route(spec, route, &envelope.correlation_id));
    }
    let fingerprint = fingerprint(kind, &envelope);
    let before = match check_idempotency(&state.ledger, &envelope, &fingerprint) {
        Ok(IdempotencyDecision::Proceed { revision }) => revision,
        Ok(IdempotencyDecision::Replay(outcome)) => return replay(outcome),
        Ok(IdempotencyDecision::Stale { expected, current }) => {
            return WireResponse::Err(stale_projection(&envelope, expected, current));
        }
        Ok(IdempotencyDecision::Undecodable) => {
            return WireResponse::Err(undecodable(&envelope));
        }
        Err(error) => return WireResponse::Err(idempotency_ledger_error(&envelope, error)),
    };
    // The task a command names must belong to the command's project scope. The
    // check runs after a replay decision (a prior outcome is already scoped)
    // and before any use case mutates state.
    match task_scope_refusal(&state.ledger, &envelope) {
        Ok(Some(refusal)) => return WireResponse::Err(refusal),
        Ok(None) => {}
        Err(error) => return WireResponse::Err(internal(&envelope, error)),
    }

    let result = execute(state, &envelope, kind, last_event_sequence);
    // The durable execution loop is driven by durable command activity: one
    // idempotent tick per project frontier. A tick that selects work records
    // its decision; it launches nothing, so a failure here never fails the
    // command that triggered it.
    if let Err(error) = state.runtime.tick_project(
        &state.ledger,
        &envelope.project_scope,
        runtime::now_epoch_seconds(),
    ) {
        eprintln!("NirmanSupervisor: the runtime tick after '{kind}' failed: {error}");
    }
    let after = state
        .ledger
        .projection_revision(&envelope.project_scope)
        .unwrap_or(before);

    match result {
        Ok(value) => {
            let response = match response_envelope(
                &state.ledger,
                &envelope,
                kind,
                response_status(kind, &value),
                value,
                event_range(before, after),
                after,
            ) {
                Ok(response) => response,
                Err(error) => return WireResponse::Err(decision_ref_error(&envelope, error)),
            };
            if let Some(key) = &envelope.idempotency_key {
                let stored = StoredOutcome::Response(response.clone());
                if let Err(error) = store_outcome(&state.ledger, key, &fingerprint, &stored) {
                    return WireResponse::Err(idempotency_ledger_error(&envelope, error));
                }
            }
            WireResponse::Ok(response)
        }
        Err(error) => WireResponse::Err(map_error(&envelope, error)),
    }
}

/// The response status a successful command earns.
///
/// Almost every command that returns a value completed. An export is the
/// exception: its record can be unresolved (`UNKNOWN`, `RECONCILING`,
/// `COPYING`), refused (`BLOCKED`), or failed, and only `VERIFIED` is a
/// completed export. An unresolved record is never presented as success.
fn response_status(kind: &str, value: &Value) -> UIResponseStatus {
    if kind == "artifact.export" {
        return export::response_status(value);
    }
    if kind == "connection.reconnect" {
        // A replay that cannot advance the client's projection (a gap, an
        // ahead cursor, or an unsettled cutover) is a typed recovery response,
        // never a completed replay (BS §76.3).
        let advances = value
            .get("replay")
            .and_then(|replay| replay.get("advancesProjection"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        return if advances {
            UIResponseStatus::Completed
        } else {
            UIResponseStatus::Stale
        };
    }
    UIResponseStatus::Completed
}

/// A command failure, before it is mapped to a typed UI error code.
enum CommandError {
    /// The response could not name a durable authority decision record.
    NoDecisionRecord,
    /// The ledger rejected the command.
    Ledger(LedgerError),
    /// An Android authority rejected the command.
    Android(android::AndroidError),
    /// A tool-broker operation failed.
    Tool(tools::ToolError),
    /// The artifact export was refused or could not run.
    Export(export::ExportCommandError),
    /// A worker-coordination command was refused or could not run.
    Coordination(orchestration::CoordinationError),
    /// The provider settings update was refused or could not run.
    Settings(settings::SettingsError),
    /// A terminal session command was refused or could not run.
    Terminal(terminal_commands::TerminalError),
    /// The command kind is registered, but this build does not serve it yet.
    Unavailable(String),
}

impl From<LedgerError> for CommandError {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

/// Whether the ledger has ever recorded this project.
///
/// Every durable project record is an event and the projection revision is the
/// highest event sequence, so a non-zero revision means the ledger knows the
/// project.
fn project_is_known(ledger: &Ledger, project_id: &str) -> Result<bool, LedgerError> {
    Ok(ledger.projection_revision(project_id)? > 0)
}

/// Establish a project on its first open and return its projection revision.
///
/// The first `project.open` records a durable `project.opened` event, so the
/// project becomes known to the ledger and later entitlement checks have
/// something to check against. A later open writes nothing.
fn open_project(ledger: &Ledger, project_id: &str) -> Result<u64, LedgerError> {
    if !project_is_known(ledger, project_id)? {
        ledger.record_event(
            project_id,
            "project.opened",
            None,
            json!({ "projectId": project_id, "openedAt": timestamp_now() }),
        )?;
    }
    ledger.projection_revision(project_id)
}

/// The project-entitlement refusal for a handshake-bound connection.
///
/// TA §57.3 requires a project scope the caller is not entitled to be refused.
/// The canonical entitlement source is the host's project catalog, which does
/// not exist in this Rust tree; the strongest safe local check is that a
/// project becomes known to the ledger when it is opened, so a bound command
/// may not address a project the ledger has never seen. `project.open` is the
/// establishing command and is exempt. Legacy connections that bind
/// implicitly from their first command keep their prior behavior.
fn project_entitlement_refusal(
    binding: &ConnectionBinding,
    envelope: &UICommandEnvelope,
    ledger: &Ledger,
) -> Option<UIErrorEnvelope> {
    if binding.mode != BindingMode::Handshake || envelope.command_kind == "project.open" {
        return None;
    }
    match project_is_known(ledger, &envelope.project_scope) {
        Ok(true) => None,
        Ok(false) => Some(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::ProjectScopeRejected,
            format!(
                "project '{}' has not been opened in this installation; project.open establishes it",
                envelope.project_scope
            ),
            false,
        )),
        Err(error) => Some(error_envelope(
            &envelope.correlation_id,
            UIErrorCode::Internal,
            error.to_string(),
            false,
        )),
    }
}

/// The registered command kinds `execute` serves through
/// [`orchestration::serve`].
///
/// Every kind in this list has a handler in [`orchestration`]; a kind that is
/// served by disposition but absent here would fall through to the
/// "unavailable" default, which is a control-plane defect. The list is asserted
/// against the registry by the tests below.
const ORCHESTRATION_KINDS: [&str; 11] = [
    "worker.task.claim",
    "decision.resolve",
    "preview.start",
    "preview.stop",
    "preview.promote",
    "worker.handoff.submit",
    "worker.handoff.acknowledge",
    "worker.reconcile",
    "worker.step",
    "conversation.continue",
    "task.submit_instruction",
];

fn execute(
    state: &State,
    envelope: &UICommandEnvelope,
    kind: &str,
    last_event_sequence: u64,
) -> Result<Value, CommandError> {
    if kind == "artifact.build" {
        return artifact_build::execute(&state.ledger, envelope).map_err(CommandError::Tool);
    }
    if kind == "artifact.export" {
        return export::execute(&state.ledger, &state.exports, envelope)
            .map_err(CommandError::Export);
    }
    if kind == "settings.update_provider" {
        return settings::execute(&state.ledger, state.provider.store(), envelope)
            .map_err(CommandError::Settings);
    }
    if kind.starts_with("terminal.") {
        return terminal_commands::execute(&state.ledger, &state.terminals, envelope, kind)
            .map_err(CommandError::Terminal);
    }
    if ORCHESTRATION_KINDS.contains(&kind) {
        return orchestration::serve(
            &state.ledger,
            &envelope.project_scope,
            kind,
            &envelope.payload,
        )
        .map_err(CommandError::Coordination);
    }
    if kind.starts_with("android.") {
        return android::execute(&state.ledger, envelope, kind).map_err(CommandError::Android);
    }
    if matches!(kind, "workspace.apply_patch" | "validation.run") {
        return tools::execute(&state.ledger, envelope, kind).map_err(CommandError::Tool);
    }
    let scheduler = TaskScheduler::new(&state.ledger);
    let task_id = envelope
        .payload
        .get("taskId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();

    match kind {
        "task.start" => {
            let task_id = if task_id.is_empty() {
                format!("task-{}", now_millis())
            } else {
                task_id
            };
            let goal = envelope
                .payload
                .get("goal")
                .and_then(Value::as_str)
                .unwrap_or("unspecified goal");
            let task = scheduler.start(&envelope.project_scope, &task_id, goal)?;
            Ok(json!({ "task": task }))
        }
        "task.pause" => Ok(json!({ "task": scheduler.pause(&task_id)? })),
        "task.resume" => Ok(json!({ "task": scheduler.resume(&task_id)? })),
        "task.cancel" => Ok(json!({ "task": scheduler.cancel(&task_id)? })),
        "project.open" => {
            let revision = open_project(&state.ledger, &envelope.project_scope)?;
            Ok(json!({
                "tasks": state.ledger.tasks_for_project(&envelope.project_scope)?,
                "projectionRevision": revision,
            }))
        }
        "connection.reconnect" => {
            let after = reconnect_after_sequence(&envelope.payload, last_event_sequence);
            let plan = replay::plan_replay(
                &state.ledger,
                &replay::ReplayRequest {
                    project_id: envelope.project_scope.clone(),
                    after_sequence: after,
                },
            )?;
            Ok(json!({
                "tasks": plan.tasks,
                "projectionRevision": plan.snapshot_revision,
                "events": plan.events,
                "replay": plan.summary(),
            }))
        }
        other => {
            let reason = match orchestration::disposition(other) {
                Some(orchestration::CommandDisposition::Unavailable { reason }) => {
                    reason.to_owned()
                }
                // A kind whose disposition says it is served must never reach
                // the generic path: that is a routing defect, not a missing
                // feature.
                Some(disposition) if disposition.is_served() => format!(
                    "command '{other}' is served but reached no handler; this is a control-plane defect"
                ),
                _ => "the command is not registered".to_owned(),
            };
            Err(CommandError::Unavailable(reason))
        }
    }
}

/// The event sequence a reconnect replays after.
///
/// The command's explicit `afterSequence` wins; otherwise the durable cursor the
/// `SupervisorConnection` handshake bound is used (SCHEMAS §2.135
/// `last_event_sequence`).
fn reconnect_after_sequence(payload: &Value, handshake_cursor: u64) -> u64 {
    payload
        .get("afterSequence")
        .and_then(Value::as_u64)
        .unwrap_or(handshake_cursor)
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}

/// A process-unique token for identities created at runtime.
fn unique_token() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{:x}-{:x}-{:x}", std::process::id(), now_millis(), count)
}

/// The current UTC time as an RFC 3339 timestamp.
fn timestamp_now() -> String {
    format_timestamp(now_millis() as u64)
}

/// Format epoch milliseconds as an RFC 3339 UTC timestamp.
fn format_timestamp(epoch_millis: u64) -> String {
    let seconds = epoch_millis / 1_000;
    let millis = epoch_millis % 1_000;
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        day_seconds / 3_600,
        (day_seconds % 3_600) / 60,
        day_seconds % 60
    )
}

/// Convert days since the Unix epoch to a proleptic Gregorian date.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Why a response could not name the durable record that admitted it.
#[derive(Debug)]
enum DecisionRefError {
    /// The ledger could not be read.
    Ledger(LedgerError),
    /// No durable decision record exists for this command.
    NoRecord,
}

impl From<LedgerError> for DecisionRefError {
    fn from(error: LedgerError) -> Self {
        Self::Ledger(error)
    }
}

/// Build the canonical success envelope (SCHEMAS §1.41).
///
/// # Errors
///
/// Returns [`DecisionRefError`] when the command has no durable decision record
/// to reference, or when the ledger cannot be read. A response never carries a
/// reference to a decision that does not exist.
fn response_envelope(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    kind: &'static str,
    status: UIResponseStatus,
    result: Value,
    event_range_optional: Option<EventRange>,
    projection_revision: u64,
) -> Result<UIResponseEnvelope, DecisionRefError> {
    let authority_decision_ref = authority_decision_ref(
        ledger,
        envelope,
        kind,
        event_range_optional,
        projection_revision,
    )?;
    Ok(UIResponseEnvelope {
        response_id: format!("response-{}", unique_token()),
        command_id: envelope.correlation_id.clone(),
        correlation_id: envelope.correlation_id.clone(),
        causation_id: envelope.causation_id.clone(),
        project_id: envelope.project_scope.clone(),
        task_id_optional: task_id_of(envelope),
        status,
        result_schema_ref_optional: None,
        result_ref_optional: Some(result),
        projection_snapshot_ref_optional: Some(format!(
            "projection:{}:{projection_revision}",
            envelope.project_scope
        )),
        event_range_optional,
        authority_decision_ref,
        diagnostic_ref_optional: None,
        created_at: timestamp_now(),
    })
}

/// The authority decision reference of a response (SCHEMAS §1.41
/// `authorityDecisionRef`, BS §76.2).
///
/// The reference names the authority the command registry requires **and the
/// durable record that admitted this command**, so a caller can resolve what it
/// points at instead of reading a label this supervisor constructed:
///
/// - a task-lifecycle command references its committed `TaskTransition`
///   (`transition:<taskId>:<transitionId>`), the record the lifecycle authority
///   wrote for it;
/// - any other committed command references the last durable event it produced
///   inside its own event range (`event:<projectId>:<sequence>`);
/// - a read-only command that commits nothing references the project's durable
///   event head it was computed against (`event:<projectId>:<sequence>`).
///
/// When none of those exists — a project with no durable record at all — the
/// reference cannot be honest, and the command fails with a typed error instead
/// of presenting a constructed string (XL-2).
fn authority_decision_ref(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    kind: &'static str,
    event_range_optional: Option<EventRange>,
    projection_revision: u64,
) -> Result<String, DecisionRefError> {
    let spec = resolve_command_kind(kind).ok_or(DecisionRefError::NoRecord)?;
    let record = durable_decision_record(ledger, envelope, kind, event_range_optional)
        .or_else(|| {
            (projection_revision > 0)
                .then(|| format!("event:{}:{}", envelope.project_scope, projection_revision))
        })
        .ok_or(DecisionRefError::NoRecord)?;
    Ok(format!(
        "decision:{};authority:{};command:{};correlation:{};record:{}",
        deciding_component(spec.kind),
        spec.required_authority,
        spec.kind,
        envelope.correlation_id,
        record
    ))
}

/// The durable record a command committed, when it committed one.
///
/// A task-lifecycle command is answered by its own committed transition: the
/// lifecycle authority's `TaskTransition` is the decision, so the reference
/// names that row. Everything else names the last event of the range the command
/// produced.
fn durable_decision_record(
    ledger: &Ledger,
    envelope: &UICommandEnvelope,
    kind: &'static str,
    event_range_optional: Option<EventRange>,
) -> Option<String> {
    if matches!(
        kind,
        "task.start" | "task.pause" | "task.resume" | "task.cancel"
    ) && let Some(task_id) = task_id_of(envelope)
    {
        let transitions = ledger.task_transitions(&task_id).ok()?;
        if let Some(last) = transitions.last() {
            return Some(format!(
                "transition:{}:{}",
                last.task_id, last.transition_id
            ));
        }
    }
    event_range_optional
        .map(|range| format!("event:{}:{}", envelope.project_scope, range.to_sequence))
}

/// The real component that decided or answered a command in this supervisor.
fn deciding_component(kind: &str) -> &'static str {
    match kind {
        "project.open" => "Ledger.projection",
        "connection.reconnect" => "EventReplay",
        "task.start" | "task.pause" | "task.resume" | "task.cancel" | "worker.task.claim" => {
            "TaskScheduler"
        }
        "workspace.apply_patch" | "validation.run" | "artifact.build" => "ToolBroker",
        "decision.resolve" => "PolicyAuthority",
        "preview.start" | "preview.stop" => "PreviewCoordinator",
        "preview.promote" => "PreviewPromotionGate",
        "worker.handoff.submit" | "worker.handoff.acknowledge" | "worker.reconcile" => {
            "TaskScheduler"
        }
        "worker.step" => "WorkerRuntime",
        "conversation.continue" => "ConversationContinuationResolver",
        "task.submit_instruction" => "ConversationStore",
        "artifact.export" => "ArtifactAuthority",
        "settings.update_provider" => "OsCredentialStore",
        "provider.test" | "provider.execute" => "ProviderRuntime",
        "agent.loop.run" => "WorkerRuntime",
        other if other.starts_with("android.") => "AndroidWorkflowCoordinator",
        _ => "Ledger",
    }
}

/// Build the canonical typed error envelope (SCHEMAS §1.42).
fn error_envelope(
    correlation_id: &str,
    code: UIErrorCode,
    safe_message: String,
    retryable: bool,
) -> UIErrorEnvelope {
    UIErrorEnvelope {
        error_id: format!("error-{}", unique_token()),
        command_id: correlation_id.to_owned(),
        correlation_id: correlation_id.to_owned(),
        causation_id: None,
        code,
        category: code.category(),
        safe_message,
        retryable,
        retry_after_optional: None,
        recovery_action_optional: match code {
            UIErrorCode::StaleProjection => {
                Some("refresh the projection revision and retry".to_owned())
            }
            UIErrorCode::IdempotencyConflict => Some("retry with a new idempotency key".to_owned()),
            UIErrorCode::Unavailable => Some("retry after the dependency recovers".to_owned()),
            _ => None,
        },
        diagnostic_ref: String::new(),
        authority_decision_ref: format!("decision:rejected:{correlation_id}"),
        sensitive_data_omitted: true,
        created_at: timestamp_now(),
    }
}

/// The typed failure for a response that cannot name a durable decision record.
fn decision_ref_error(envelope: &UICommandEnvelope, error: DecisionRefError) -> UIErrorEnvelope {
    match error {
        DecisionRefError::Ledger(error) => internal(envelope, error),
        DecisionRefError::NoRecord => map_error(envelope, CommandError::NoDecisionRecord),
    }
}

fn internal(envelope: &UICommandEnvelope, error: LedgerError) -> UIErrorEnvelope {
    error_envelope(
        &envelope.correlation_id,
        UIErrorCode::Internal,
        error.to_string(),
        false,
    )
}

fn join_error(envelope: &UICommandEnvelope, error: tokio::task::JoinError) -> UIErrorEnvelope {
    error_envelope(
        &envelope.correlation_id,
        UIErrorCode::Internal,
        format!("the ledger worker stopped before it answered: {error}"),
        true,
    )
}

fn idempotency_ledger_error(envelope: &UICommandEnvelope, error: LedgerError) -> UIErrorEnvelope {
    match error {
        LedgerError::IdempotencyConflict(_) => error_envelope(
            &envelope.correlation_id,
            UIErrorCode::IdempotencyConflict,
            "this idempotency key was used for a different request".to_owned(),
            false,
        ),
        other => internal(envelope, other),
    }
}

fn stale_projection(envelope: &UICommandEnvelope, expected: u64, current: u64) -> UIErrorEnvelope {
    error_envelope(
        &envelope.correlation_id,
        UIErrorCode::StaleProjection,
        format!("expected projection revision {expected}, but the project is at {current}"),
        true,
    )
}

fn undecodable(envelope: &UICommandEnvelope) -> UIErrorEnvelope {
    error_envelope(
        &envelope.correlation_id,
        UIErrorCode::Internal,
        "the stored idempotent outcome cannot be decoded; refusing to re-execute".to_owned(),
        false,
    )
}

fn map_error(envelope: &UICommandEnvelope, error: CommandError) -> UIErrorEnvelope {
    let (code, retryable, message) = match &error {
        CommandError::NoDecisionRecord => (
            UIErrorCode::Internal,
            false,
            "the command committed no durable decision record to reference".to_owned(),
        ),
        CommandError::Unavailable(message) => (UIErrorCode::Unavailable, false, message.clone()),
        CommandError::Ledger(error) => {
            let (code, retryable) = ledger_ui_error(error);
            (code, retryable, error.to_string())
        }
        CommandError::Android(android::AndroidError::Rejected { code, message }) => (
            UIErrorCode::InvalidPayload,
            false,
            format!("{code}: {message}"),
        ),
        CommandError::Android(android::AndroidError::Ledger(error)) => {
            let (code, retryable) = ledger_ui_error(error);
            (code, retryable, error.to_string())
        }
        CommandError::Tool(tools::ToolError::Denied { code, message }) => (
            UIErrorCode::PermissionDenied,
            false,
            format!("{code}: {message}"),
        ),
        CommandError::Tool(tools::ToolError::Invalid { code, message }) => (
            UIErrorCode::InvalidPayload,
            false,
            format!("{code}: {message}"),
        ),
        CommandError::Terminal(error) => {
            let (code, retryable) = match error {
                terminal_commands::TerminalError::Invalid(_) => {
                    (UIErrorCode::InvalidPayload, false)
                }
                terminal_commands::TerminalError::NotFound(_) => {
                    (UIErrorCode::InvalidPayload, false)
                }
                terminal_commands::TerminalError::Closed(_) => {
                    (UIErrorCode::InvalidTransition, false)
                }
                terminal_commands::TerminalError::Process(_) => (UIErrorCode::Unavailable, true),
                terminal_commands::TerminalError::Denied(_) => {
                    (UIErrorCode::PermissionDenied, false)
                }
                terminal_commands::TerminalError::Ledger(ledger) => ledger_ui_error(ledger),
            };
            (code, retryable, error.to_string())
        }
        CommandError::Tool(tools::ToolError::Ledger(error)) => {
            let (code, retryable) = ledger_ui_error(error);
            (code, retryable, error.to_string())
        }
        CommandError::Tool(tools::ToolError::Io(error)) => {
            (UIErrorCode::Internal, true, error.to_string())
        }
        CommandError::Export(error) => {
            let (code, retryable) = match error {
                export::ExportCommandError::Invalid { .. } => (UIErrorCode::InvalidPayload, false),
                export::ExportCommandError::Export(
                    nirman_artifacts::ExportError::IdempotencyConflict { .. },
                ) => (UIErrorCode::IdempotencyConflict, false),
                export::ExportCommandError::Export(_) => (UIErrorCode::InvalidPayload, false),
                // The export service may be restarting; the record it holds is
                // not lost, but this command could not reach it.
                export::ExportCommandError::Service(_) => (UIErrorCode::Internal, true),
                export::ExportCommandError::Ledger(ledger) => ledger_ui_error(ledger),
            };
            (code, retryable, error.to_string())
        }
        CommandError::Coordination(orchestration::CoordinationError::Invalid { code, message }) => {
            (
                UIErrorCode::InvalidPayload,
                false,
                format!("{code}: {message}"),
            )
        }
        CommandError::Coordination(orchestration::CoordinationError::Conflict {
            code,
            message,
        }) => (
            UIErrorCode::InvalidTransition,
            false,
            format!("{code}: {message}"),
        ),
        CommandError::Coordination(orchestration::CoordinationError::Capability {
            code,
            message,
        }) => (
            UIErrorCode::Unavailable,
            false,
            format!("{code}: {message}"),
        ),
        CommandError::Coordination(orchestration::CoordinationError::Ledger(error)) => {
            let (code, retryable) = ledger_ui_error(error);
            (code, retryable, error.to_string())
        }
        CommandError::Settings(error) => {
            let (code, retryable) = match error {
                settings::SettingsError::Invalid { .. } => (UIErrorCode::InvalidPayload, false),
                settings::SettingsError::Credential(_) => (UIErrorCode::Unavailable, true),
                settings::SettingsError::Ledger(ledger) => ledger_ui_error(ledger),
            };
            (code, retryable, error.to_string())
        }
    };
    error_envelope(&envelope.correlation_id, code, message, retryable)
}

/// The typed UI error and retryability of a ledger failure.
fn ledger_ui_error(error: &LedgerError) -> (UIErrorCode, bool) {
    match error {
        LedgerError::InvalidTransition { .. } => (UIErrorCode::InvalidTransition, false),
        LedgerError::TaskNotFound(_) => (UIErrorCode::InvalidPayload, false),
        LedgerError::IdempotencyConflict(_) => (UIErrorCode::IdempotencyConflict, false),
        // A dependency cycle or a cross-project edge is a malformed request,
        // not a transient failure.
        LedgerError::DependencyCycle { .. }
        | LedgerError::DependencyProjectMismatch { .. }
        | LedgerError::CheckpointProjectMismatch { .. } => (UIErrorCode::InvalidPayload, false),
        // A malformed record is a durable-state defect, so a retry repeats it.
        LedgerError::MalformedCheckpoint(_) | LedgerError::MalformedTransition(_) => {
            (UIErrorCode::Internal, false)
        }
        // A non-canonical actor label is a control-plane defect, not a caller
        // error.
        LedgerError::UnknownTransitionActor(_) => (UIErrorCode::Internal, false),
        // A named session that does not exist is a malformed request.
        LedgerError::SessionNotFound(_) => (UIErrorCode::InvalidPayload, false),
        // A forbidden session transition or a claim the worker does not hold
        // conflicts with current lifecycle state.
        LedgerError::InvalidSessionTransition { .. } | LedgerError::ClaimNotHeld { .. } => {
            (UIErrorCode::InvalidTransition, false)
        }
        // A launch intent that omits a handshake-bound field is a control-plane
        // defect in the stored record.
        LedgerError::MalformedWorkerLaunchIntent(_) => (UIErrorCode::Internal, false),
        // Naming a worker run or lease that does not exist is a malformed
        // request.
        LedgerError::WorkerRunNotFound(_) | LedgerError::WorkerLeaseNotFound(_) => {
            (UIErrorCode::InvalidPayload, false)
        }
        // A second launch, a dead attempt, a stale lease epoch, an out-of-order
        // heartbeat, or a reclaimed attempt that claims completion all conflict
        // with current worker state.
        LedgerError::WorkerLaunchAlreadyPending { .. }
        | LedgerError::WorkerAttemptNotLive { .. }
        | LedgerError::StaleWorkerLease { .. }
        | LedgerError::HeartbeatOutOfOrder { .. }
        | LedgerError::WorkerLeaseExpired { .. }
        | LedgerError::ReclaimedAttemptCannotComplete(_) => (UIErrorCode::InvalidTransition, false),
        // A terminal outcome requested for a non-terminal state is malformed.
        LedgerError::NonTerminalWorkerState(_) => (UIErrorCode::InvalidPayload, false),
        // Naming a checkpoint or graph node that does not exist is a malformed
        // request.
        LedgerError::CheckpointNotFound(_) | LedgerError::TaskGraphNodeNotFound { .. } => {
            (UIErrorCode::InvalidPayload, false)
        }
        // A checkpoint that is not VALID, a restore reference that resolves to
        // no restore target, an evidence-free completion, and a move off a
        // terminal node all conflict with current durable state.
        LedgerError::CheckpointNotValid { .. }
        | LedgerError::CheckpointRestoreReferenceUnresolved { .. }
        | LedgerError::NodeCompletionWithoutEvidence { .. }
        | LedgerError::TaskGraphNodeTerminal { .. } => (UIErrorCode::InvalidTransition, false),
        // A stored token outside its closed set, a continuation decision its
        // record does not justify, or a tick replayed with another payload is a
        // durable-state defect; a retry repeats it.
        LedgerError::UnknownGraphToken { .. }
        | LedgerError::InvalidContinuationDecision { .. }
        | LedgerError::RuntimeTickConflict(_) => (UIErrorCode::Internal, false),
        // A tick with no identity is a malformed request.
        LedgerError::InvalidRuntimeTick(_) => (UIErrorCode::InvalidPayload, false),
        // A stale revision, a fenced epoch, an evidence-free completion, a
        // handshake in the wrong worker state, a task that cannot host a
        // launch, an already-resolved or expired approval, a changed approval
        // context, and an unusable quorum threshold all conflict with current
        // durable state (TA §45.1, BS §26.13, BS §80.5.4).
        LedgerError::StaleTransitionRevision { .. }
        | LedgerError::TransitionFenceRejected { .. }
        | LedgerError::TransitionWithoutEvidence { .. }
        | LedgerError::WorkerNotAwaitingHandshake { .. }
        | LedgerError::TaskNotRunnableForLaunch { .. }
        | LedgerError::ApprovalRequestResolved { .. }
        | LedgerError::ApprovalContextChanged(_)
        | LedgerError::ApprovalRequestExpired(_)
        | LedgerError::InvalidQuorumCount { .. } => (UIErrorCode::InvalidTransition, false),
        // A saturated physical capacity envelope is retryable: the resource
        // governor refuses now and the same request is admissible once it
        // drains (ADR-218: physical capacity only, never an AI budget).
        LedgerError::CapacityExhausted { .. } => (UIErrorCode::Unavailable, true),
        // The caller answered an approval against a projection it no longer
        // holds; it must resubscribe and re-read.
        LedgerError::StaleProjectionRevision { .. } => (UIErrorCode::StaleProjection, false),
        // Naming an approval request, choice, or evidence reference that does
        // not exist, or a record incomplete for its claimed state, is a
        // malformed request.
        LedgerError::ApprovalRequestNotFound(_)
        | LedgerError::ApprovalChoiceNotOffered { .. }
        | LedgerError::MalformedApprovalRequest(_)
        | LedgerError::MalformedEvidenceReference(_)
        | LedgerError::CheckpointKnownGoodWithoutEvidence { .. } => {
            (UIErrorCode::InvalidPayload, false)
        }
        // A handshake that does not present its committed launch digest is a
        // control-plane integrity defect; a retry repeats it.
        LedgerError::WorkerHandshakeDigestMismatch { .. } => (UIErrorCode::Internal, false),
        // Naming a conversation the ledger does not hold is a malformed request;
        // a stored aggregate that does not agree with its own lineage, or one
        // that no longer carries the canonical record, is a durable-state
        // defect (BS §82, TA §86.2).
        LedgerError::ConversationNotFound(_) => (UIErrorCode::InvalidPayload, false),
        LedgerError::MalformedConversation(_) | LedgerError::ConversationIncoherent { .. } => {
            (UIErrorCode::Internal, false)
        }
        // An unsettled proposal or a pending USER_REQUIRED conflict means the
        // conversation cannot continue yet (BS §82.1).
        LedgerError::ConversationUnsettledProposal { .. }
        | LedgerError::ConversationPendingUserResolution { .. } => {
            (UIErrorCode::InvalidTransition, false)
        }
        // A decision or instruction resolved against a revision the caller no
        // longer holds must be re-read (BS §82.1).
        LedgerError::ConversationStaleDecision { .. }
        | LedgerError::ConversationRevisionConflict { .. }
        | LedgerError::StaleTaskRevision { .. } => (UIErrorCode::StaleProjection, false),
        LedgerError::InvalidBuildGate(_)
        | LedgerError::InvalidValidationPlan(_)
        | LedgerError::InvalidSkillRecord(_) => (UIErrorCode::InvalidPayload, false),
        LedgerError::Sqlite(_) => (UIErrorCode::Internal, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger() -> Ledger {
        Ledger::open_in_memory().expect("in-memory ledger")
    }

    #[test]
    fn the_conversation_commands_are_routed_to_their_handlers() {
        for kind in ["conversation.continue", "task.submit_instruction"] {
            let spec = resolve_command_kind(kind).expect("registered");
            assert_eq!(
                command_route(spec),
                CommandRoute::Ledger,
                "{kind} is a local use case"
            );
            assert!(
                orchestration::disposition(kind)
                    .expect("registered")
                    .is_served(),
                "{kind} is served"
            );
            assert!(
                ORCHESTRATION_KINDS.contains(&kind),
                "{kind} is dispatched to orchestration::serve"
            );
            // The dispatch the command loop uses reaches the handler, and the
            // handler refuses an empty payload rather than reporting the kind
            // as unavailable.
            match orchestration::serve(
                &Ledger::open_in_memory().expect("ledger"),
                "p",
                kind,
                &json!({}),
            ) {
                Ok(_) => panic!("{kind} served an empty payload"),
                Err(error) => assert_eq!(error.code(), "MISSING_FIELD"),
            }
        }
    }

    fn command(
        kind: &str,
        project: &str,
        payload: Value,
        key: Option<&str>,
        expected: u64,
    ) -> UICommandEnvelope {
        UICommandEnvelope {
            schema_version: SCHEMA_VERSION,
            installation_id: "install".into(),
            user_scope: "user".into(),
            project_scope: project.into(),
            command_kind: kind.into(),
            payload,
            expected_projection_revision: expected,
            idempotency_key: key.map(str::to_owned),
            correlation_id: format!("corr-{kind}"),
            causation_id: None,
            sensitive_field_policy: "default".into(),
        }
    }

    #[test]
    fn an_installed_policy_admits_only_its_installed_ui_image() {
        let layout =
            std::env::temp_dir().join(format!("nirman-installed-layout-{}", std::process::id()));
        let supervisor_image = layout.join("NirmanSupervisor.exe");
        let ui_image = layout.join("Nirman.exe");
        assert_eq!(
            peer_policy(&supervisor_image),
            PeerPolicy::Installed {
                ui_image: ui_image.clone()
            }
        );
        let own_sid = "S-1-5-21-1-2-3-1001";
        let peer = |image_path: PathBuf, sid: &str, session: u32| {
            nirman_supervisor::win32_pipe::PeerIdentity {
                process_id: 4242,
                session_id: session,
                image_path,
                user_sid: sid.to_owned(),
            }
        };
        let policy = peer_policy(&supervisor_image);
        assert_eq!(
            peer_refusal(&policy, own_sid, 1, &peer(ui_image, own_sid, 1)),
            None,
            "the installed Nirman.exe is admitted"
        );
        assert!(
            peer_refusal(
                &policy,
                own_sid,
                1,
                &peer(
                    layout.join("Nirman.exe"),
                    own_sid.to_ascii_lowercase().as_str(),
                    1
                )
            )
            .is_none(),
            "case and separator normalization matches the installed image"
        );
        assert!(
            peer_refusal(
                &policy,
                own_sid,
                1,
                &peer(layout.join("NirmanWorker.exe"), own_sid, 1)
            )
            .is_some()
        );
        assert!(
            peer_refusal(
                &policy,
                own_sid,
                1,
                &peer(layout.join("Nirman.exe"), "S-1-5-21-1-2-3-2002", 1)
            )
            .is_some(),
            "another local user is denied"
        );
        assert!(
            peer_refusal(
                &policy,
                own_sid,
                1,
                &peer(layout.join("Nirman.exe"), own_sid, 2)
            )
            .is_some(),
            "another Windows session is denied"
        );
    }

    #[test]
    fn the_pipe_override_is_not_an_accepted_argument() {
        assert!(matches!(
            parse_args(&["--db".into(), "state.db".into()]),
            Ok(Invocation::Run { .. })
        ));
        assert!(parse_args(&["--pipe".into(), "nirman-supervisor".into()]).is_err());
    }

    #[test]
    fn timestamps_are_rfc3339_utc() {
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            format_timestamp(1_700_000_000_000),
            "2023-11-14T22:13:20.000Z"
        );
        assert_eq!(
            format_timestamp(1_700_000_000_123),
            "2023-11-14T22:13:20.123Z"
        );
    }

    #[test]
    fn a_fresh_revision_asserts_no_expectation_and_a_mismatch_is_stale() {
        let ledger = ledger();
        let fresh = command("task.start", "project", json!({}), Some("key"), 0);
        assert!(matches!(
            check_idempotency(&ledger, &fresh, "fp").expect("check"),
            IdempotencyDecision::Proceed { revision: 0 }
        ));

        TaskScheduler::new(&ledger)
            .start("project", "task-1", "goal")
            .expect("start");
        let current = ledger.projection_revision("project").expect("revision");
        assert!(current > 0);

        let stale = command(
            "task.start",
            "project",
            json!({}),
            Some("key-2"),
            current - 1,
        );
        match check_idempotency(&ledger, &stale, "fp-2").expect("check") {
            IdempotencyDecision::Stale {
                expected,
                current: observed,
            } => {
                assert_eq!(expected, current - 1);
                assert_eq!(observed, current);
            }
            other => panic!("expected STALE, got {other:?}"),
        }

        let exact = command("task.pause", "project", json!({}), Some("key-3"), current);
        assert!(matches!(
            check_idempotency(&ledger, &exact, "fp-3").expect("check"),
            IdempotencyDecision::Proceed { .. }
        ));
    }

    #[test]
    fn a_matching_duplicate_replays_and_a_conflicting_fingerprint_is_rejected() {
        let ledger = ledger();
        // XL-2: a response references the durable record that admitted it, so
        // the fixture starts the task whose transition the reference names.
        TaskScheduler::new(&ledger)
            .start("p", "task-1", "goal")
            .expect("start");
        let response = response_envelope(
            &ledger,
            &command("task.start", "p", json!({ "taskId": "task-1" }), None, 0),
            "task.start",
            UIResponseStatus::Completed,
            json!({ "ok": true }),
            None,
            0,
        )
        .expect("the started task has a durable transition to reference");
        let outcome = StoredOutcome::Response(response.clone());
        store_outcome(&ledger, "key", "fp-1", &outcome).expect("stored");

        let duplicate = command("task.start", "p", json!({}), Some("key"), 0);
        match check_idempotency(&ledger, &duplicate, "fp-1").expect("check") {
            IdempotencyDecision::Replay(StoredOutcome::Response(prior)) => {
                assert_eq!(prior, response);
            }
            other => panic!("expected a replay, got {other:?}"),
        }

        assert!(matches!(
            store_outcome(&ledger, "key", "fp-2", &outcome),
            Err(LedgerError::IdempotencyConflict(_))
        ));
        assert!(matches!(
            check_idempotency(&ledger, &duplicate, "fp-2"),
            Err(LedgerError::IdempotencyConflict(_))
        ));
        assert_eq!(
            ledger.lookup_idempotent("key", "fp-1").expect("prior"),
            Some(serde_json::to_string(&outcome).expect("json"))
        );
    }

    #[test]
    fn an_undecodable_stored_outcome_is_internal_and_never_reexecutes() {
        let ledger = ledger();
        ledger
            .store_idempotent("key", "fp", "not-an-envelope")
            .expect("stored");
        let envelope = command("task.start", "p", json!({}), Some("key"), 0);
        match check_idempotency(&ledger, &envelope, "fp").expect("check") {
            IdempotencyDecision::Undecodable => {}
            other => panic!("expected UNDECODABLE, got {other:?}"),
        }
        let error = undecodable(&envelope);
        assert_eq!(error.code, UIErrorCode::Internal);
        assert!(!error.retryable);
    }

    #[test]
    fn an_unknown_provider_outcome_is_stored_and_replayed_as_a_typed_error() {
        for failure in [
            ProviderFailure::Timeout { timeout_ms: 5 },
            ProviderFailure::Cancelled,
            ProviderFailure::TransportUnknown {
                detail: "reset".into(),
            },
        ] {
            assert!(is_unknown_outcome(&failure), "{failure:?}");
        }
        assert!(!is_unknown_outcome(&ProviderFailure::Authentication {
            status: Some(401),
            detail: "no".into(),
        }));
        assert!(!is_unknown_outcome(&ProviderFailure::Transport {
            detail: "refused".into(),
        }));

        let ledger = ledger();
        let envelope = command("provider.test", "p", json!({}), Some("key"), 0);
        let fingerprint = fingerprint("provider.test", &envelope);
        let stored = unknown_outcome_envelope(provider_failure_envelope(
            "corr",
            &ProviderFailure::Timeout { timeout_ms: 5 },
        ));
        store_outcome(&ledger, "key", &fingerprint, &StoredOutcome::Error(stored)).expect("stored");

        match check_idempotency(&ledger, &envelope, &fingerprint).expect("check") {
            IdempotencyDecision::Replay(StoredOutcome::Error(error)) => {
                assert_eq!(error.code, UIErrorCode::Unavailable);
                assert!(!error.retryable);
                assert!(error.recovery_action_optional.is_some());
            }
            other => panic!("expected the UNKNOWN error, got {other:?}"),
        }
    }

    #[test]
    fn a_cancel_requested_task_is_observed() {
        let ledger = ledger();
        let scheduler = TaskScheduler::new(&ledger);
        scheduler.start("p", "task-1", "goal").expect("start");
        assert!(!task_is_cancel_requested(&ledger, "task-1"));
        scheduler.cancel("task-1").expect("cancel");
        assert!(task_is_cancel_requested(&ledger, "task-1"));
    }

    #[test]
    fn only_canonical_worker_roles_are_accepted() {
        let canonical = WorkerRole::ALL[0].as_str();
        assert_eq!(
            requested_worker_role(&json!({ "role": canonical })),
            Ok(Some(WorkerRole::ALL[0]))
        );
        assert_eq!(requested_worker_role(&json!({})), Ok(None));
        assert!(requested_worker_role(&json!({ "role": "IMPLEMENTATION_WORKER" })).is_err());
        assert!(requested_worker_role(&json!({ "role": "" })).is_err());
    }

    #[test]
    fn the_pipe_name_is_derived_and_the_discovery_record_round_trips() {
        let base = std::env::temp_dir().join(format!("nirman-discovery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("dir");

        let first = supervisor_pipe_name("install-a", &base, 1);
        let second = supervisor_pipe_name("install-b", &base, 1);
        assert!(first.starts_with(SUPERVISOR_PIPE_NAME));
        assert_eq!(first, supervisor_pipe_name("install-a", &base, 1));
        assert_ne!(first, second, "installations never share a pipe name");
        // TA §57.3: the name is discriminated by the user's Windows session, so
        // two sessions of one user never share it either.
        assert_ne!(first, supervisor_pipe_name("install-a", &base, 2));
        assert!(first.contains("-s1-"), "{first}");

        let record = DiscoveryRecord {
            pipe_name: first,
            supervisor_instance_id: "supervisor-1".into(),
            installation_id: "install-a".into(),
            protocol_version: SCHEMA_VERSION,
            written_at: format_timestamp(0),
        };
        let path = base.join("supervisor-discovery.json");
        write_discovery_record_at(&path, &record).expect("written");
        assert_eq!(read_discovery_record_at(&path).expect("read"), record);

        let _ = std::fs::remove_dir_all(&base);
    }

    fn handshake_request() -> HandshakeRequest {
        HandshakeRequest {
            message_kind: HANDSHAKE_MESSAGE_KIND.to_owned(),
            protocol_version: SCHEMA_VERSION,
            installation_identity: "install-1".to_owned(),
            ui_instance_id: "ui-1".to_owned(),
            authenticated_user_scope: "user-1".to_owned(),
            project_scope: "project-1".to_owned(),
            last_event_sequence: 7,
        }
    }

    fn bound_command(kind: &str, project: &str) -> UICommandEnvelope {
        let mut envelope = command(kind, project, json!({}), None, 0);
        envelope.installation_id = "install-1".to_owned();
        envelope.user_scope = "user-1".to_owned();
        envelope
    }

    fn handshake_binding() -> ConnectionBinding {
        match evaluate_handshake(&handshake_request(), "install-1") {
            HandshakeOutcome::Accepted(binding) => binding,
            other => panic!("expected an accepted handshake, got {other:?}"),
        }
    }

    fn refusal_code(outcome: HandshakeOutcome) -> HandshakeRefusalCode {
        match outcome {
            HandshakeOutcome::Refused { code, .. } => code,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn sorted_keys(value: &Value) -> Vec<String> {
        let mut keys: Vec<String> = value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn a_handshake_binds_the_connection_scope() {
        let mut connection = ConnectionState::default();
        let value = serde_json::to_value(handshake_request()).expect("json");
        let response = dispatch_handshake(
            &mut connection,
            &value,
            HANDSHAKE_MESSAGE_KIND,
            "supervisor-1",
            "install-1",
        );
        let WireResponse::Welcome(welcome) = response else {
            panic!("expected a welcome response");
        };
        assert_eq!(welcome.message_kind, WELCOME_MESSAGE_KIND);
        assert_eq!(welcome.ui_instance_id, "ui-1");
        assert_eq!(welcome.supervisor_instance_id, "supervisor-1");
        assert_eq!(welcome.protocol_version, SCHEMA_VERSION);
        assert_eq!(welcome.installation_identity, "install-1");
        assert_eq!(welcome.authenticated_user_scope, "user-1");
        assert_eq!(welcome.project_scope, "project-1");
        assert_eq!(welcome.last_event_sequence, 7);
        assert!(welcome.connection_id.starts_with("connection-"));
        assert!(!connection.close_requested);
        let binding = connection.binding.expect("bound");
        assert_eq!(binding.mode, BindingMode::Handshake);
        assert_eq!(binding.project_scope, "project-1");

        // The welcome carries exactly the fields of SupervisorConnection
        // (SCHEMAS §2.135), plus the wire discriminator.
        let json = serde_json::to_value(&welcome).expect("json");
        let mut expected = [
            "connectionId",
            "uiInstanceId",
            "supervisorInstanceId",
            "protocolVersion",
            "installationIdentity",
            "authenticatedUserScope",
            "projectScope",
            "lastEventSequence",
            "heartbeatState",
            "supervisorHealth",
            "reconnectPolicy",
            "messageKind",
        ];
        expected.sort_unstable();
        assert_eq!(sorted_keys(&json), expected);
    }

    #[test]
    fn a_protocol_version_mismatch_is_refused_not_negotiated() {
        let mut request = handshake_request();
        request.protocol_version = SCHEMA_VERSION + 1;
        assert_eq!(
            refusal_code(evaluate_handshake(&request, "install-1")),
            HandshakeRefusalCode::ProtocolVersionMismatch
        );

        // The supervisor answers with its own version, never the client's.
        let mut connection = ConnectionState::default();
        let value = serde_json::to_value(&request).expect("json");
        let response = dispatch_handshake(
            &mut connection,
            &value,
            HANDSHAKE_MESSAGE_KIND,
            "supervisor-1",
            "install-1",
        );
        let WireResponse::Refused(refused) = response else {
            panic!("expected a refusal");
        };
        assert_eq!(refused.code, HandshakeRefusalCode::ProtocolVersionMismatch);
        assert_eq!(refused.protocol_version, SCHEMA_VERSION);
        assert!(connection.binding.is_none());
        assert!(connection.close_requested);
    }

    #[test]
    fn an_installation_identity_mismatch_is_refused() {
        let mut request = handshake_request();
        request.installation_identity = "another-installation".to_owned();
        assert_eq!(
            refusal_code(evaluate_handshake(&request, "install-1")),
            HandshakeRefusalCode::InstallationIdentityMismatch
        );
    }

    #[test]
    fn a_handshake_needs_a_user_scope_and_a_project_scope() {
        let mut request = handshake_request();
        request.authenticated_user_scope = "  ".to_owned();
        assert_eq!(
            refusal_code(evaluate_handshake(&request, "install-1")),
            HandshakeRefusalCode::AuthenticationFailed
        );
        request.authenticated_user_scope = "user-1".to_owned();
        request.project_scope = String::new();
        assert_eq!(
            refusal_code(evaluate_handshake(&request, "install-1")),
            HandshakeRefusalCode::ProjectScopeRejected
        );
        request.project_scope = "project-1".to_owned();
        request.ui_instance_id = String::new();
        assert_eq!(
            refusal_code(evaluate_handshake(&request, "install-1")),
            HandshakeRefusalCode::HandshakeInvalid
        );
    }

    #[test]
    fn a_second_handshake_on_a_bound_connection_is_refused() {
        let mut connection = ConnectionState::default();
        let value = serde_json::to_value(handshake_request()).expect("json");
        assert!(matches!(
            dispatch_handshake(
                &mut connection,
                &value,
                HANDSHAKE_MESSAGE_KIND,
                "supervisor-1",
                "install-1"
            ),
            WireResponse::Welcome(_)
        ));
        let response = dispatch_handshake(
            &mut connection,
            &value,
            HANDSHAKE_MESSAGE_KIND,
            "supervisor-1",
            "install-1",
        );
        let WireResponse::Refused(refused) = response else {
            panic!("expected a refusal");
        };
        assert_eq!(refused.code, HandshakeRefusalCode::HandshakeInvalid);
        assert!(connection.close_requested);
    }

    #[test]
    fn a_command_cannot_change_the_bound_user_or_project() {
        let binding = handshake_binding();
        let envelope = bound_command("task.start", "project-1");
        assert!(binding.scope_refusal(&envelope).is_none());

        let mut wrong_user = envelope.clone();
        wrong_user.user_scope = "user-2".to_owned();
        assert_eq!(
            binding.scope_refusal(&wrong_user).expect("refused").code,
            UIErrorCode::AuthenticationFailed
        );

        let mut wrong_installation = envelope.clone();
        wrong_installation.installation_id = "install-2".to_owned();
        assert_eq!(
            binding
                .scope_refusal(&wrong_installation)
                .expect("refused")
                .code,
            UIErrorCode::AuthenticationFailed
        );

        let mut wrong_project = envelope.clone();
        wrong_project.project_scope = "project-2".to_owned();
        assert_eq!(
            binding.scope_refusal(&wrong_project).expect("refused").code,
            UIErrorCode::ProjectScopeRejected
        );
    }

    #[test]
    fn a_legacy_first_command_binds_the_connection_implicitly() {
        let envelope = command("task.start", "project-a", json!({}), None, 0);
        let binding = ConnectionBinding::from_command(&envelope);
        assert_eq!(binding.mode, BindingMode::Implicit);
        assert_eq!(binding.project_scope, "project-a");
        assert_eq!(binding.connection_id, None);
        assert!(binding.scope_refusal(&envelope).is_none());

        let mut other = envelope.clone();
        other.project_scope = "project-b".to_owned();
        assert_eq!(
            binding.scope_refusal(&other).expect("refused").code,
            UIErrorCode::ProjectScopeRejected
        );
    }

    #[test]
    fn the_first_project_open_establishes_the_project() {
        let ledger = ledger();
        assert!(!project_is_known(&ledger, "project-1").expect("known"));
        assert_eq!(open_project(&ledger, "project-1").expect("open"), 1);
        assert!(project_is_known(&ledger, "project-1").expect("known"));

        // A later open writes nothing new.
        assert_eq!(open_project(&ledger, "project-1").expect("open again"), 1);
        let events = ledger.events_after("project-1", 0).expect("events");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, "project.opened");
    }

    #[test]
    fn a_bound_command_may_not_address_an_unopened_project() {
        let ledger = ledger();
        let binding = handshake_binding();
        let envelope = bound_command("task.start", "project-1");

        let refusal = project_entitlement_refusal(&binding, &envelope, &ledger).expect("refused");
        assert_eq!(refusal.code, UIErrorCode::ProjectScopeRejected);

        // project.open is the establishing command and is exempt.
        let open = bound_command("project.open", "project-1");
        assert!(project_entitlement_refusal(&binding, &open, &ledger).is_none());
        open_project(&ledger, "project-1").expect("open");

        // Once opened, the project is known and the command is admitted.
        assert!(project_entitlement_refusal(&binding, &envelope, &ledger).is_none());

        // A legacy implicit connection keeps its prior behavior.
        let implicit = ConnectionBinding::from_command(&envelope);
        assert!(project_entitlement_refusal(&implicit, &envelope, &ledger).is_none());
    }

    #[test]
    fn every_registered_command_routes_by_its_transaction_domain() {
        for spec in nirman_ipc::COMMAND_REGISTRY {
            let route = command_route(&spec);
            match spec.domain {
                TransactionDomain::External => {
                    assert_eq!(route, CommandRoute::Provider, "{}", spec.kind);
                }
                TransactionDomain::Device => {
                    assert_eq!(route, CommandRoute::Device, "{}", spec.kind);
                }
                TransactionDomain::Local | TransactionDomain::LocalOrDevice => {
                    assert!(
                        matches!(route, CommandRoute::Ledger | CommandRoute::AgentLoop),
                        "{}",
                        spec.kind
                    );
                }
            }
        }
        assert_eq!(
            command_route(resolve_command_kind("agent.loop.run").expect("registered")),
            CommandRoute::AgentLoop
        );
        assert_eq!(
            command_route(resolve_command_kind("provider.test").expect("registered")),
            CommandRoute::Provider
        );
        assert_eq!(
            command_route(resolve_command_kind("preview.start").expect("registered")),
            CommandRoute::Device
        );
    }

    #[test]
    fn the_authority_decision_ref_names_the_required_authority_and_real_decider() {
        let ledger = ledger();
        let mut envelope = command(
            "task.pause",
            "project",
            json!({ "taskId": "task-1" }),
            None,
            0,
        );
        let spec = resolve_command_kind("task.pause").expect("registered");

        // XL-2: a reference to a decision that does not exist is refused, not
        // constructed.
        assert!(matches!(
            authority_decision_ref(&ledger, &envelope, "task.pause", None, 0),
            Err(DecisionRefError::NoRecord)
        ));

        let scheduler = TaskScheduler::new(&ledger);
        scheduler.start("project", "task-1", "goal").expect("start");
        scheduler.pause("task-1").expect("pause");
        let reference = authority_decision_ref(&ledger, &envelope, "task.pause", None, 0)
            .expect("the committed transition is the decision record");
        assert!(reference.contains(spec.required_authority), "{reference}");
        assert!(reference.contains("TaskScheduler"), "{reference}");
        assert!(reference.contains(&envelope.correlation_id), "{reference}");
        // The reference resolves to the real durable row.
        let transitions = ledger.task_transitions("task-1").expect("transitions");
        let last = transitions.last().expect("a transition");
        assert!(
            reference.contains(&format!("record:transition:task-1:{}", last.transition_id)),
            "{reference}"
        );

        // A read-only projection that commits nothing references the durable
        // event head it was computed against.
        envelope.command_kind = "project.open".to_owned();
        open_project(&ledger, "project").expect("open");
        let head = ledger.projection_revision("project").expect("revision");
        let read = authority_decision_ref(&ledger, &envelope, "project.open", None, head)
            .expect("the opened project has a durable event");
        assert!(read.contains("Ledger.projection"), "{read}");
        assert!(read.contains("Workspace and policy authority"), "{read}");
        assert!(
            read.contains(&format!("record:event:project:{head}")),
            "{read}"
        );
    }

    #[test]
    fn a_command_whose_response_cannot_name_a_decision_record_fails_typed() {
        let ledger = ledger();
        let envelope = command("connection.reconnect", "unopened", json!({}), None, 0);
        // Nothing durable exists for this project, so there is no honest
        // reference to return.
        let error = match response_envelope(
            &ledger,
            &envelope,
            "connection.reconnect",
            UIResponseStatus::Completed,
            json!({}),
            None,
            0,
        ) {
            Ok(response) => panic!("a reference was constructed: {response:?}"),
            Err(error) => error,
        };
        let typed = decision_ref_error(&envelope, error);
        assert_eq!(typed.code, UIErrorCode::Internal);
        assert!(!typed.retryable);
    }

    #[test]
    fn a_causation_id_is_validated_against_the_record_it_claims() {
        let ledger = ledger();
        let mut envelope = command("task.pause", "project", json!({}), None, 0);
        assert_eq!(
            parse_causation("event:project:3"),
            Some(CausationRef::Event {
                project_id: "project".to_owned(),
                sequence: 3
            })
        );
        assert_eq!(
            parse_causation("transition:task-1:7"),
            Some(CausationRef::Transition {
                task_id: "task-1".to_owned(),
                transition_id: "7".to_owned()
            })
        );
        for unresolvable in [
            "event-42",
            "command:abc",
            "event:project",
            "event::1",
            "transition:task-1:",
        ] {
            assert_eq!(parse_causation(unresolvable), None, "{unresolvable}");
        }

        // Absent causation asserts nothing and is admitted.
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_none()
        );

        // An unresolvable form is refused, not silently accepted.
        envelope.causation_id = Some("event-42".to_owned());
        let refusal = causation_refusal(&ledger, &envelope)
            .expect("check")
            .expect("refused");
        assert_eq!(refusal.code, UIErrorCode::InvalidPayload);
        assert!(!refusal.retryable);

        // An event that does not exist is refused.
        envelope.causation_id = Some("event:project:1".to_owned());
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_some()
        );
        open_project(&ledger, "project").expect("open");
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_none(),
            "the durable project.opened event is causation for the command"
        );

        // An event of another project is refused: a connection cannot claim a
        // causal parent outside its authenticated scope.
        envelope.causation_id = Some("event:other-project:1".to_owned());
        let refusal = causation_refusal(&ledger, &envelope)
            .expect("check")
            .expect("refused");
        assert!(
            refusal.safe_message.contains("another project"),
            "{}",
            refusal.safe_message
        );

        // A committed transition resolves, an unknown one does not.
        TaskScheduler::new(&ledger)
            .start("project", "task-1", "goal")
            .expect("start");
        let transition = ledger
            .task_transitions("task-1")
            .expect("transitions")
            .first()
            .expect("a transition")
            .transition_id;
        envelope.causation_id = Some(format!("transition:task-1:{transition}"));
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_none()
        );
        envelope.causation_id = Some(format!("transition:task-1:{}", transition + 99));
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_some()
        );
        // A transition of a task in another project is refused, and a task that
        // does not exist is refused.
        envelope.causation_id = Some("transition:task-unknown:1".to_owned());
        assert!(
            causation_refusal(&ledger, &envelope)
                .expect("check")
                .is_some()
        );
        let mut other_scope = envelope.clone();
        other_scope.project_scope = "other-project".to_owned();
        other_scope.causation_id = Some(format!("transition:task-1:{transition}"));
        let refusal = causation_refusal(&ledger, &other_scope)
            .expect("check")
            .expect("refused");
        assert!(
            refusal.safe_message.contains("another project"),
            "{}",
            refusal.safe_message
        );

        // The response echoes the causation it validated.
        envelope.causation_id = Some("event:project:1".to_owned());
        let head = ledger.projection_revision("project").expect("revision");
        let response = response_envelope(
            &ledger,
            &envelope,
            "task.pause",
            UIResponseStatus::Completed,
            json!({}),
            None,
            head,
        )
        .expect("the project has a durable event");
        assert_eq!(response.causation_id, envelope.causation_id);
    }

    #[test]
    fn refused_connections_are_appended_to_the_audit_log() {
        let dir = std::env::temp_dir().join(format!("nirman-refusals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("refusals.jsonl");
        let record = ConnectionRefusalRecord {
            recorded_at: format_timestamp(0),
            code: HandshakeRefusalCode::AuthenticationFailed,
            safe_message: "the handshake carries no authenticated user scope".to_owned(),
            ui_instance_id: Some("ui-1".to_owned()),
            project_scope: None,
        };
        append_connection_refusal(&path, &record).expect("first");
        append_connection_refusal(&path, &record).expect("second");
        let body = std::fs::read_to_string(&path).expect("read");
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines.len(), 2);
        for line in lines {
            let back: ConnectionRefusalRecord = serde_json::from_str(line).expect("json");
            assert_eq!(back, record);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_envelope_still_parses_beside_a_handshake() {
        let envelope = command("task.start", "project", json!({}), None, 0);
        let value = serde_json::to_value(&envelope).expect("json");
        assert!(value.get("messageKind").is_none());
        let back: UICommandEnvelope = serde_json::from_value(value).expect("envelope");
        assert_eq!(back, envelope);

        let handshake = serde_json::to_value(handshake_request()).expect("json");
        assert_eq!(handshake["messageKind"], HANDSHAKE_MESSAGE_KIND);
        assert!(serde_json::from_value::<UICommandEnvelope>(handshake.clone()).is_err());
        let back: HandshakeRequest = serde_json::from_value(handshake).expect("handshake");
        assert_eq!(back, handshake_request());
    }

    #[test]
    fn a_command_without_an_identity_is_refused_before_binding() {
        let mut envelope = command("task.start", "project", json!({}), None, 0);
        assert!(identity_refusal(&envelope).is_none());

        envelope.user_scope = "   ".to_owned();
        let refusal = identity_refusal(&envelope).expect("an empty user scope is refused");
        assert_eq!(refusal.code, UIErrorCode::AuthenticationFailed);
        assert!(!refusal.retryable);

        envelope.user_scope = "user".to_owned();
        envelope.installation_id = String::new();
        assert_eq!(
            identity_refusal(&envelope)
                .expect("an empty installation is refused")
                .code,
            UIErrorCode::AuthenticationFailed
        );
    }

    #[test]
    fn a_command_cannot_address_a_task_of_another_project() {
        let ledger = ledger();
        TaskScheduler::new(&ledger)
            .start("project-a", "task-1", "goal")
            .expect("start");

        let own = command(
            "task.pause",
            "project-a",
            json!({ "taskId": "task-1" }),
            None,
            0,
        );
        assert!(task_scope_refusal(&ledger, &own).expect("check").is_none());

        let foreign = command(
            "task.cancel",
            "project-b",
            json!({ "taskId": "task-1" }),
            None,
            0,
        );
        let refusal = task_scope_refusal(&ledger, &foreign)
            .expect("check")
            .expect("refused");
        assert_eq!(refusal.code, UIErrorCode::ProjectScopeRejected);
        assert!(!refusal.retryable);
        assert!(
            refusal.safe_message.contains("task-1"),
            "{}",
            refusal.safe_message
        );

        // The task was not touched by the refused command.
        assert_eq!(
            ledger.task("task-1").expect("task").expect("present").state,
            TaskExecutionState::Running
        );

        // An unknown task is not refused here: the use case answers
        // TASK_NOT_FOUND. A command that names no task is unaffected.
        let unknown = command(
            "task.pause",
            "project-b",
            json!({ "taskId": "task-x" }),
            None,
            0,
        );
        assert!(
            task_scope_refusal(&ledger, &unknown)
                .expect("check")
                .is_none()
        );
        let no_task = command("project.open", "project-b", json!({}), None, 0);
        assert!(
            task_scope_refusal(&ledger, &no_task)
                .expect("check")
                .is_none()
        );
    }

    #[tokio::test]
    async fn project_locks_serialize_one_project_and_isolate_another() {
        let locks = ProjectLocks::default();
        let held = locks.lock("project-a").await;

        // Another project never waits behind the held one.
        assert!(locks.entry("project-b").await.try_lock().is_ok());
        // The same project serializes.
        assert!(locks.entry("project-a").await.try_lock().is_err());

        drop(held);
        assert!(locks.entry("project-a").await.try_lock().is_ok());
    }

    #[test]
    fn a_reconnect_defaults_to_the_handshake_cursor() {
        assert_eq!(reconnect_after_sequence(&json!({}), 12), 12);
        assert_eq!(
            reconnect_after_sequence(&json!({ "afterSequence": 3 }), 12),
            3
        );
    }
}

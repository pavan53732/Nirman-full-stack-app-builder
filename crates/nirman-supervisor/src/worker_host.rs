//! The real `WorkerTransport`: a per-lease named pipe plus a spawned
//! `NirmanWorker.exe` (TA §3.5, §57.11; milestone M5 work item 10).
//!
//! The kernel's [`WorkerRuntime`](nirman_kernel::WorkerRuntime) is a pure state
//! machine with a synchronous transport trait. This transport satisfies that
//! trait with a dedicated OS thread that owns a Tokio current-thread runtime:
//! the trait methods exchange commands and replies with that thread over
//! standard channels, and every pipe read or write is driven by `block_on`
//! inside it. A synchronous caller therefore never needs a runtime of its own,
//! and the pipe never leaks into the caller's thread.
//!
//! The order is fixed by the launch protocol: the pipe server instance is
//! created **first**, then the worker process is spawned from the supervisor's
//! own directory without a shell, the one-time launch token is written to its
//! standard input, and only then is the connection accepted. The worker holds
//! no provider credential, workspace handle, or socket (ADR-222), so this
//! transport hands it nothing but the token line and the pipe.
//!
//! The pipe is created through the one Win32 module ADR-267 licenses, with the
//! explicit worker DACL of TA 57.11: the invoking user plus, when the lease
//! declares one, exactly one per-lease AppContainer SID. ALL APPLICATION
//! PACKAGES is never granted, so a peer AppContainer can never open a worker's
//! pipe.

use std::io;
use std::io::Write as _;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::win32_pipe;
use nirman_kernel::{
    WorkerExecutableIdentity, WorkerLaunchIntent, WorkerProcessHandle, WorkerTransport,
};
use nirman_worker_ipc::{
    Channel, FRAME_HEADER_LEN, Frame, LaunchToken, MAX_FRAME_SIZE, SupervisorMessage, WorkerMessage,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, WriteHalf};
use tokio::net::windows::named_pipe::NamedPipeServer;

/// The default time to wait for the worker to connect to its pipe.
pub const DEFAULT_OPEN_TIMEOUT: Duration = Duration::from_secs(15);

/// The default time one `receive` waits for a message before reporting none.
///
/// The worker heartbeats every ten seconds, so a short window keeps the
/// synchronous caller responsive between messages without busy-waiting.
pub const DEFAULT_RECEIVE_TIMEOUT: Duration = Duration::from_millis(250);

/// `CREATE_NO_WINDOW`: the worker is a console image, and it must not flash a
/// console window when the supervisor runs without one.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The reply half of one host command.
type Reply<T> = Sender<Result<T, String>>;

/// One instruction for the host thread.
enum HostCommand {
    /// Create the pipe server, spawn the worker, and deliver its token.
    Spawn {
        executable: PathBuf,
        token_line: String,
        pipe_path: String,
        container_sid: Option<String>,
        reply: Reply<u32>,
    },
    /// Accept the worker's connection and start the frame reader.
    Open { timeout: Duration, reply: Reply<()> },
    /// Write one framed supervisor message.
    Send {
        message: SupervisorMessage,
        reply: Reply<()>,
    },
    /// Read the next worker message, waiting at most `timeout`.
    Receive {
        timeout: Duration,
        reply: Reply<Option<WorkerMessage>>,
    },
    /// Kill the worker and close the pipe.
    Terminate { reply: Reply<Option<i32>> },
    /// End the thread.
    Shutdown,
}

/// The supervisor-side transport backed by a dedicated OS thread.
///
/// It implements [`WorkerTransport`] with the real per-lease named pipe and a
/// real `NirmanWorker.exe` child process. Dropping it shuts the worker down and
/// joins the thread.
pub struct WorkerHostTransport {
    commands: Sender<HostCommand>,
    thread: Option<JoinHandle<()>>,
    exit_code: Arc<Mutex<Option<i32>>>,
    receive_timeout: Duration,
    open_timeout: Duration,
    pipe_path: Option<String>,
    /// The per-lease AppContainer SID the worker pipe's second ACE names, when
    /// the lease declares one (TA 57.11).
    worker_container_sid: Option<String>,
}

impl WorkerHostTransport {
    /// Start the host thread with the default timeouts.
    pub fn new() -> Self {
        let (commands, receiver) = mpsc::channel();
        let exit_code = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&exit_code);
        let thread = thread::Builder::new()
            .name("nirman-worker-host".to_owned())
            .spawn(move || host_thread(receiver, shared))
            .expect("the worker host thread starts");
        Self {
            commands,
            thread: Some(thread),
            exit_code,
            receive_timeout: DEFAULT_RECEIVE_TIMEOUT,
            open_timeout: DEFAULT_OPEN_TIMEOUT,
            pipe_path: None,
            worker_container_sid: None,
        }
    }

    /// Override how long one `receive` waits before reporting no message.
    #[must_use]
    pub fn with_receive_timeout(mut self, timeout: Duration) -> Self {
        self.receive_timeout = timeout;
        self
    }

    /// Name the AppContainer the worker for this lease runs in, so its pipe
    /// carries the two-ACE DACL of TA 57.11.
    ///
    /// The SID is validated by the pipe module: a SID outside the AppContainer
    /// range, or `ALL APPLICATION PACKAGES`, is refused rather than widened
    /// into the DACL.
    #[must_use]
    pub fn with_worker_container_sid(mut self, container_sid: Option<String>) -> Self {
        self.worker_container_sid = container_sid;
        self
    }

    /// Override how long `open_connection` waits for the worker to connect.
    #[must_use]
    pub fn with_open_timeout(mut self, timeout: Duration) -> Self {
        self.open_timeout = timeout;
        self
    }

    /// The worker's exit code, once the process has been terminated or waited
    /// on.
    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code.lock().map(|guard| *guard).unwrap_or(None)
    }

    /// Stop the worker and join the host thread.
    ///
    /// Idempotent: dropping the transport does the same thing.
    pub fn join_thread(&mut self) {
        let _ = self.commands.send(HostCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn request(&self, command: HostCommand) -> io::Result<()> {
        self.commands
            .send(command)
            .map_err(|_| io::Error::other("the worker host thread is not running"))
    }
}

impl Default for WorkerHostTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for WorkerHostTransport {
    fn drop(&mut self) {
        self.join_thread();
    }
}

impl WorkerTransport for WorkerHostTransport {
    type Error = io::Error;

    fn spawn(
        &mut self,
        executable: &WorkerExecutableIdentity,
        launch_token: &LaunchToken,
    ) -> Result<WorkerProcessHandle, Self::Error> {
        let token_line = serde_json::to_string(launch_token).map_err(io::Error::other)?;
        let pipe_path = launch_token
            .normalized_pipe_path()
            .map_err(io::Error::other)?;
        let (reply, answer) = mpsc::channel();
        self.request(HostCommand::Spawn {
            executable: PathBuf::from(&executable.executable_path),
            token_line,
            pipe_path,
            container_sid: self.worker_container_sid.clone(),
            reply,
        })?;
        let process_id = answer
            .recv()
            .map_err(|_| io::Error::other("the worker host thread stopped before it answered"))?
            .map_err(io::Error::other)?;
        // Keep the caller's spelling for the identity check in
        // `open_connection`; the normalized path is what the pipe was created
        // from.
        self.pipe_path = Some(launch_token.pipe_path.trim().to_owned());
        Ok(WorkerProcessHandle::from_process_id(process_id))
    }

    fn open_connection(
        &mut self,
        _process: WorkerProcessHandle,
        intent: &WorkerLaunchIntent,
    ) -> Result<(), Self::Error> {
        if self.pipe_path.as_deref() != Some(intent.pipe_name.trim()) {
            return Err(io::Error::other(
                "the launch intent names a different pipe than the one the worker was spawned on",
            ));
        }
        let (reply, answer) = mpsc::channel();
        self.request(HostCommand::Open {
            timeout: self.open_timeout,
            reply,
        })?;
        answer
            .recv()
            .map_err(|_| io::Error::other("the worker host thread stopped before it answered"))?
            .map_err(io::Error::other)
    }

    fn send(
        &mut self,
        _process: WorkerProcessHandle,
        message: &SupervisorMessage,
    ) -> Result<(), Self::Error> {
        let (reply, answer) = mpsc::channel();
        self.request(HostCommand::Send {
            message: message.clone(),
            reply,
        })?;
        answer
            .recv()
            .map_err(|_| io::Error::other("the worker host thread stopped before it answered"))?
            .map_err(io::Error::other)
    }

    fn receive(
        &mut self,
        _process: WorkerProcessHandle,
    ) -> Result<Option<WorkerMessage>, Self::Error> {
        let (reply, answer) = mpsc::channel();
        self.request(HostCommand::Receive {
            timeout: self.receive_timeout,
            reply,
        })?;
        answer
            .recv()
            .map_err(|_| io::Error::other("the worker host thread stopped before it answered"))?
            .map_err(io::Error::other)
    }

    fn terminate(&mut self, _process: WorkerProcessHandle) -> Result<(), Self::Error> {
        let (reply, answer) = mpsc::channel();
        self.request(HostCommand::Terminate { reply })?;
        answer
            .recv()
            .map_err(|_| io::Error::other("the worker host thread stopped before it answered"))?
            .map_err(io::Error::other)?;
        Ok(())
    }
}

/// The host thread: one Tokio current-thread runtime, one worker at a time.
fn host_thread(commands: Receiver<HostCommand>, exit_code: Arc<Mutex<Option<i32>>>) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    let mut state = HostState::default();
    while let Ok(command) = commands.recv() {
        match command {
            HostCommand::Spawn {
                executable,
                token_line,
                pipe_path,
                container_sid,
                reply,
            } => {
                let result = runtime.block_on(async {
                    state.spawn(
                        &executable,
                        &token_line,
                        &pipe_path,
                        container_sid.as_deref(),
                    )
                });
                let _ = reply.send(result);
            }
            HostCommand::Open { timeout, reply } => {
                let result = runtime.block_on(async { state.open(timeout).await });
                let _ = reply.send(result);
            }
            HostCommand::Send { message, reply } => {
                let result = runtime.block_on(async { state.send(&message).await });
                let _ = reply.send(result);
            }
            HostCommand::Receive { timeout, reply } => {
                let result = runtime.block_on(async { state.receive(timeout).await });
                let _ = reply.send(result);
            }
            HostCommand::Terminate { reply } => {
                let code = runtime.block_on(async { state.terminate() });
                store_exit_code(&exit_code, code);
                let _ = reply.send(Ok(code));
            }
            HostCommand::Shutdown => {
                let code = runtime.block_on(async { state.terminate() });
                store_exit_code(&exit_code, code);
                break;
            }
        }
    }
    let code = runtime.block_on(async { state.terminate() });
    store_exit_code(&exit_code, code);
}

fn store_exit_code(shared: &Mutex<Option<i32>>, code: Option<i32>) {
    if let Some(code) = code
        && let Ok(mut guard) = shared.lock()
    {
        *guard = Some(code);
    }
}

/// Everything the host thread owns for one worker attempt.
#[derive(Default)]
struct HostState {
    server: Option<NamedPipeServer>,
    writer: Option<WriteHalf<NamedPipeServer>>,
    frames: Option<tokio::sync::mpsc::Receiver<Result<WorkerMessage, String>>>,
    reader: Option<tokio::task::JoinHandle<()>>,
    child: Option<Child>,
    /// The job every worker process and descendant runs inside (TA §57.11).
    /// Dropping it closes the last handle, and the job's kill-on-close limit
    /// terminates any remaining process of the attempt.
    job: Option<win32_pipe::SandboxJob>,
}

impl HostState {
    /// Create the pipe server, spawn the worker, and write its launch token.
    fn spawn(
        &mut self,
        executable: &Path,
        token_line: &str,
        pipe_path: &str,
        container_sid: Option<&str>,
    ) -> Result<u32, String> {
        if self.child.is_some() || self.server.is_some() {
            return Err("a worker is already hosted on this transport".to_owned());
        }
        // The instance is created with the explicit worker DACL of TA §57.11
        // through the one Win32 module ADR-267 licenses, so the pipe is never
        // reachable under the process default DACL. The worker is local
        // (TA §3.5, ADR-222), so a remote client is refused by the same call.
        let server = win32_pipe::create_worker_pipe(pipe_path, container_sid, true)
            .map_err(|error| format!("cannot create {pipe_path}: {error}"))?;
        // The worker holds no provider credential or unrelated environment
        // (ADR-222): its environment is cleared to the three variables the
        // Windows loader and temp directories require, never inherited.
        let mut child = Command::new(executable)
            .env_clear()
            .env(
                "SYSTEMROOT",
                std::env::var_os("SYSTEMROOT").unwrap_or_default(),
            )
            .env("TEMP", std::env::var_os("TEMP").unwrap_or_default())
            .env("TMP", std::env::var_os("TMP").unwrap_or_default())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | win32_pipe::CREATE_SUSPENDED)
            .spawn()
            .map_err(|error| format!("cannot start {}: {error}", executable.display()))?;
        // The child starts suspended, is assigned to its own SandboxJob, and
        // only then resumed: it cannot run an instruction outside the job.
        let job = match win32_pipe::SandboxJob::create(
            nirman_policy::SandboxProfile::RestrictedProcess,
        ) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("cannot create the worker sandbox job: {error}"));
            }
        };
        if let Err(error) = job
            .assign_pid(child.id())
            .and_then(|()| win32_pipe::resume_suspended_process(child.id()))
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("cannot contain the worker process: {error}"));
        }
        self.job = Some(job);
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            self.job = None;
            return Err("the worker process has no standard input".to_owned());
        };
        let delivered = stdin
            .write_all(token_line.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush());
        drop(stdin);
        if let Err(error) = delivered {
            let _ = child.kill();
            let _ = child.wait();
            self.job = None;
            return Err(format!("cannot deliver the launch token: {error}"));
        }
        let process_id = child.id();
        self.server = Some(server);
        self.child = Some(child);
        Ok(process_id)
    }

    /// Accept the connection and start reading frames off the pipe.
    async fn open(&mut self, timeout: Duration) -> Result<(), String> {
        let server = self
            .server
            .take()
            .ok_or_else(|| "no pipe server is waiting for the worker".to_owned())?;
        match tokio::time::timeout(timeout, server.connect()).await {
            Err(_) => Err("timed out waiting for the worker to connect".to_owned()),
            Ok(Err(error)) => Err(format!("the worker did not connect: {error}")),
            Ok(Ok(())) => {
                let (mut reader, writer) = tokio::io::split(server);
                let (sender, frames) = tokio::sync::mpsc::channel(64);
                let reader_task = tokio::spawn(async move {
                    loop {
                        match read_worker_message(&mut reader).await {
                            Ok(Some(message)) => {
                                if sender.send(Ok(message)).await.is_err() {
                                    break;
                                }
                            }
                            Ok(None) => {
                                let _ = sender
                                    .send(Err("the worker closed the connection".to_owned()))
                                    .await;
                                break;
                            }
                            Err(error) => {
                                let _ = sender.send(Err(error)).await;
                                break;
                            }
                        }
                    }
                });
                self.writer = Some(writer);
                self.frames = Some(frames);
                self.reader = Some(reader_task);
                Ok(())
            }
        }
    }

    /// Write one framed supervisor message.
    async fn send(&mut self, message: &SupervisorMessage) -> Result<(), String> {
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| "no worker connection is open".to_owned())?;
        let frame = message.to_frame().map_err(|error| error.to_string())?;
        writer
            .write_all(&frame.encode())
            .await
            .map_err(|error| error.to_string())?;
        writer.flush().await.map_err(|error| error.to_string())
    }

    /// Read the next worker message, or `None` when the window elapses first.
    async fn receive(&mut self, timeout: Duration) -> Result<Option<WorkerMessage>, String> {
        let frames = self
            .frames
            .as_mut()
            .ok_or_else(|| "no worker connection is open".to_owned())?;
        match tokio::time::timeout(timeout, frames.recv()).await {
            Err(_) => Ok(None),
            Ok(Some(Ok(message))) => Ok(Some(message)),
            Ok(Some(Err(error))) => Err(error),
            Ok(None) => Err("the worker connection is closed".to_owned()),
        }
    }

    /// Kill the worker, close the pipe, and report the exit code.
    fn terminate(&mut self) -> Option<i32> {
        self.writer = None;
        if let Some(reader) = self.reader.take() {
            reader.abort();
        }
        self.frames = None;
        self.server = None;
        let mut child = self.child.take()?;
        let _ = child.kill();
        let code = child.wait().ok().and_then(|status| status.code());
        self.job = None;
        code
    }
}

/// Read one framed worker message from the pipe.
///
/// A clean end of stream before the first header byte is `Ok(None)`; a partial
/// header or payload is an error, because the stream position is no longer
/// meaningful.
async fn read_worker_message<R>(reader: &mut R) -> Result<Option<WorkerMessage>, String>
where
    R: AsyncRead + Unpin,
{
    let mut header = [0u8; FRAME_HEADER_LEN];
    let first = reader
        .read(&mut header[..1])
        .await
        .map_err(|error| error.to_string())?;
    if first == 0 {
        return Ok(None);
    }
    reader
        .read_exact(&mut header[1..])
        .await
        .map_err(|error| error.to_string())?;
    let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
    if length > MAX_FRAME_SIZE {
        return Err(format!(
            "frame payload {length} exceeds the {MAX_FRAME_SIZE}-byte maximum"
        ));
    }
    let channel = Channel::from_u8(header[4]).map_err(|error| error.to_string())?;
    let mut payload = vec![0u8; length];
    reader
        .read_exact(&mut payload)
        .await
        .map_err(|error| error.to_string())?;
    let frame = Frame::new(channel, payload).map_err(|error| error.to_string())?;
    WorkerMessage::from_frame(frame)
        .map(Some)
        .map_err(|error| error.to_string())
}

/// The `NirmanWorker.exe` beside the running supervisor executable.
///
/// The worker is never resolved through `PATH`: it is the image shipped in the
/// same directory as `NirmanSupervisor.exe`, so a stray executable elsewhere
/// on the machine can never be launched instead.
pub fn worker_executable_path() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let directory = executable
        .parent()
        .ok_or_else(|| io::Error::other("the supervisor executable has no directory"))?;
    Ok(directory.join("NirmanWorker.exe"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nirman_worker_ipc::WorkerLimits;

    fn token(pipe: &str) -> LaunchToken {
        LaunchToken {
            pipe_path: pipe.to_owned(),
            worker_id: "worker-1".to_owned(),
            lease_id: "lease-1".to_owned(),
            attempt_id: "attempt-1".to_owned(),
            role: nirman_ipc::WorkerRole::PrimaryOrchestrator
                .as_str()
                .to_owned(),
            execution_profile: nirman_policy::SandboxProfile::AUTONOMOUS_DEFAULT
                .as_str()
                .to_owned(),
            model_profile_id: "profile-a".to_owned(),
            limits: WorkerLimits::default(),
            launch_nonce: None,
        }
    }

    #[test]
    fn spawning_a_missing_executable_fails_cleanly() {
        let pipe = format!("nirman-host-test-missing-{}", std::process::id());
        let mut transport = WorkerHostTransport::new();
        let executable =
            WorkerExecutableIdentity::new(r"C:\nirman-does-not-exist\NirmanWorker.exe", "0.0.0");
        let error = transport
            .spawn(&executable, &token(&pipe))
            .expect_err("a missing image cannot spawn");
        assert!(error.to_string().contains("cannot start"), "{error}");

        // The host thread survived the failed spawn and still serves commands.
        transport
            .terminate(WorkerProcessHandle::from_process_id(1))
            .expect("terminate is a no-op when no worker runs");
        assert_eq!(transport.exit_code(), None);
        transport.join_thread();
    }

    #[test]
    fn opening_a_different_pipe_than_the_spawned_one_is_refused() {
        let mut transport = WorkerHostTransport::new();
        let intent = WorkerLaunchIntent {
            worker_run_id: "worker-run-1".to_owned(),
            lease_id: "lease-1".to_owned(),
            attempt_id: "attempt-1".to_owned(),
            role: "IMPLEMENTATION_WORKER".to_owned(),
            execution_profile: "workspace-write".to_owned(),
            model_profile_id: "profile-a".to_owned(),
            limits: WorkerLimits::default(),
            pipe_name: "nirman-host-test-unspawned".to_owned(),
            executable: WorkerExecutableIdentity::new(
                r"C:\nirman-does-not-exist\NirmanWorker.exe",
                "0.0.0",
            ),
        };
        let error = transport
            .open_connection(WorkerProcessHandle::from_process_id(1), &intent)
            .expect_err("an unspawned pipe cannot be opened");
        assert!(error.to_string().contains("different pipe"), "{error}");
    }
}

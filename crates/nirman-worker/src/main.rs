//! `NirmanWorker.exe` — the isolated reasoning process, one per worker lease
//! (TA §3.5, §57.11, ADR-222).
//!
//! A worker holds no provider credential, no workspace handle, and no socket.
//! It reasons over its `WorkerConnection` and nothing else.
//!
//! This binary is the worker end of the connection: it reads its one-time
//! launch token from standard input, opens the per-lease named pipe, performs
//! the `HELLO`/`WELCOME` handshake, and then services heartbeats and the
//! supervisor's control messages. It opens no socket, no workspace file, and
//! spawns no process.

mod execution;
mod mapping;

use std::io::{self, BufRead};
use std::process::ExitCode;

use nirman_worker_ipc::{
    FRAME_HEADER_LEN, LaunchToken, MAX_FRAME_SIZE, SupervisorToWorkerKind, WorkerIpcError,
};
#[cfg(windows)]
use nirman_worker_ipc::{Frame, HEARTBEAT_INTERVAL_MS, SupervisorMessage, WorkerMessage};

/// The process exit codes of `NirmanWorker.exe`.
///
/// The protocol does not fix these in the canonical documents; this table is
/// the binary's own convention and is kept stable for the supervisor and its
/// fixtures.
///
/// - `0` (`EXIT_OK`) — an orderly end: `CLOSE`, or a `DECISION` to terminate.
/// - `1` (`EXIT_WORKER_FAILURE`) — the reasoning driver rejected the exchange
///   (an out-of-order message, a malformed event, an unanchored mutation).
/// - `2` (`EXIT_LAUNCH_FAILURE`) — a bad or missing launch token.
/// - `3` (`EXIT_CONNECTION_FAILURE`) — a broken connection or protocol error.
/// - `4` (`EXIT_LEASE_LOST`) — the lease was fenced or the incarnation replaced.
const EXIT_OK: u8 = 0;
const EXIT_WORKER_FAILURE: u8 = 1;
const EXIT_LAUNCH_FAILURE: u8 = 2;
const EXIT_CONNECTION_FAILURE: u8 = 3;
const EXIT_LEASE_LOST: u8 = 4;

/// What the connection loop does with one supervisor message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SupervisorAction {
    /// Recognized; the connection continues.
    Continue,
    /// Answer with `CANCEL_ACK`.
    AcknowledgeCancel,
    /// Announce `EXIT` and end the process.
    Stop {
        /// The reason recorded in `EXIT`.
        reason: &'static str,
        /// The process exit code.
        exit_code: u8,
    },
}

/// Map a supervisor message kind to its connection-loop effect.
///
/// `PAUSE` and `RESUME` keep the connection serving: the reasoning driver
/// records the suspension, and heartbeats are liveness signals that must
/// continue regardless (TA §57.11). `FENCE` and `REPLACE` end this incarnation
/// because it can no longer act under its lease. `RECONCILE` and `RECOVER` are
/// requests the reasoning loop answers; the connection loop keeps serving.
fn classify(kind: SupervisorToWorkerKind) -> SupervisorAction {
    match kind {
        SupervisorToWorkerKind::Cancel => SupervisorAction::AcknowledgeCancel,
        SupervisorToWorkerKind::Close => SupervisorAction::Stop {
            reason: "CLOSE",
            exit_code: EXIT_OK,
        },
        SupervisorToWorkerKind::Fence => SupervisorAction::Stop {
            reason: "FENCE",
            exit_code: EXIT_LEASE_LOST,
        },
        SupervisorToWorkerKind::Replace => SupervisorAction::Stop {
            reason: "REPLACE",
            exit_code: EXIT_LEASE_LOST,
        },
        SupervisorToWorkerKind::Welcome
        | SupervisorToWorkerKind::CycleInput
        | SupervisorToWorkerKind::ModelEvent
        | SupervisorToWorkerKind::ProposalResult
        | SupervisorToWorkerKind::CapabilityAnswer
        | SupervisorToWorkerKind::Decision
        | SupervisorToWorkerKind::Pause
        | SupervisorToWorkerKind::Resume
        | SupervisorToWorkerKind::PlanSuperseded
        | SupervisorToWorkerKind::Reconcile
        | SupervisorToWorkerKind::Recover => SupervisorAction::Continue,
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--version") | Some("-V") => {
            println!("NirmanWorker {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help") | Some("-h") => {
            print_help();
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!(
                "NirmanWorker {}: unexpected argument {other:?}; the launch token is read from standard input.",
                env!("CARGO_PKG_VERSION")
            );
            ExitCode::from(EXIT_LAUNCH_FAILURE)
        }
        None => match run() {
            Ok(code) => ExitCode::from(code),
            Err(error) => {
                eprintln!("NirmanWorker {}: {error}", env!("CARGO_PKG_VERSION"));
                // A bad or missing launch token is a configuration error; a
                // broken connection is a protocol error.
                match error {
                    WorkerIpcError::InvalidLaunchToken(_)
                    | WorkerIpcError::InvalidLaunchNonce(_) => ExitCode::from(EXIT_LAUNCH_FAILURE),
                    _ => ExitCode::from(EXIT_CONNECTION_FAILURE),
                }
            }
        },
    }
}

fn print_help() {
    println!("NirmanWorker — Nirman isolated reasoning process");
    println!("usage: NirmanWorker");
    println!("The one-time launch token is written to standard input by NirmanSupervisor.exe.");
    println!("A worker is spawned by the supervisor; it is never started by hand.");
}

/// Run the connection until the supervisor ends it.
fn run() -> Result<u8, WorkerIpcError> {
    let token = read_launch_token()?;
    let pipe_path = token.normalized_pipe_path()?;
    #[cfg(windows)]
    {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(WorkerIpcError::Io)?;
        runtime.block_on(run_connection(token, pipe_path))
    }
    #[cfg(not(windows))]
    {
        let _ = (token, pipe_path);
        Err(WorkerIpcError::Io(io::Error::new(
            io::ErrorKind::Unsupported,
            "WorkerConnection named pipes require Windows",
        )))
    }
}

/// Serve the connection on split read and write halves.
///
/// The pipe is opened as an asynchronous tokio handle and split, so a blocked
/// read never holds the write side: heartbeats and control acknowledgements
/// keep flowing while the worker waits for the supervisor.
#[cfg(windows)]
async fn run_connection(token: LaunchToken, pipe_path: String) -> Result<u8, WorkerIpcError> {
    use std::time::Duration;

    let pipe = open_pipe(&pipe_path)?;
    let (mut reader, mut writer) = tokio::io::split(pipe);

    write_worker_message(&mut writer, &WorkerMessage::hello(&token)?).await?;
    let welcome = read_supervisor_message(&mut reader)
        .await?
        .ok_or(WorkerIpcError::ConnectionClosed)?;
    if welcome.kind != SupervisorToWorkerKind::Welcome {
        return Err(WorkerIpcError::ProtocolViolation(format!(
            "expected WELCOME, received {}",
            welcome.kind.as_str()
        )));
    }

    let mut heartbeat = tokio::time::interval(Duration::from_millis(HEARTBEAT_INTERVAL_MS));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The first tick resolves immediately; consume it so the first heartbeat is
    // one full interval after WELCOME.
    heartbeat.tick().await;
    let mut state = execution::LoopState::new(&token.lease_id, &token.attempt_id);
    serve(&mut reader, &mut writer, &mut state, &mut heartbeat).await
}

/// Serve the connection until the supervisor ends it.
///
/// The read and write halves are split, so a blocked read never holds the
/// write side: heartbeats and control acknowledgements keep flowing while the
/// worker waits for the supervisor, and they keep flowing while it is paused.
/// The heartbeat interval is a parameter so the loop can be tested without
/// waiting the production interval.
#[cfg(windows)]
async fn serve<R, W>(
    reader: &mut R,
    writer: &mut W,
    state: &mut execution::LoopState,
    heartbeat: &mut tokio::time::Interval,
) -> Result<u8, WorkerIpcError>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    loop {
        tokio::select! {
            message = read_supervisor_message(reader) => {
                let message = message?.ok_or(WorkerIpcError::ConnectionClosed)?;
                for outbound in state.receive(message)? {
                    write_worker_message(writer, &outbound).await?;
                }
                if let Some(exit_code) = state.exit_code() {
                    return Ok(exit_code);
                }
            }
            _ = heartbeat.tick() => {
                write_worker_message(writer, &state.heartbeat()).await?;
            }
        }
    }
}

/// Read the one-time launch token from the first line of standard input.
fn read_launch_token() -> Result<LaunchToken, WorkerIpcError> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    if line.trim().is_empty() {
        return Err(WorkerIpcError::InvalidLaunchToken(
            "no launch token on standard input".to_owned(),
        ));
    }
    LaunchToken::parse(&line)
}

/// Write one framed worker message on the asynchronous write half.
#[cfg(windows)]
async fn write_worker_message<W>(
    writer: &mut W,
    message: &WorkerMessage,
) -> Result<(), WorkerIpcError>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::AsyncWriteExt;

    let frame = message.to_frame()?;
    writer.write_all(&frame.encode()).await?;
    writer.flush().await?;
    Ok(())
}

/// The payload length a frame header declares, validated against the protocol
/// maximum before any payload buffer is allocated (TA §57.11).
///
/// An oversized declaration is a protocol violation: the connection must close
/// rather than reserve memory for a payload the protocol cannot carry.
fn declared_payload_length(header: &[u8; FRAME_HEADER_LEN]) -> Result<usize, WorkerIpcError> {
    let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
    if length > MAX_FRAME_SIZE {
        return Err(WorkerIpcError::FrameTooLarge {
            length,
            max: MAX_FRAME_SIZE,
        });
    }
    Ok(length)
}

/// Fill `buffer` from `reader`, returning how many bytes arrived before the
/// stream ended.
///
/// Unlike `read_exact`, the caller can tell a clean end of stream (zero bytes
/// at a frame boundary) from a truncated frame (a partial buffer).
#[cfg(windows)]
async fn read_up_to<R>(reader: &mut R, buffer: &mut [u8]) -> Result<usize, WorkerIpcError>
where
    R: tokio::io::AsyncRead + Unpin,
{
    use tokio::io::AsyncReadExt;

    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]).await {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(WorkerIpcError::Io(error)),
        }
    }
    Ok(filled)
}

/// Read one supervisor frame, or `None` at a clean end of stream.
///
/// A frame that ends partway through its header or payload is a typed
/// [`WorkerIpcError::TruncatedFrame`], never a clean close, and a declared
/// length above [`MAX_FRAME_SIZE`] is rejected before the payload is allocated
/// or read.
#[cfg(windows)]
async fn read_supervisor_message<R>(
    reader: &mut R,
) -> Result<Option<SupervisorMessage>, WorkerIpcError>
where
    R: tokio::io::AsyncRead + Unpin,
{
    read_frame(reader)
        .await?
        .map(SupervisorMessage::from_frame)
        .transpose()
}

/// Read one complete frame, or `None` at a clean end of stream.
///
/// A frame that ends partway through its header or payload is a typed
/// [`WorkerIpcError::TruncatedFrame`], never a clean close, and a declared
/// length above [`MAX_FRAME_SIZE`] is rejected before the payload is allocated
/// or read.
#[cfg(windows)]
async fn read_frame<R>(reader: &mut R) -> Result<Option<Frame>, WorkerIpcError>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut header = [0u8; FRAME_HEADER_LEN];
    let read = read_up_to(reader, &mut header).await?;
    if read == 0 {
        return Ok(None);
    }
    if read < FRAME_HEADER_LEN {
        return Err(WorkerIpcError::TruncatedFrame {
            expected: FRAME_HEADER_LEN,
            available: read,
        });
    }

    let length = declared_payload_length(&header)?;
    let mut bytes = header.to_vec();
    bytes.resize(FRAME_HEADER_LEN + length, 0);
    let read = read_up_to(reader, &mut bytes[FRAME_HEADER_LEN..]).await?;
    if read < length {
        return Err(WorkerIpcError::TruncatedFrame {
            expected: FRAME_HEADER_LEN + length,
            available: FRAME_HEADER_LEN + read,
        });
    }
    Frame::decode_exact(&bytes).map(Some)
}

/// Open the per-lease named pipe as an asynchronous tokio client.
#[cfg(windows)]
fn open_pipe(path: &str) -> io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new().open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_is_acknowledged_not_terminal() {
        assert_eq!(
            classify(SupervisorToWorkerKind::Cancel),
            SupervisorAction::AcknowledgeCancel
        );
    }

    #[test]
    fn close_ends_orderly_and_fence_replace_end_fenced() {
        assert_eq!(
            classify(SupervisorToWorkerKind::Close),
            SupervisorAction::Stop {
                reason: "CLOSE",
                exit_code: 0
            }
        );
        assert_eq!(
            classify(SupervisorToWorkerKind::Fence),
            SupervisorAction::Stop {
                reason: "FENCE",
                exit_code: 4
            }
        );
        assert_eq!(
            classify(SupervisorToWorkerKind::Replace),
            SupervisorAction::Stop {
                reason: "REPLACE",
                exit_code: 4
            }
        );
    }

    #[test]
    fn every_other_kind_keeps_the_connection() {
        for kind in SupervisorToWorkerKind::ALL {
            if matches!(
                kind,
                SupervisorToWorkerKind::Cancel
                    | SupervisorToWorkerKind::Close
                    | SupervisorToWorkerKind::Fence
                    | SupervisorToWorkerKind::Replace
            ) {
                continue;
            }
            assert_eq!(classify(kind), SupervisorAction::Continue, "{kind:?}");
        }
    }

    #[test]
    fn declared_payload_length_enforces_the_frame_maximum() {
        let header = |length: u32| {
            let mut header = [0u8; FRAME_HEADER_LEN];
            header[..4].copy_from_slice(&length.to_be_bytes());
            header[4] = 0x01;
            header
        };
        assert_eq!(
            declared_payload_length(&header(MAX_FRAME_SIZE as u32)).expect("max"),
            MAX_FRAME_SIZE
        );
        assert!(matches!(
            declared_payload_length(&header(MAX_FRAME_SIZE as u32 + 1)),
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));
        assert!(matches!(
            declared_payload_length(&header(u32::MAX)),
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn an_oversized_declared_length_is_rejected_before_the_payload() {
        use tokio::io::AsyncWriteExt;

        // Only a header is written. If the reader reserved or waited for the
        // declared 4 GiB payload this would hang or abort instead of returning.
        let (mut writer, mut reader) = tokio::io::duplex(FRAME_HEADER_LEN);
        let mut header = u32::MAX.to_be_bytes().to_vec();
        header.push(0x01);
        writer.write_all(&header).await.expect("write header");
        assert!(matches!(
            read_supervisor_message(&mut reader).await,
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_partial_header_is_a_truncation_not_a_clean_close() {
        use tokio::io::AsyncWriteExt;

        let (mut writer, mut reader) = tokio::io::duplex(16);
        writer.write_all(&[0, 0, 0]).await.expect("write");
        writer.shutdown().await.expect("shutdown");
        assert!(matches!(
            read_supervisor_message(&mut reader).await,
            Err(WorkerIpcError::TruncatedFrame { expected, available })
                if expected == FRAME_HEADER_LEN && available == 3
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_partial_payload_is_a_truncation_not_a_message() {
        use tokio::io::AsyncWriteExt;

        let (mut writer, mut reader) = tokio::io::duplex(64);
        let encoded = SupervisorMessage::new(SupervisorToWorkerKind::Close)
            .to_frame()
            .expect("frame")
            .encode();
        writer
            .write_all(&encoded[..encoded.len() - 1])
            .await
            .expect("write");
        writer.shutdown().await.expect("shutdown");
        assert!(matches!(
            read_supervisor_message(&mut reader).await,
            Err(WorkerIpcError::TruncatedFrame { .. })
        ));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_clean_close_between_frames_is_none() {
        let (writer, mut reader) = tokio::io::duplex(16);
        drop(writer);
        assert!(
            read_supervisor_message(&mut reader)
                .await
                .expect("clean eof")
                .is_none()
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_complete_frame_round_trips() {
        use tokio::io::AsyncWriteExt;

        let (mut writer, mut reader) = tokio::io::duplex(64);
        let message = SupervisorMessage::new(SupervisorToWorkerKind::Close);
        writer
            .write_all(&message.to_frame().expect("frame").encode())
            .await
            .expect("write");
        let read = read_supervisor_message(&mut reader)
            .await
            .expect("read")
            .expect("frame");
        assert_eq!(read, message);
    }

    #[test]
    fn pause_resume_plan_supersession_reconcile_and_recover_continue() {
        for kind in [
            SupervisorToWorkerKind::Pause,
            SupervisorToWorkerKind::Resume,
            SupervisorToWorkerKind::PlanSuperseded,
            SupervisorToWorkerKind::Reconcile,
            SupervisorToWorkerKind::Recover,
        ] {
            assert_eq!(classify(kind), SupervisorAction::Continue, "{kind:?}");
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn heartbeats_and_control_keep_flowing_while_paused() {
        use std::time::Duration;

        use nirman_worker_ipc::WorkerToSupervisorKind;

        async fn send(peer: &mut tokio::io::DuplexStream, message: SupervisorMessage) {
            use tokio::io::AsyncWriteExt;

            let frame = message.to_frame().expect("frame");
            peer.write_all(&frame.encode()).await.expect("write");
        }

        async fn next(peer: &mut tokio::io::DuplexStream) -> WorkerMessage {
            let frame = read_frame(peer).await.expect("read").expect("frame");
            WorkerMessage::from_frame(frame).expect("worker message")
        }

        let (mut peer, worker) = tokio::io::duplex(64 * 1024);
        let (mut reader, mut writer) = tokio::io::split(worker);
        let mut heartbeat = tokio::time::interval(Duration::from_millis(5));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // The first tick is immediate; consume it like the production loop does.
        heartbeat.tick().await;
        let mut state = execution::LoopState::new("lease-1", "attempt-1");

        let scenario = async {
            send(
                &mut peer,
                SupervisorMessage::new(SupervisorToWorkerKind::Pause),
            )
            .await;

            // Heartbeats are liveness signals: they continue during a pause.
            let mut heartbeat_seen = false;
            for _ in 0..32 {
                let message = tokio::time::timeout(Duration::from_secs(5), next(&mut peer))
                    .await
                    .expect("a frame arrives");
                if message.kind == WorkerToSupervisorKind::Heartbeat {
                    heartbeat_seen = true;
                    break;
                }
            }
            assert!(
                heartbeat_seen,
                "a heartbeat must cross the connection while paused"
            );

            // Control messages are still served while paused.
            send(
                &mut peer,
                SupervisorMessage::with_payload(
                    SupervisorToWorkerKind::Cancel,
                    &serde_json::json!({ "correlationId": "corr-1" }),
                )
                .expect("cancel"),
            )
            .await;
            let mut ack = None;
            for _ in 0..32 {
                let message = tokio::time::timeout(Duration::from_secs(5), next(&mut peer))
                    .await
                    .expect("a frame arrives");
                if message.kind == WorkerToSupervisorKind::CancelAck {
                    ack = Some(message);
                    break;
                }
            }
            assert_eq!(ack.expect("cancel ack").payload["correlationId"], "corr-1");

            // CLOSE ends the connection cleanly.
            send(
                &mut peer,
                SupervisorMessage::new(SupervisorToWorkerKind::Close),
            )
            .await;
            let mut exit = None;
            for _ in 0..32 {
                let message = tokio::time::timeout(Duration::from_secs(5), next(&mut peer))
                    .await
                    .expect("a frame arrives");
                if message.kind == WorkerToSupervisorKind::Exit {
                    exit = Some(message);
                    break;
                }
            }
            let exit = exit.expect("exit");
            assert_eq!(exit.payload["reason"], "CLOSE");
            assert_eq!(exit.payload["exitCode"], 0);
        };

        let served = serve(&mut reader, &mut writer, &mut state, &mut heartbeat);
        let (result, ()) = tokio::join!(served, scenario);
        assert_eq!(result.expect("serve"), EXIT_OK);
    }
}

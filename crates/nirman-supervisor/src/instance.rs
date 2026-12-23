//! The supervisor's per-user discovery record and singleton lifecycle
//! (TA §57.3, §57.4; milestones M25 and M34).
//!
//! One user + one installation has exactly one authoritative supervisor
//! (TA §57.4). The singleton is the named pipe itself: the first instance
//! creates it with `first_pipe_instance`, and any later instance fails to
//! create it and exits *before* it opens the ledger, acquires a lease, or
//! writes anything. The discovery record is the only thing `Nirman.exe` reads
//! to find the pipe, so it is published only after the singleton is held and
//! removed only by the instance that owns it.
//!
//! This module owns the record's durable lifecycle. It carries no authority:
//! the record names a pipe, and the pipe's DACL and handshake are what admit a
//! client.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// The per-user discovery record `Nirman.exe` reads to find the pipe.
///
/// This is a local runtime file, not a ledger schema: TA §57.3 requires the
/// name to be discovered here instead of being a fixed literal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryRecord {
    /// The pipe name, relative to `\\.\pipe\`.
    pub pipe_name: String,
    /// Identity of the supervisor instance that published the record.
    pub supervisor_instance_id: String,
    /// The per-installation identity the name was derived from.
    pub installation_id: String,
    /// The protocol version the supervisor speaks.
    pub protocol_version: u32,
    /// When the record was written.
    pub written_at: String,
}

impl DiscoveryRecord {
    /// Whether `instance_id` is the instance that published this record.
    ///
    /// Only the owner may remove its record: a supervisor that lost the
    /// singleton race must never delete the running instance's record.
    pub fn is_owned_by(&self, instance_id: &str) -> bool {
        self.supervisor_instance_id == instance_id
    }
}

/// Read a discovery record from `path`.
pub fn read_record(path: &Path) -> std::io::Result<DiscoveryRecord> {
    let body = std::fs::read(path)?;
    serde_json::from_slice(&body).map_err(std::io::Error::other)
}

/// Publish `record` at `path` atomically.
///
/// The record is written to a temporary sibling and renamed over the old one,
/// so a reader never observes a half-written record.
pub fn publish_record(path: &Path, record: &DiscoveryRecord) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_vec_pretty(record).map_err(std::io::Error::other)?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, body)?;
    let _ = std::fs::remove_file(path);
    std::fs::rename(&temporary, path)
}

/// Remove the record at `path` when `instance_id` published it.
///
/// Returns whether a record was removed. A record owned by another instance,
/// or no record at all, is left untouched: a second supervisor that exited
/// during startup must not erase the singleton's discovery record.
pub fn clear_record_if_owned(path: &Path, instance_id: &str) -> std::io::Result<bool> {
    let record = match read_record(path) {
        Ok(record) => record,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !record.is_owned_by(instance_id) {
        return Ok(false);
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nirman-instance-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn sample(instance_id: &str) -> DiscoveryRecord {
        DiscoveryRecord {
            pipe_name: "nirman-supervisor-test".to_owned(),
            supervisor_instance_id: instance_id.to_owned(),
            installation_id: "install-a".to_owned(),
            protocol_version: 1,
            written_at: "1970-01-01T00:00:00.000Z".to_owned(),
        }
    }

    #[test]
    fn the_record_round_trips_through_the_published_file() {
        let dir = temp_dir("round-trip");
        let path = dir.join("supervisor-discovery.json");
        let record = sample("supervisor-1");
        publish_record(&path, &record).expect("published");
        assert_eq!(read_record(&path).expect("read"), record);
        // Publishing again replaces it atomically.
        let second = sample("supervisor-2");
        publish_record(&path, &second).expect("republished");
        assert_eq!(read_record(&path).expect("read"), second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_owning_instance_removes_the_record() {
        let dir = temp_dir("ownership");
        let path = dir.join("supervisor-discovery.json");
        publish_record(&path, &sample("supervisor-1")).expect("published");

        // A different instance leaves the record in place.
        assert!(!clear_record_if_owned(&path, "supervisor-2").expect("clear"));
        assert_eq!(read_record(&path).expect("read"), sample("supervisor-1"));

        // The owner removes it, and a second removal is a no-op.
        assert!(clear_record_if_owned(&path, "supervisor-1").expect("clear"));
        assert!(!path.exists());
        assert!(!clear_record_if_owned(&path, "supervisor-1").expect("clear"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ownership_is_exact() {
        let record = sample("supervisor-1");
        assert!(record.is_owned_by("supervisor-1"));
        assert!(!record.is_owned_by("supervisor-10"));
        assert!(!record.is_owned_by(""));
    }
}

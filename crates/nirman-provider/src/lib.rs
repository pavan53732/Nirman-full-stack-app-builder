//! `nirman-provider` — `ModelGateway` (TA §48), `ProviderAdapter`
//! implementations (§57.8.1), provider bridge lifecycle and failure behaviour
//! (§48.1, §48.3), and `UsageRecord` telemetry (§36.4).
//!
//! M3 scope: `ProviderProfile`, a credential reference resolved through the
//! operating-system keychain, one authenticated request with a correlation id,
//! normalization across the three protocol families, deterministic timeout and
//! cancellation, typed basic failures, durable attempt, effect, and usage
//! records. Streaming, capability routing, continuation, and fallback belong to
//! M22.

/// The name of this crate, for structured logging.
pub const CRATE: &str = "nirman-provider";

pub mod attempt;
pub mod client;
pub mod continuation;
pub mod credential;
pub mod normalize;
pub mod provenance;
pub mod recovery;
pub mod request;
pub mod routing;
pub mod stream;

pub use attempt::{AttemptState, ProviderRequestAttempt, RetryReason};
pub use client::{ExecutionOutcome, ProviderError, ProviderRuntime, StreamingOutcome};
pub use credential::{
    CredentialError, CredentialStore, MemoryCredentialStore, OsCredentialStore, Secret,
};
pub use normalize::parse_success;
pub use provenance::{
    ProvenanceGapReport, ProvenanceLineage, ProvenanceLineageGap, ProvenanceProjection,
};
pub use request::ModelRequest;

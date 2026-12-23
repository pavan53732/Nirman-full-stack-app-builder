//! IDLE and LOST detection for one emulator preview session (TA §10.7).
//!
//! The transport delivers a frame only when the display changes. A gap longer
//! than `stale_after_ms` therefore means one of two things:
//!
//! - the device is healthy and simply has nothing new to paint: the session is
//!   [`SessionLiveness::Idle`], the last frame stays painted, and no durable
//!   event is emitted;
//! - the heartbeat also failed, or the emulator disconnected or was fenced:
//!   the session is [`SessionLiveness::Lost`], and the supervisor emits one
//!   durable `STREAM_GAP` so the reducer projects `STALE_STREAM` and
//!   invalidates device-bound preview state and evidence references.
//!
//! This monitor only observes transport liveness. It never mutates a preview
//! projection; the reducer applies the durable event that follows a
//! [`LivenessTransition::BecameLost`].

use crate::frame::FrameStamp;

/// Liveness of one emulator preview session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionLiveness {
    /// No stamped frame has arrived yet.
    #[default]
    Starting,
    /// A frame arrived within the idle threshold.
    Live,
    /// No frame within the threshold, but the heartbeat is healthy.
    Idle,
    /// The transport is disconnected, fenced, or heartbeating falsely.
    Lost,
}

/// A liveness change observed by [`SessionMonitor::tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivenessTransition {
    /// Liveness did not change.
    Unchanged(SessionLiveness),
    /// A frame arrived and the session is live again.
    BecameLive,
    /// The session went idle; the last frame stays painted and no event is
    /// emitted.
    BecameIdle,
    /// The session was lost; the supervisor must emit one durable
    /// `STREAM_GAP`.
    BecameLost,
}

/// Tracks frame recency and heartbeat health for one preview session.
#[derive(Debug, Clone)]
pub struct SessionMonitor {
    stale_after_ms: u64,
    last_frame_monotonic_ms: Option<u64>,
    heartbeat_ok: bool,
    state: SessionLiveness,
}

impl SessionMonitor {
    /// Create a monitor with the transport's idle threshold in milliseconds
    /// (TA §10.7 default: 2000).
    #[must_use]
    pub fn new(stale_after_ms: u64) -> Self {
        Self {
            stale_after_ms,
            last_frame_monotonic_ms: None,
            heartbeat_ok: true,
            state: SessionLiveness::Starting,
        }
    }

    /// The idle threshold in milliseconds.
    #[must_use]
    pub fn stale_after_ms(&self) -> u64 {
        self.stale_after_ms
    }

    /// The current liveness state.
    #[must_use]
    pub fn state(&self) -> SessionLiveness {
        self.state
    }

    /// The monotonic timestamp of the most recent accepted frame.
    #[must_use]
    pub fn last_frame_monotonic_ms(&self) -> Option<u64> {
        self.last_frame_monotonic_ms
    }

    /// Record a delivered frame.
    pub fn on_frame(&mut self, stamp: &FrameStamp) -> LivenessTransition {
        self.last_frame_monotonic_ms = Some(stamp.monotonic_timestamp);
        self.heartbeat_ok = true;
        self.transition_to(SessionLiveness::Live)
    }

    /// Record a heartbeat result at monotonic time `now_ms`.
    ///
    /// A healthy heartbeat past the threshold is `IDLE`; a failed heartbeat is
    /// `LOST`. A failed heartbeat is `LOST` even before the first frame arrives:
    /// with no frame there is no evidence that the transport is alive.
    pub fn tick(&mut self, now_ms: u64, heartbeat_ok: bool) -> LivenessTransition {
        self.heartbeat_ok = heartbeat_ok;
        let Some(last_frame) = self.last_frame_monotonic_ms else {
            if heartbeat_ok {
                return LivenessTransition::Unchanged(self.state);
            }
            return self.transition_to(SessionLiveness::Lost);
        };
        let elapsed = now_ms.saturating_sub(last_frame);
        if elapsed <= self.stale_after_ms {
            return self.transition_to(SessionLiveness::Live);
        }
        if self.heartbeat_ok {
            self.transition_to(SessionLiveness::Idle)
        } else {
            self.transition_to(SessionLiveness::Lost)
        }
    }

    /// Mark the transport disconnected or fenced.
    pub fn disconnect(&mut self) -> LivenessTransition {
        self.transition_to(SessionLiveness::Lost)
    }

    fn transition_to(&mut self, next: SessionLiveness) -> LivenessTransition {
        if self.state == next {
            return LivenessTransition::Unchanged(next);
        }
        self.state = next;
        match next {
            SessionLiveness::Live => LivenessTransition::BecameLive,
            SessionLiveness::Idle => LivenessTransition::BecameIdle,
            SessionLiveness::Lost => LivenessTransition::BecameLost,
            SessionLiveness::Starting => LivenessTransition::Unchanged(next),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LivenessTransition, SessionLiveness, SessionMonitor};
    use crate::frame::FrameStamp;

    fn stamp(at_ms: u64) -> FrameStamp {
        FrameStamp {
            monotonic_timestamp: at_ms,
            ..FrameStamp::default()
        }
    }

    #[test]
    fn starts_starting_until_a_frame_arrives() {
        let mut monitor = SessionMonitor::new(2000);
        assert_eq!(monitor.state(), SessionLiveness::Starting);
        assert_eq!(
            monitor.tick(10_000, true),
            LivenessTransition::Unchanged(SessionLiveness::Starting)
        );
        assert_eq!(
            monitor.on_frame(&stamp(1_000)),
            LivenessTransition::BecameLive
        );
        assert_eq!(monitor.state(), SessionLiveness::Live);
    }

    #[test]
    fn failed_heartbeat_before_the_first_frame_is_lost() {
        let mut monitor = SessionMonitor::new(2000);
        assert_eq!(monitor.state(), SessionLiveness::Starting);
        assert_eq!(monitor.tick(10_000, false), LivenessTransition::BecameLost);
        assert_eq!(monitor.state(), SessionLiveness::Lost);
        // A later healthy heartbeat does not resurrect the session: only a
        // delivered frame can.
        assert_eq!(
            monitor.tick(10_001, true),
            LivenessTransition::Unchanged(SessionLiveness::Lost)
        );
        assert_eq!(
            monitor.on_frame(&stamp(10_002)),
            LivenessTransition::BecameLive
        );
    }

    #[test]
    fn healthy_gap_is_idle_without_an_event() {
        let mut monitor = SessionMonitor::new(2000);
        monitor.on_frame(&stamp(1_000));
        assert_eq!(
            monitor.tick(2_500, true),
            LivenessTransition::Unchanged(SessionLiveness::Live)
        );
        assert_eq!(monitor.tick(3_001, true), LivenessTransition::BecameIdle);
        assert_eq!(monitor.state(), SessionLiveness::Idle);
        // Idle is stable until something changes.
        assert_eq!(
            monitor.tick(9_000, true),
            LivenessTransition::Unchanged(SessionLiveness::Idle)
        );
    }

    #[test]
    fn failed_heartbeat_past_the_threshold_is_lost() {
        let mut monitor = SessionMonitor::new(2000);
        monitor.on_frame(&stamp(1_000));
        assert_eq!(monitor.tick(3_001, false), LivenessTransition::BecameLost);
        assert_eq!(monitor.state(), SessionLiveness::Lost);
    }

    #[test]
    fn idle_recovers_on_the_next_frame_but_lost_needs_one_too() {
        let mut monitor = SessionMonitor::new(1000);
        monitor.on_frame(&stamp(100));
        monitor.tick(1_500, true);
        assert_eq!(monitor.state(), SessionLiveness::Idle);
        assert_eq!(
            monitor.on_frame(&stamp(1_600)),
            LivenessTransition::BecameLive
        );

        monitor.tick(3_000, false);
        assert_eq!(monitor.state(), SessionLiveness::Lost);
        assert_eq!(
            monitor.on_frame(&stamp(3_100)),
            LivenessTransition::BecameLive
        );
    }

    #[test]
    fn disconnect_is_lost_immediately() {
        let mut monitor = SessionMonitor::new(2000);
        monitor.on_frame(&stamp(10));
        assert_eq!(monitor.disconnect(), LivenessTransition::BecameLost);
        assert_eq!(
            monitor.disconnect(),
            LivenessTransition::Unchanged(SessionLiveness::Lost)
        );
    }
}

//! Byte-accounted lane queues with high-water/low-water backpressure
//! (TA §57.11).
//!
//! The control lane is reserved capacity: it has its own bounded queue and is
//! never dropped. The bulk lane is bounded by queued bytes. Backpressure
//! engages when the bulk queue reaches the 64 MiB high-water mark and is
//! released only when it drains to the 16 MiB low-water mark, so a producer
//! paused at the mark is not restarted by a small drain (hysteresis).

use std::collections::VecDeque;

use crate::error::WorkerIpcError;
use crate::frame::{Channel, Frame};

/// The bulk-lane high-water mark: 64 MiB (TA §57.11).
pub const BULK_HIGH_WATER_BYTES: usize = 64 * 1024 * 1024;

/// The bulk-lane low-water mark: 16 MiB (TA §57.11).
pub const BULK_LOW_WATER_BYTES: usize = 16 * 1024 * 1024;

/// The reserved control lane's message capacity (TA §57.11).
///
/// The control lane is bounded for memory safety but is never shared with the
/// bulk lane, so bulk saturation cannot starve a control message.
pub const CONTROL_LANE_CAPACITY: usize = 64;

/// Whether the bulk lane is applying backpressure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LanePressure {
    /// Queued bulk bytes are below the high-water mark.
    #[default]
    Normal,
    /// Queued bulk bytes reached the high-water mark and have not yet drained
    /// to the low-water mark.
    Backpressured,
}

impl LanePressure {
    /// Whether the bulk lane is currently applying backpressure.
    pub fn is_backpressured(self) -> bool {
        self == Self::Backpressured
    }

    /// The canonical name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Backpressured => "BACKPRESSURED",
        }
    }
}

/// The outcome of pushing one frame into a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanePush {
    /// The frame was queued on this lane.
    Queued(Channel),
    /// The bulk lane was under backpressure and the frame was dropped.
    Dropped(Channel),
}

impl LanePush {
    /// The lane the frame was offered to.
    pub fn channel(self) -> Channel {
        match self {
            Self::Queued(channel) | Self::Dropped(channel) => channel,
        }
    }

    /// Whether the frame was queued rather than dropped.
    pub fn is_queued(self) -> bool {
        matches!(self, Self::Queued(_))
    }
}

/// The bounded pending-frame queues, one per lane, with byte accounting.
///
/// The control lane is reserved capacity, not merely priority: it has its own
/// capacity and never silently drops a control frame (TA §57.11). The bulk lane
/// is measured in queued payload bytes; under backpressure it drops the newest
/// bulk frame and counts both the message and its bytes. Draining yields the
/// control lane first.
#[derive(Debug, Clone)]
pub struct LaneQueues {
    control: VecDeque<Frame>,
    bulk: VecDeque<Frame>,
    bulk_bytes: usize,
    high_water_bytes: usize,
    low_water_bytes: usize,
    control_capacity: usize,
    dropped_bulk_messages: u64,
    dropped_bulk_bytes: u64,
    pressure: LanePressure,
}

impl LaneQueues {
    /// Build queues with the TA §57.11 marks: 64 MiB high-water, 16 MiB
    /// low-water, and 64 reserved control messages.
    pub fn new() -> Self {
        Self::from_limits(
            BULK_HIGH_WATER_BYTES,
            BULK_LOW_WATER_BYTES,
            CONTROL_LANE_CAPACITY,
        )
    }

    /// Build queues with explicit limits, for tests and tunable deployments.
    ///
    /// The low-water mark must be strictly below the high-water mark, and both
    /// the high-water mark and the control capacity must be non-zero.
    pub fn with_limits(
        high_water_bytes: usize,
        low_water_bytes: usize,
        control_capacity: usize,
    ) -> Result<Self, WorkerIpcError> {
        if high_water_bytes == 0 || control_capacity == 0 || low_water_bytes >= high_water_bytes {
            return Err(WorkerIpcError::InvalidLaneLimits {
                high_water_bytes,
                low_water_bytes,
            });
        }
        Ok(Self::from_limits(
            high_water_bytes,
            low_water_bytes,
            control_capacity,
        ))
    }

    fn from_limits(
        high_water_bytes: usize,
        low_water_bytes: usize,
        control_capacity: usize,
    ) -> Self {
        Self {
            control: VecDeque::new(),
            bulk: VecDeque::new(),
            bulk_bytes: 0,
            high_water_bytes,
            low_water_bytes,
            control_capacity,
            dropped_bulk_messages: 0,
            dropped_bulk_bytes: 0,
            pressure: LanePressure::Normal,
        }
    }

    /// The configured bulk high-water mark in bytes.
    pub fn high_water_bytes(&self) -> usize {
        self.high_water_bytes
    }

    /// The configured bulk low-water mark in bytes.
    pub fn low_water_bytes(&self) -> usize {
        self.low_water_bytes
    }

    /// The configured control lane capacity in messages.
    pub fn control_capacity(&self) -> usize {
        self.control_capacity
    }

    /// The bytes currently queued on the bulk lane.
    pub fn bulk_bytes(&self) -> usize {
        self.bulk_bytes
    }

    /// The current bulk-lane pressure.
    pub fn pressure(&self) -> LanePressure {
        self.pressure
    }

    /// Whether the bulk lane is applying backpressure.
    pub fn is_backpressured(&self) -> bool {
        self.pressure.is_backpressured()
    }

    /// The number of bulk messages dropped under backpressure.
    pub fn dropped_bulk_messages(&self) -> u64 {
        self.dropped_bulk_messages
    }

    /// The number of bulk payload bytes dropped under backpressure.
    pub fn dropped_bulk_bytes(&self) -> u64 {
        self.dropped_bulk_bytes
    }

    /// The number of queued frames on one lane.
    pub fn len(&self, channel: Channel) -> usize {
        match channel {
            Channel::Control => self.control.len(),
            Channel::Bulk => self.bulk.len(),
        }
    }

    /// Whether both lanes are empty.
    pub fn is_empty(&self) -> bool {
        self.control.is_empty() && self.bulk.is_empty()
    }

    /// The total number of queued frames.
    pub fn total(&self) -> usize {
        self.control.len() + self.bulk.len()
    }

    /// Queue one frame on its lane.
    ///
    /// A control frame is refused with
    /// [`WorkerIpcError::ControlLaneSaturated`] when the reserved lane is full;
    /// it is never dropped silently. A bulk frame is dropped while the bulk lane
    /// is backpressured, and the drop is counted.
    pub fn push(&mut self, frame: Frame) -> Result<LanePush, WorkerIpcError> {
        match frame.channel() {
            Channel::Control => {
                if self.control.len() >= self.control_capacity {
                    return Err(WorkerIpcError::ControlLaneSaturated {
                        capacity: self.control_capacity,
                    });
                }
                self.control.push_back(frame);
                Ok(LanePush::Queued(Channel::Control))
            }
            Channel::Bulk => {
                if self.pressure.is_backpressured() {
                    self.dropped_bulk_messages += 1;
                    self.dropped_bulk_bytes += frame.payload().len() as u64;
                    return Ok(LanePush::Dropped(Channel::Bulk));
                }
                self.bulk_bytes += frame.payload().len();
                self.bulk.push_back(frame);
                if self.bulk_bytes >= self.high_water_bytes {
                    self.pressure = LanePressure::Backpressured;
                }
                Ok(LanePush::Queued(Channel::Bulk))
            }
        }
    }

    /// Pop the next frame, control lane first.
    pub fn pop(&mut self) -> Option<Frame> {
        self.control.pop_front().or_else(|| self.pop_bulk())
    }

    /// Pop the next control frame.
    pub fn pop_control(&mut self) -> Option<Frame> {
        self.control.pop_front()
    }

    /// Pop the next bulk frame, updating byte accounting and pressure.
    ///
    /// Backpressure is released only when the remaining queued bytes are at or
    /// below the low-water mark.
    pub fn pop_bulk(&mut self) -> Option<Frame> {
        let frame = self.bulk.pop_front()?;
        self.bulk_bytes = self.bulk_bytes.saturating_sub(frame.payload().len());
        if self.pressure.is_backpressured() && self.bulk_bytes <= self.low_water_bytes {
            self.pressure = LanePressure::Normal;
        }
        Some(frame)
    }

    /// Discard every queued frame and reset byte accounting and pressure.
    ///
    /// The cumulative drop counters are telemetry and are retained.
    pub fn clear(&mut self) {
        self.control.clear();
        self.bulk.clear();
        self.bulk_bytes = 0;
        self.pressure = LanePressure::Normal;
    }
}

impl Default for LaneQueues {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(channel: Channel, len: usize) -> Frame {
        Frame::new(channel, vec![0u8; len]).expect("frame")
    }

    fn queues() -> LaneQueues {
        LaneQueues::with_limits(100, 25, 4).expect("limits")
    }

    #[test]
    fn defaults_are_the_ta_marks() {
        let lanes = LaneQueues::new();
        assert_eq!(lanes.high_water_bytes(), 64 * 1024 * 1024);
        assert_eq!(lanes.low_water_bytes(), 16 * 1024 * 1024);
        assert_eq!(lanes.control_capacity(), 64);
        assert_eq!(lanes.pressure(), LanePressure::Normal);
        assert_eq!(lanes.bulk_bytes(), 0);
        assert!(lanes.is_empty());
    }

    #[test]
    fn byte_accounting_tracks_push_and_pop() {
        let mut lanes = queues();
        assert!(matches!(
            lanes.push(frame(Channel::Bulk, 60)),
            Ok(LanePush::Queued(Channel::Bulk))
        ));
        assert_eq!(lanes.bulk_bytes(), 60);
        assert_eq!(lanes.pressure(), LanePressure::Normal);

        assert!(matches!(
            lanes.push(frame(Channel::Bulk, 40)),
            Ok(LanePush::Queued(Channel::Bulk))
        ));
        assert_eq!(lanes.bulk_bytes(), 100);
        assert_eq!(lanes.pressure(), LanePressure::Backpressured);

        lanes.pop_bulk().expect("frame");
        assert_eq!(lanes.bulk_bytes(), 40);
        assert_eq!(lanes.pressure(), LanePressure::Backpressured);
        lanes.pop_bulk().expect("frame");
        assert_eq!(lanes.bulk_bytes(), 0);
        assert_eq!(lanes.pressure(), LanePressure::Normal);
        assert!(lanes.pop_bulk().is_none());
    }

    #[test]
    fn backpressure_hysteresis_holds_between_the_marks() {
        let mut lanes = queues();
        lanes.push(frame(Channel::Bulk, 74)).expect("push");
        lanes.push(frame(Channel::Bulk, 26)).expect("push");
        assert!(lanes.is_backpressured());

        // 26 bytes is above the 25-byte low-water mark: still backpressured.
        lanes.pop_bulk().expect("frame");
        assert_eq!(lanes.bulk_bytes(), 26);
        assert!(lanes.is_backpressured());

        // At the low-water mark exactly, pressure is released.
        lanes.pop_bulk().expect("frame");
        assert_eq!(lanes.bulk_bytes(), 0);
        assert!(!lanes.is_backpressured());
    }

    #[test]
    fn pressure_releases_exactly_at_the_low_water_mark() {
        let mut lanes = queues();
        lanes.push(frame(Channel::Bulk, 75)).expect("push");
        lanes.push(frame(Channel::Bulk, 25)).expect("push");
        assert!(lanes.is_backpressured());
        lanes.pop_bulk().expect("frame");
        assert_eq!(lanes.bulk_bytes(), 25);
        assert!(!lanes.is_backpressured());
    }

    #[test]
    fn control_lane_is_reserved_under_bulk_saturation() {
        let mut lanes = queues();
        lanes.push(frame(Channel::Bulk, 100)).expect("push");
        assert!(lanes.is_backpressured());

        assert!(matches!(
            lanes.push(frame(Channel::Control, 8)),
            Ok(LanePush::Queued(Channel::Control))
        ));
        assert_eq!(lanes.len(Channel::Control), 1);
        // Bulk is refused while backpressured; control is untouched.
        assert!(matches!(
            lanes.push(frame(Channel::Bulk, 8)),
            Ok(LanePush::Dropped(Channel::Bulk))
        ));
        assert_eq!(lanes.len(Channel::Control), 1);
        // Draining yields the control lane first.
        assert_eq!(lanes.pop().expect("frame").channel(), Channel::Control);
    }

    #[test]
    fn bulk_drops_are_accounted_by_message_and_byte() {
        let mut lanes = queues();
        lanes.push(frame(Channel::Bulk, 100)).expect("push");
        lanes.push(frame(Channel::Bulk, 7)).expect("push");
        lanes.push(frame(Channel::Bulk, 11)).expect("push");
        assert_eq!(lanes.dropped_bulk_messages(), 2);
        assert_eq!(lanes.dropped_bulk_bytes(), 18);
        assert_eq!(lanes.bulk_bytes(), 100);
        assert_eq!(lanes.len(Channel::Bulk), 1);
    }

    #[test]
    fn control_lane_saturation_is_typed_and_never_silent() {
        let mut lanes = queues();
        for _ in 0..4 {
            lanes.push(frame(Channel::Control, 1)).expect("push");
        }
        assert!(matches!(
            lanes.push(frame(Channel::Control, 1)),
            Err(WorkerIpcError::ControlLaneSaturated { capacity: 4 })
        ));
        assert_eq!(lanes.len(Channel::Control), 4);
        assert_eq!(lanes.dropped_bulk_messages(), 0);
    }

    #[test]
    fn with_limits_rejects_a_low_mark_at_or_above_the_high_mark() {
        assert!(matches!(
            LaneQueues::with_limits(100, 100, 4),
            Err(WorkerIpcError::InvalidLaneLimits { .. })
        ));
        assert!(matches!(
            LaneQueues::with_limits(100, 101, 4),
            Err(WorkerIpcError::InvalidLaneLimits { .. })
        ));
        assert!(matches!(
            LaneQueues::with_limits(0, 0, 4),
            Err(WorkerIpcError::InvalidLaneLimits { .. })
        ));
        assert!(matches!(
            LaneQueues::with_limits(100, 25, 0),
            Err(WorkerIpcError::InvalidLaneLimits { .. })
        ));
    }

    #[test]
    fn clear_resets_bytes_and_pressure_but_keeps_drop_telemetry() {
        let mut lanes = queues();
        lanes.push(frame(Channel::Bulk, 100)).expect("push");
        lanes.push(frame(Channel::Bulk, 5)).expect("push");
        lanes.push(frame(Channel::Control, 5)).expect("push");
        lanes.clear();
        assert!(lanes.is_empty());
        assert_eq!(lanes.bulk_bytes(), 0);
        assert!(!lanes.is_backpressured());
        assert_eq!(lanes.dropped_bulk_messages(), 1);
        assert_eq!(lanes.dropped_bulk_bytes(), 5);
    }

    #[test]
    fn pressure_names_are_canonical() {
        assert_eq!(LanePressure::Normal.as_str(), "NORMAL");
        assert_eq!(LanePressure::Backpressured.as_str(), "BACKPRESSURED");
        assert!(!LanePressure::Normal.is_backpressured());
        assert!(LanePressure::Backpressured.is_backpressured());
        assert_eq!(LanePressure::default(), LanePressure::Normal);
    }
}

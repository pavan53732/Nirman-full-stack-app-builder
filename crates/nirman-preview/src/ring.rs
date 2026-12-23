//! The shared-memory frame ring (TA §10.7).
//!
//! The supervisor writes stamped frames into a bounded per-surface ring and
//! PreviewHost reads them. Backpressure is `DROP_OLDEST`: when the reader has
//! not consumed a slot, the oldest unconsumed frame is overwritten rather than
//! blocking the emulator or growing without bound. This module models the slot
//! bookkeeping and drop accounting with safe, standard-library data structures;
//! it performs no unsafe memory mapping.

use std::collections::VecDeque;

use crate::frame::FrameStamp;

/// The transport kind this ring implements (TA §10.7).
pub const TRANSPORT_KIND: &str = "SHARED_MEMORY_RING";

/// One frame occupying a ring slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingFrame {
    /// The ring slot the frame occupies.
    pub ring_slot: usize,
    /// The stamp of the stored frame.
    pub frame_stamp: FrameStamp,
}

/// Outcome of writing one frame into the ring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingPushResult {
    /// The slot the new frame occupies.
    pub ring_slot: usize,
    /// The sequence of the oldest frame overwritten by this push, if any.
    pub dropped_sequence: Option<u64>,
    /// Total frames dropped since the ring was created.
    pub dropped_frame_count: u64,
}

/// Volatile display message from the transport to the preview surface.
///
/// Canonical field list: `nirman-schemas.md` §2.111 (`FrameNotice`), owned by
/// TA §10.7. A notice is not a durable event: it carries no event sequence, is
/// never appended to the event log, and is never replayed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameNotice {
    /// Identity of this notice.
    pub frame_notice_id: String,
    /// The preview surface the frame is destined for.
    pub preview_surface_id: String,
    /// The ring slot holding the frame.
    pub ring_slot: usize,
    /// The stamp of the frame.
    pub frame_stamp: FrameStamp,
    /// Frames dropped by the transport at the time of the notice.
    pub dropped_frame_count: u64,
}

impl FrameNotice {
    /// Build the volatile notice for a consumed ring frame.
    #[must_use]
    pub fn for_ring_frame(
        frame_notice_id: impl Into<String>,
        preview_surface_id: impl Into<String>,
        frame: &RingFrame,
        dropped_frame_count: u64,
    ) -> Self {
        Self {
            frame_notice_id: frame_notice_id.into(),
            preview_surface_id: preview_surface_id.into(),
            ring_slot: frame.ring_slot,
            frame_stamp: frame.frame_stamp.clone(),
            dropped_frame_count,
        }
    }
}

/// A bounded multi-producer/single-consumer frame ring with `DROP_OLDEST`
/// backpressure.
#[derive(Debug, Clone)]
pub struct FrameRing {
    capacity: usize,
    occupied: VecDeque<RingFrame>,
    free_slots: VecDeque<usize>,
    dropped_frame_count: u64,
    last_delivered_sequence: Option<u64>,
}

impl FrameRing {
    /// Create a ring with `capacity` slots.
    ///
    /// # Panics
    ///
    /// Panics when `capacity` is zero; a ring with no slot can never deliver a
    /// frame.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "a frame ring needs at least one slot");
        Self {
            capacity,
            occupied: VecDeque::with_capacity(capacity),
            free_slots: (0..capacity).collect(),
            dropped_frame_count: 0,
            last_delivered_sequence: None,
        }
    }

    /// Number of slots in the ring.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of frames currently waiting for the reader.
    #[must_use]
    pub fn len(&self) -> usize {
        self.occupied.len()
    }

    /// Whether the ring currently holds no frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.occupied.is_empty()
    }

    /// Frames dropped by `DROP_OLDEST` since the ring was created.
    #[must_use]
    pub fn dropped_frame_count(&self) -> u64 {
        self.dropped_frame_count
    }

    /// Sequence of the most recently delivered frame, if any.
    #[must_use]
    pub fn last_delivered_sequence(&self) -> Option<u64> {
        self.last_delivered_sequence
    }

    /// Write a frame, overwriting the oldest unconsumed frame when the ring is
    /// full.
    pub fn push(&mut self, frame_stamp: FrameStamp) -> RingPushResult {
        let dropped_sequence = if self.occupied.len() == self.capacity {
            let dropped = self
                .occupied
                .pop_front()
                .expect("a full ring always has a front frame");
            self.free_slots.push_back(dropped.ring_slot);
            self.dropped_frame_count += 1;
            Some(dropped.frame_stamp.frame_sequence)
        } else {
            None
        };

        let ring_slot = self
            .free_slots
            .pop_front()
            .expect("capacity accounting reserves one free slot per push");
        self.last_delivered_sequence = Some(frame_stamp.frame_sequence);
        self.occupied.push_back(RingFrame {
            ring_slot,
            frame_stamp,
        });

        RingPushResult {
            ring_slot,
            dropped_sequence,
            dropped_frame_count: self.dropped_frame_count,
        }
    }

    /// Read the oldest unconsumed frame.
    pub fn pop(&mut self) -> Option<RingFrame> {
        let frame = self.occupied.pop_front()?;
        self.free_slots.push_back(frame.ring_slot);
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameNotice, FrameRing, TRANSPORT_KIND};
    use crate::frame::FrameStamp;

    fn stamp(sequence: u64) -> FrameStamp {
        FrameStamp {
            frame_sequence: sequence,
            ..FrameStamp::default()
        }
    }

    #[test]
    fn transport_kind_is_the_canonical_ring() {
        assert_eq!(TRANSPORT_KIND, "SHARED_MEMORY_RING");
    }

    #[test]
    fn delivers_in_order_within_capacity() {
        let mut ring = FrameRing::new(3);
        assert!(ring.is_empty());
        for sequence in 1..=3 {
            let result = ring.push(stamp(sequence));
            assert_eq!(result.dropped_sequence, None);
        }
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.last_delivered_sequence(), Some(3));
        assert_eq!(ring.dropped_frame_count(), 0);

        let sequences: Vec<u64> = std::iter::from_fn(|| ring.pop())
            .map(|frame| frame.frame_stamp.frame_sequence)
            .collect();
        assert_eq!(sequences, vec![1, 2, 3]);
        assert!(ring.is_empty());
    }

    #[test]
    fn drops_oldest_and_reuses_its_slot() {
        let mut ring = FrameRing::new(2);
        let first = ring.push(stamp(1));
        let second = ring.push(stamp(2));
        assert_ne!(first.ring_slot, second.ring_slot);

        let third = ring.push(stamp(3));
        assert_eq!(third.dropped_sequence, Some(1));
        assert_eq!(third.dropped_frame_count, 1);
        assert_eq!(third.ring_slot, first.ring_slot);
        assert_eq!(ring.dropped_frame_count(), 1);
        assert_eq!(ring.last_delivered_sequence(), Some(3));

        let remaining: Vec<u64> = std::iter::from_fn(|| ring.pop())
            .map(|frame| frame.frame_stamp.frame_sequence)
            .collect();
        assert_eq!(remaining, vec![2, 3]);
    }

    #[test]
    fn never_blocks_and_never_grows_past_capacity() {
        let mut ring = FrameRing::new(1);
        for sequence in 1..=10 {
            ring.push(stamp(sequence));
            assert!(ring.len() <= 1);
        }
        assert_eq!(ring.dropped_frame_count(), 9);
        assert_eq!(ring.pop().map(|f| f.frame_stamp.frame_sequence), Some(10));
    }

    #[test]
    fn notice_carries_slot_and_drop_count() {
        let mut ring = FrameRing::new(1);
        ring.push(stamp(1));
        ring.push(stamp(2));
        let frame = ring.pop().expect("one frame remains");
        let notice = FrameNotice::for_ring_frame("notice-1", "surface-1", &frame, 1);
        assert_eq!(notice.ring_slot, frame.ring_slot);
        assert_eq!(notice.frame_stamp.frame_sequence, 2);
        assert_eq!(notice.dropped_frame_count, 1);
    }

    #[test]
    #[should_panic(expected = "at least one slot")]
    fn zero_capacity_is_rejected() {
        let _ = FrameRing::new(0);
    }
}

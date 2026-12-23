//! Framed multiplexing over the `WorkerConnection` pipe (TA §57.11).
//!
//! The frame layout is fixed by the technical architecture:
//!
//! ```text
//! [4-byte big-endian uint32 payload_length][1-byte uint8 channel_id][payload_bytes]
//! ```
//!
//! `payload_length` counts only `payload_bytes`; the channel byte is not part
//! of it. A frame whose declared length exceeds [`MAX_FRAME_SIZE`] is rejected
//! before any payload allocation, because an oversized length is a protocol
//! violation that ends the connection rather than a recoverable message error.

use std::io::{self, Read, Write};

use crate::error::WorkerIpcError;

/// The maximum accepted frame payload: 16 MiB (TA §57.11).
pub const MAX_FRAME_SIZE: usize = 16 * 1024 * 1024;

/// Bytes in the fixed frame header: four length bytes plus one channel byte.
pub const FRAME_HEADER_LEN: usize = 5;

/// The two `WorkerConnection` lanes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    /// `0x00` — the reserved-capacity control lane.
    Control,
    /// `0x01` — the bulk data lane.
    Bulk,
}

impl Channel {
    /// Decode the wire channel identifier.
    pub fn from_u8(value: u8) -> Result<Self, WorkerIpcError> {
        match value {
            0x00 => Ok(Self::Control),
            0x01 => Ok(Self::Bulk),
            other => Err(WorkerIpcError::UnknownChannel(other)),
        }
    }

    /// The wire channel identifier.
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Control => 0x00,
            Self::Bulk => 0x01,
        }
    }
}

/// One framed `WorkerConnection` message.
///
/// The fields are private so that an instance can never hold a payload larger
/// than [`MAX_FRAME_SIZE`]; construct one with [`Frame::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    channel: Channel,
    payload: Vec<u8>,
}

impl Frame {
    /// Build a frame, rejecting an oversized payload.
    pub fn new(channel: Channel, payload: Vec<u8>) -> Result<Self, WorkerIpcError> {
        if payload.len() > MAX_FRAME_SIZE {
            return Err(WorkerIpcError::FrameTooLarge {
                length: payload.len(),
                max: MAX_FRAME_SIZE,
            });
        }
        Ok(Self { channel, payload })
    }

    /// The lane this frame travels on.
    pub fn channel(&self) -> Channel {
        self.channel
    }

    /// The frame payload bytes.
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }

    /// Encode the frame into a new byte vector.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FRAME_HEADER_LEN + self.payload.len());
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.push(self.channel.as_u8());
        out.extend_from_slice(&self.payload);
        out
    }

    /// Decode one frame from the front of `bytes`.
    ///
    /// Returns the frame and the number of bytes consumed, so that a caller
    /// reading a stream can continue after it. Trailing bytes are not an error
    /// here; use [`Frame::decode_exact`] when the slice must hold exactly one
    /// frame.
    pub fn decode(bytes: &[u8]) -> Result<(Self, usize), WorkerIpcError> {
        if bytes.len() < FRAME_HEADER_LEN {
            return Err(WorkerIpcError::TruncatedFrame {
                expected: FRAME_HEADER_LEN,
                available: bytes.len(),
            });
        }
        let length = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if length > MAX_FRAME_SIZE {
            return Err(WorkerIpcError::FrameTooLarge {
                length,
                max: MAX_FRAME_SIZE,
            });
        }
        let channel = Channel::from_u8(bytes[4])?;
        let total = FRAME_HEADER_LEN + length;
        if bytes.len() < total {
            return Err(WorkerIpcError::TruncatedFrame {
                expected: total,
                available: bytes.len(),
            });
        }
        Ok((
            Self {
                channel,
                payload: bytes[FRAME_HEADER_LEN..total].to_vec(),
            },
            total,
        ))
    }

    /// Decode exactly one frame and reject trailing bytes.
    pub fn decode_exact(bytes: &[u8]) -> Result<Self, WorkerIpcError> {
        let (frame, consumed) = Self::decode(bytes)?;
        if consumed != bytes.len() {
            return Err(WorkerIpcError::TrailingBytes {
                remaining: bytes.len() - consumed,
            });
        }
        Ok(frame)
    }

    /// Write the frame to `writer`.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<(), WorkerIpcError> {
        writer.write_all(&(self.payload.len() as u32).to_be_bytes())?;
        writer.write_all(&[self.channel.as_u8()])?;
        writer.write_all(&self.payload)?;
        writer.flush()?;
        Ok(())
    }

    /// Read one frame from `reader`.
    ///
    /// A clean end of stream before any header byte returns `Ok(None)`. A
    /// partial header or payload returns [`WorkerIpcError::TruncatedFrame`].
    /// An oversized declared length returns [`WorkerIpcError::FrameTooLarge`]
    /// without reading the payload; the caller must close the connection
    /// because the stream position is no longer meaningful.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Option<Self>, WorkerIpcError> {
        let mut first = [0u8; 1];
        loop {
            match reader.read(&mut first) {
                Ok(0) => return Ok(None),
                Ok(_) => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error.into()),
            }
        }

        let mut header = [0u8; FRAME_HEADER_LEN];
        header[0] = first[0];
        let read = read_filled(reader, &mut header[1..])?;
        if read < FRAME_HEADER_LEN - 1 {
            return Err(WorkerIpcError::TruncatedFrame {
                expected: FRAME_HEADER_LEN,
                available: 1 + read,
            });
        }

        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        if length > MAX_FRAME_SIZE {
            return Err(WorkerIpcError::FrameTooLarge {
                length,
                max: MAX_FRAME_SIZE,
            });
        }
        let channel = Channel::from_u8(header[4])?;

        let mut payload = vec![0u8; length];
        let read = read_filled(reader, &mut payload)?;
        if read < length {
            return Err(WorkerIpcError::TruncatedFrame {
                expected: FRAME_HEADER_LEN + length,
                available: FRAME_HEADER_LEN + read,
            });
        }
        Ok(Some(Self { channel, payload }))
    }
}

/// Fill `buffer`, returning how many bytes were read before the stream ended.
fn read_filled<R: Read>(reader: &mut R, buffer: &mut [u8]) -> Result<usize, WorkerIpcError> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_round_trip_preserves_channel_and_payload() {
        let frame = Frame::new(Channel::Bulk, b"hello worker".to_vec()).expect("frame");
        let encoded = frame.encode();
        let (decoded, consumed) = Frame::decode(&encoded).expect("decode");
        assert_eq!(decoded, frame);
        assert_eq!(consumed, encoded.len());
        assert_eq!(decoded.channel(), Channel::Bulk);
        assert_eq!(decoded.payload(), b"hello worker");
    }

    #[test]
    fn control_channel_round_trips() {
        let frame = Frame::new(Channel::Control, vec![1, 2, 3]).expect("frame");
        let mut bytes = Vec::new();
        frame.write_to(&mut bytes).expect("write");
        let read = Frame::read_from(&mut Cursor::new(bytes))
            .expect("read")
            .expect("a frame");
        assert_eq!(read, frame);
    }

    #[test]
    fn oversized_frame_is_rejected_on_construction_and_decode() {
        let too_big = vec![0u8; MAX_FRAME_SIZE + 1];
        assert!(matches!(
            Frame::new(Channel::Bulk, too_big),
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));

        let mut bytes = ((MAX_FRAME_SIZE + 1) as u32).to_be_bytes().to_vec();
        bytes.push(Channel::Bulk.as_u8());
        assert!(matches!(
            Frame::decode(&bytes),
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));
        assert!(matches!(
            Frame::read_from(&mut Cursor::new(bytes)),
            Err(WorkerIpcError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn maximum_sized_frame_is_accepted() {
        let frame = Frame::new(Channel::Bulk, vec![7u8; MAX_FRAME_SIZE]).expect("frame");
        let (decoded, consumed) = Frame::decode(&frame.encode()).expect("decode");
        assert_eq!(decoded, frame);
        assert_eq!(consumed, FRAME_HEADER_LEN + MAX_FRAME_SIZE);
    }

    #[test]
    fn truncated_header_and_payload_are_typed() {
        assert!(matches!(
            Frame::decode(&[0, 0]),
            Err(WorkerIpcError::TruncatedFrame { .. })
        ));

        let frame = Frame::new(Channel::Bulk, b"abcdef".to_vec()).expect("frame");
        let encoded = frame.encode();
        assert!(matches!(
            Frame::decode(&encoded[..encoded.len() - 1]),
            Err(WorkerIpcError::TruncatedFrame { .. })
        ));
        assert!(matches!(
            Frame::read_from(&mut Cursor::new(&encoded[..encoded.len() - 1])),
            Err(WorkerIpcError::TruncatedFrame { .. })
        ));
    }

    #[test]
    fn unknown_channel_is_typed() {
        let mut bytes = 0u32.to_be_bytes().to_vec();
        bytes.push(0x02);
        assert!(matches!(
            Frame::decode(&bytes),
            Err(WorkerIpcError::UnknownChannel(0x02))
        ));
    }

    #[test]
    fn trailing_bytes_are_rejected_by_decode_exact() {
        let frame = Frame::new(Channel::Control, b"x".to_vec()).expect("frame");
        let mut encoded = frame.encode();
        encoded.push(0xff);
        assert!(matches!(
            Frame::decode_exact(&encoded),
            Err(WorkerIpcError::TrailingBytes { remaining: 1 })
        ));
    }

    #[test]
    fn clean_end_of_stream_is_none() {
        assert_eq!(
            Frame::read_from(&mut Cursor::new(Vec::new())).expect("eof"),
            None
        );
    }

    #[test]
    fn empty_payload_is_a_valid_frame() {
        let frame = Frame::new(Channel::Control, Vec::new()).expect("frame");
        let (decoded, consumed) = Frame::decode(&frame.encode()).expect("decode");
        assert_eq!(decoded, frame);
        assert_eq!(consumed, FRAME_HEADER_LEN);
    }
}

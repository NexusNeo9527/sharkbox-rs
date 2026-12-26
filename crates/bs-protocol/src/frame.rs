use thiserror::Error;

pub const FRAME_HEADER: u8 = 0xA5;
pub const MIN_FRAME_LEN: usize = 4;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    #[error("frame too short: got {0} bytes, need at least {MIN_FRAME_LEN}")]
    TooShort(usize),
    #[error("invalid header: expected 0x{FRAME_HEADER:02X}, got 0x{0:02X}")]
    InvalidHeader(u8),
    #[error("frame length mismatch: header declares {declared}, got {actual}")]
    LengthMismatch { declared: usize, actual: usize },
    #[error("checksum mismatch: expected 0x{expected:02X} (sum or XMODEM-lo), got 0x{actual:02X}")]
    ChecksumMismatch { expected: u8, actual: u8 },
    #[error("payload too long for 0xA5 frame: {0} bytes")]
    PayloadTooLong(usize),
    #[error("invalid payload length for cmd 0x{cmd:02X}: expected {expected}, got {actual}")]
    InvalidPayloadLength {
        cmd: u8,
        expected: &'static str,
        actual: usize,
    },
    #[error("invalid UTF-8/ASCII in firmware version")]
    InvalidString,
}

/// Computes the 8-bit wrapping additive checksum over bytes `[0..len-1]`.
/// Used on all host→device (TX) frames and device→host heartbeat (`0x06`) frames.
pub fn compute_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b))
}

/// Computes CRC-16/XMODEM (`poly = 0x1021, init = 0x0000, refin = false, refout = false, xorout = 0x0000`).
/// BRB02 firmware places the low byte of this CRC at the end of query response frames.
pub fn compute_crc16_xmodem(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in bytes {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Low byte of CRC-16/XMODEM used by BRB02 query responses.
pub fn compute_rx_crc_lo(bytes: &[u8]) -> u8 {
    (compute_crc16_xmodem(bytes) & 0xFF) as u8
}

/// Returns true if `actual` matches either the 8-bit additive sum or CRC-16/XMODEM low byte.
pub fn is_valid_frame_checksum(body: &[u8], actual: u8) -> bool {
    actual == compute_checksum(body) || actual == compute_rx_crc_lo(body)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub cmd: u8,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn new(cmd: u8, payload: Vec<u8>) -> Self {
        Self { cmd, payload }
    }

    /// Encodes a host→device (TX) frame using the 8-bit wrapping additive checksum.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let total_len = MIN_FRAME_LEN + self.payload.len();
        if total_len > u8::MAX as usize {
            return Err(ProtocolError::PayloadTooLong(self.payload.len()));
        }
        let mut buf = Vec::with_capacity(total_len);
        buf.push(FRAME_HEADER);
        buf.push(total_len as u8);
        buf.push(self.cmd);
        buf.extend_from_slice(&self.payload);
        let checksum = compute_checksum(&buf);
        buf.push(checksum);
        Ok(buf)
    }

    /// Decodes a complete frame, accepting either 8-bit additive sum (TX / heartbeat `0x06`)
    /// or CRC-16/XMODEM low byte (device→host query responses).
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() < MIN_FRAME_LEN {
            return Err(ProtocolError::TooShort(bytes.len()));
        }
        if bytes[0] != FRAME_HEADER {
            return Err(ProtocolError::InvalidHeader(bytes[0]));
        }
        let declared = bytes[1] as usize;
        if declared < MIN_FRAME_LEN {
            return Err(ProtocolError::TooShort(declared));
        }
        if bytes.len() != declared {
            return Err(ProtocolError::LengthMismatch {
                declared,
                actual: bytes.len(),
            });
        }
        let body = &bytes[..declared - 1];
        let actual = bytes[declared - 1];
        let expected_sum = compute_checksum(body);
        let expected_crc = compute_rx_crc_lo(body);
        if actual != expected_sum && actual != expected_crc {
            return Err(ProtocolError::ChecksumMismatch {
                expected: expected_crc,
                actual,
            });
        }
        Ok(Self {
            cmd: bytes[2],
            payload: bytes[3..declared - 1].to_vec(),
        })
    }
}

/// Streaming decoder that syncs on `0xA5`, validates length and checksum
/// (supporting both additive sum and CRC-16/XMODEM-lo), and ignores inter-frame
/// `0x00` padding (e.g. 64-byte padded heartbeat notifications).
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    dropped_bytes: Vec<u8>,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds raw incoming bytes and returns any completely decoded valid frames.
    /// Any discarded non-zero leading bytes can be inspected via [`take_dropped_bytes`].
    pub fn push(&mut self, data: &[u8]) -> Vec<Frame> {
        self.buf.extend_from_slice(data);
        let mut frames = Vec::new();

        loop {
            // Skip zero padding bytes between frames cleanly (BRB02 pads 0x06 heartbeats to 64B).
            let leading_zeros = self.buf.iter().take_while(|&&b| b == 0).count();
            if leading_zeros > 0 {
                self.buf.drain(..leading_zeros);
            }

            let Some(pos) = self.buf.iter().position(|&b| b == FRAME_HEADER) else {
                if !self.buf.is_empty() {
                    self.dropped_bytes.extend_from_slice(&self.buf);
                    self.buf.clear();
                }
                break;
            };

            if pos > 0 {
                self.dropped_bytes.extend_from_slice(&self.buf[..pos]);
                self.buf.drain(..pos);
            }

            if self.buf.len() < MIN_FRAME_LEN {
                break;
            }

            let declared = self.buf[1] as usize;
            if declared < MIN_FRAME_LEN {
                self.dropped_bytes.push(self.buf.remove(0));
                continue;
            }

            if self.buf.len() < declared {
                break;
            }

            let candidate = &self.buf[..declared];
            let body = &candidate[..declared - 1];
            let actual = candidate[declared - 1];
            if is_valid_frame_checksum(body, actual) {
                let frame = Frame {
                    cmd: candidate[2],
                    payload: candidate[3..declared - 1].to_vec(),
                };
                self.buf.drain(..declared);
                frames.push(frame);
            } else {
                self.dropped_bytes.push(self.buf.remove(0));
            }
        }

        frames
    }

    pub fn take_dropped_bytes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.dropped_bytes)
    }

    pub fn buffered_len(&self) -> usize {
        self.buf.len()
    }
}

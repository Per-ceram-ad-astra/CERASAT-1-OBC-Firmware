//! KISS frame decoder for AX100 uplink (port of the AX100 branch of the C UART RX ISR).

pub const KISS_FEND: u8 = 0xC0;
pub const KISS_FESC: u8 = 0xDB;
pub const KISS_TFEND: u8 = 0xDC;
pub const KISS_TFESC: u8 = 0xDD;

pub const AX100_MAX_KISS_FRAME_SIZE_BYTES: usize = 500;

pub type KissFrame = heapless::Vec<u8, AX100_MAX_KISS_FRAME_SIZE_BYTES>;

#[derive(Default)]
pub struct KissDecoder {
    in_frame: bool,
    escaped: bool,
    buf: KissFrame,
}

impl KissDecoder {
    #[must_use]
    pub const fn new() -> Self {
        Self { in_frame: false, escaped: false, buf: heapless::Vec::new() }
    }

    /// Feed one byte. Returns a completed (non-empty) frame when a FEND closes it.
    pub fn push(&mut self, mut rx: u8) -> Option<KissFrame> {
        if rx == KISS_FEND {
            let frame = (self.in_frame && !self.buf.is_empty()).then(|| self.buf.clone());
            self.in_frame = true;
            self.escaped = false;
            self.buf.clear();
            return frame;
        }
        if !self.in_frame {
            return None;
        }
        if self.escaped {
            self.escaped = false;
            rx = match rx {
                KISS_TFEND => KISS_FEND,
                KISS_TFESC => KISS_FESC,
                _ => {
                    // Invalid escape sequence: abort frame.
                    self.in_frame = false;
                    self.buf.clear();
                    return None;
                }
            };
        } else if rx == KISS_FESC {
            self.escaped = true;
            return None;
        }
        if self.buf.push(rx).is_err() {
            // Frame too long: discard.
            self.in_frame = false;
            self.escaped = false;
            self.buf.clear();
        }
        None
    }

}

/// Extract the telecommand text from a decoded AX100 frame: skip an optional leading 0x00 (KISS
/// command byte) and the 4-byte CSP header, then stop at the first NUL.
#[must_use]
pub fn telecommand_text_from_frame(frame: &[u8]) -> Option<&[u8]> {
    if frame.len() < 6 {
        return None;
    }
    let start = if frame[0] == 0 { 5 } else { 4 };
    let data = frame.get(start..)?;
    let end = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    Some(&data[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kiss_decode() {
        let mut d = KissDecoder::new();
        let mut frames = std::vec::Vec::new();
        for b in [0x55, KISS_FEND, 0x00, 1, KISS_FESC, KISS_TFEND, 2, KISS_FESC, KISS_TFESC, KISS_FEND, KISS_FEND, 9, KISS_FEND] {
            if let Some(f) = d.push(b) {
                frames.push(f.to_vec());
            }
        }
        assert_eq!(frames, [std::vec![0x00, 1, KISS_FEND, 2, KISS_FESC], std::vec![9]]);
    }

    #[test]
    fn test_invalid_escape_aborts() {
        let mut d = KissDecoder::new();
        for b in [KISS_FEND, 1, KISS_FESC, 0x42, 3] {
            assert!(d.push(b).is_none());
        }
        assert!(d.push(KISS_FEND).is_none());
    }

    #[test]
    fn test_tcmd_text() {
        let frame = [0x00, 0xC2, 0x18, 0xD1, 0x00, b'h', b'i', b'(', b')', 0x00, 0x27, 0x37];
        assert_eq!(telecommand_text_from_frame(&frame), Some(&b"hi()"[..]));
    }
}

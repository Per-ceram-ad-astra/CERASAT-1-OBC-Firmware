//! Heatshrink (LZSS) compression, output-compatible with the C heatshrink library used by the
//! C firmware's `fs_compress_file_with_heatshrink`.
//!
//! Bitstream: per item, a 1-bit tag. `1` = literal, followed by 8 bits. `0` = back-reference,
//! followed by `window_sz2` bits of (distance - 1) and `lookahead_sz2` bits of (length - 1).
//! Bits are packed MSB-first; the final byte is zero-padded.
//!
//! The encoder works on a `2 * window` buffer like the C one: the first half is history, the
//! second half is new input. `prev` links each position to the previous position with the same
//! byte, which bounds the match search.

pub const MIN_WINDOW_BITS: u8 = 4;
/// Smaller than the C library's 15, to bound RAM (buffers are static here).
pub const MAX_WINDOW_BITS: u8 = 12;
pub const MIN_LOOKAHEAD_BITS: u8 = 3;

const MAX_WINDOW: usize = 1 << MAX_WINDOW_BITS;

struct BitWriter<F: FnMut(u8)> {
    out: F,
    byte: u8,
    nbits: u8,
}

impl<F: FnMut(u8)> BitWriter<F> {
    fn push(&mut self, count: u8, value: u32) {
        for i in (0..count).rev() {
            self.byte = (self.byte << 1) | u8::from((value >> i) & 1 == 1);
            self.nbits += 1;
            if self.nbits == 8 {
                (self.out)(self.byte);
                self.byte = 0;
                self.nbits = 0;
            }
        }
    }
    fn finish(&mut self) {
        if self.nbits > 0 {
            (self.out)(self.byte << (8 - self.nbits));
            self.nbits = 0;
        }
    }
}

/// A streaming heatshrink encoder. Large: keep it in a `static`.
pub struct Encoder {
    window_sz2: u8,
    lookahead_sz2: u8,
    buf: [u8; 2 * MAX_WINDOW],
    prev: [u16; 2 * MAX_WINDOW],
    /// Bytes of history in the first half (0 until the first shift).
    history_len: usize,
    /// Bytes of input in the second half.
    input_len: usize,
}

const NO_PREV: u16 = u16::MAX;

impl Encoder {
    #[must_use]
    pub const fn new() -> Self {
        Self { window_sz2: 8, lookahead_sz2: 4, buf: [0; 2 * MAX_WINDOW], prev: [0; 2 * MAX_WINDOW], history_len: 0, input_len: 0 }
    }

    /// Reset for a new stream.
    ///
    /// # Errors
    /// If the parameters are out of range (like the C telecommand's checks).
    pub fn reset(&mut self, window_sz2: u8, lookahead_sz2: u8) -> Result<(), ()> {
        if !(MIN_WINDOW_BITS..=MAX_WINDOW_BITS).contains(&window_sz2)
            || lookahead_sz2 < MIN_LOOKAHEAD_BITS
            || lookahead_sz2 >= window_sz2
        {
            return Err(());
        }
        self.window_sz2 = window_sz2;
        self.lookahead_sz2 = lookahead_sz2;
        self.history_len = 0;
        self.input_len = 0;
        Ok(())
    }

    const fn window(&self) -> usize {
        1 << self.window_sz2
    }

    /// Feed input; compressed bytes go to `out`.
    pub fn sink(&mut self, mut data: &[u8], out: &mut impl FnMut(u8), bits: &mut BitState) {
        while !data.is_empty() {
            let w = self.window();
            let n = (w - self.input_len).min(data.len());
            let start = w + self.input_len;
            self.buf[start..start + n].copy_from_slice(&data[..n]);
            self.input_len += n;
            data = &data[n..];
            if self.input_len == w {
                self.encode_input(out, bits);
            }
        }
    }

    /// Flush the remaining input and the final partial byte.
    pub fn finish(&mut self, out: &mut impl FnMut(u8), bits: &mut BitState) {
        if self.input_len > 0 {
            self.encode_input(out, bits);
        }
        let mut bw = BitWriter { out: |b| out(b), byte: bits.byte, nbits: bits.nbits };
        bw.finish();
        *bits = BitState::default();
    }

    fn encode_input(&mut self, out: &mut impl FnMut(u8), bits: &mut BitState) {
        let w = self.window();
        let lookahead = 1usize << self.lookahead_sz2;
        let begin = w - self.history_len;
        let end = w + self.input_len;

        // Build the same-byte chains over history + input.
        let mut last = [NO_PREV; 256];
        for i in begin..end {
            let b = usize::from(self.buf[i]);
            self.prev[i] = last[b];
            #[allow(clippy::cast_possible_truncation)]
            {
                last[b] = i as u16;
            }
        }

        // A back-reference costs 1 + w + l bits, a literal 9; only use matches that save space.
        let break_even = usize::from(1 + self.window_sz2 + self.lookahead_sz2) / 8;
        let mut bw = BitWriter { out: |b| out(b), byte: bits.byte, nbits: bits.nbits };
        let mut pos = w;
        while pos < end {
            let max_len = lookahead.min(end - pos);
            let (mut best_len, mut best_dist) = (0usize, 0usize);
            let mut cand = self.prev[pos];
            while cand != NO_PREV {
                let c = usize::from(cand);
                if c < begin || pos - c > w {
                    break;
                }
                let len = (0..max_len).take_while(|&k| self.buf[c + k] == self.buf[pos + k]).count();
                if len > best_len {
                    best_len = len;
                    best_dist = pos - c;
                    if len == max_len {
                        break;
                    }
                }
                cand = self.prev[c];
            }
            if best_len > break_even {
                bw.push(1, 0);
                #[allow(clippy::cast_possible_truncation)]
                {
                    bw.push(self.window_sz2, (best_dist - 1) as u32);
                    bw.push(self.lookahead_sz2, (best_len - 1) as u32);
                }
                pos += best_len;
            } else {
                bw.push(1, 1);
                bw.push(8, u32::from(self.buf[pos]));
                pos += 1;
            }
        }
        bits.byte = bw.byte;
        bits.nbits = bw.nbits;

        // Keep the last (up to) `w` bytes as history, ending at `w`.
        let keep = w.min(end - begin);
        self.buf.copy_within(end - keep..end, w - keep);
        self.history_len = keep;
        self.input_len = 0;
    }
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

/// Partial output byte carried between calls.
#[derive(Default, Clone, Copy)]
pub struct BitState {
    byte: u8,
    nbits: u8,
}

/// Decoder, for tests and verification.
///
/// # Errors
/// If a back-reference points before the start of the output.
pub fn decode(input: &[u8], window_sz2: u8, lookahead_sz2: u8, out: &mut impl FnMut(u8), history: &mut [u8]) -> Result<(), ()> {
    let mut bit_idx = 0usize;
    let total_bits = input.len() * 8;
    let read = |n: u8, bit_idx: &mut usize| -> Option<u32> {
        if *bit_idx + usize::from(n) > total_bits {
            return None;
        }
        let mut v = 0u32;
        for _ in 0..n {
            let byte = input[*bit_idx / 8];
            v = (v << 1) | u32::from((byte >> (7 - (*bit_idx % 8))) & 1);
            *bit_idx += 1;
        }
        Some(v)
    };
    let w = 1usize << window_sz2;
    assert!(history.len() >= w);
    let mut written = 0usize;
    let mut emit = |b: u8, written: &mut usize, history: &mut [u8]| {
        history[*written % w] = b;
        *written += 1;
        out(b);
    };
    loop {
        let Some(tag) = read(1, &mut bit_idx) else { break };
        if tag == 1 {
            let Some(b) = read(8, &mut bit_idx) else { break };
            #[allow(clippy::cast_possible_truncation)]
            emit(b as u8, &mut written, history);
        } else {
            let Some(dist) = read(window_sz2, &mut bit_idx) else { break };
            let Some(len) = read(lookahead_sz2, &mut bit_idx) else { break };
            let (dist, len) = (dist as usize + 1, len as usize + 1);
            if dist > written {
                return Err(());
            }
            for _ in 0..len {
                let b = history[(written - dist) % w];
                emit(b, &mut written, history);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::boxed::Box;
    use std::vec::Vec;

    fn roundtrip(data: &[u8], w: u8, l: u8) -> usize {
        let mut enc = Box::new(Encoder::new());
        enc.reset(w, l).unwrap();
        let mut compressed = Vec::new();
        let mut bits = BitState::default();
        // Feed in odd-sized pieces to exercise the streaming path.
        for chunk in data.chunks(37) {
            enc.sink(chunk, &mut |b| compressed.push(b), &mut bits);
        }
        enc.finish(&mut |b| compressed.push(b), &mut bits);
        let mut decoded = Vec::new();
        let mut hist = std::vec![0u8; 1 << w];
        decode(&compressed, w, l, &mut |b| decoded.push(b), &mut hist).unwrap();
        // Trailing padding bits may decode as nothing (too short for an item); data must match.
        assert_eq!(&decoded[..data.len()], data, "w={w} l={l}");
        assert!(decoded.len() == data.len(), "extra bytes decoded");
        compressed.len()
    }

    #[test]
    fn compresses_and_roundtrips() {
        let text: Vec<u8> = b"Hello hello hello, CERAM-SAT-1! ".iter().copied().cycle().take(5000).collect();
        let n = roundtrip(&text, 8, 4);
        assert!(n < text.len() / 3, "{n}");
        roundtrip(&text, 12, 5);
        roundtrip(&text, 4, 3);
        let noise: Vec<u8> = (0u32..3000).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        roundtrip(&noise, 10, 4);
        roundtrip(b"", 8, 4);
        roundtrip(b"a", 8, 4);
    }

    #[test]
    fn rejects_bad_params() {
        let mut enc = Box::new(Encoder::new());
        assert!(enc.reset(3, 3).is_err());
        assert!(enc.reset(13, 4).is_err());
        assert!(enc.reset(8, 8).is_err());
    }
}

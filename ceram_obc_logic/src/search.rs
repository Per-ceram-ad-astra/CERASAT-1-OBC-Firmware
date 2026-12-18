//! Streaming byte-pattern search, as in the C `littlefs_searching.c` (non-overlapping matches,
//! with the same simple restart rule: after a mismatch, only the current byte is re-checked
//! against the first needle byte).

pub struct Matcher<'a> {
    needle: &'a [u8],
    matched: usize,
    /// Bytes consumed so far.
    pub pos: u64,
}

impl<'a> Matcher<'a> {
    #[must_use]
    pub const fn new(needle: &'a [u8]) -> Self {
        Self { needle, matched: 0, pos: 0 }
    }

    /// Feed one byte; returns the offset of a match that ends at this byte.
    pub fn push(&mut self, b: u8) -> Option<u64> {
        let pos = self.pos;
        self.pos += 1;
        if self.needle.is_empty() {
            return None;
        }
        if b == self.needle[self.matched] {
            self.matched += 1;
            if self.matched == self.needle.len() {
                self.matched = 0;
                return Some(pos + 1 - self.needle.len() as u64);
            }
        } else {
            self.matched = usize::from(b == self.needle[0]);
            if self.matched == self.needle.len() {
                self.matched = 0;
                return Some(pos);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn finds_non_overlapping() {
        let mut m = Matcher::new(b"aa");
        let hits: Vec<u64> = b"aaaab aa".iter().filter_map(|&b| m.push(b)).collect();
        assert_eq!(hits, [0, 2, 6]);
        let mut m = Matcher::new(b"DEAD");
        let hits: Vec<u64> = b"xxDEADyyDEAD".iter().filter_map(|&b| m.push(b)).collect();
        assert_eq!(hits, [2, 8]);
    }
}

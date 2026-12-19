//! Hex string helpers (C: `TCMD_extract_hex_array_arg`, `GEN_hex_str_to_byte_array`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HexError {
    InvalidChar,
    OddLength,
    TooLong,
}

const fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Decode a hex string into `out`, ignoring spaces and underscores (like the C helper).
/// Returns the number of bytes written.
///
/// # Errors
/// On invalid characters, an odd number of hex digits, or if `out` is too small.
pub fn decode_into(s: &str, out: &mut [u8]) -> Result<usize, HexError> {
    let mut n = 0;
    let mut high: Option<u8> = None;
    for c in s.bytes() {
        if c == b' ' || c == b'_' {
            continue;
        }
        let v = nibble(c).ok_or(HexError::InvalidChar)?;
        match high.take() {
            None => high = Some(v),
            Some(h) => {
                *out.get_mut(n).ok_or(HexError::TooLong)? = (h << 4) | v;
                n += 1;
            }
        }
    }
    if high.is_some() {
        return Err(HexError::OddLength);
    }
    Ok(n)
}

/// Write `data` as uppercase hex with `sep` between bytes (e.g. `"00 01 02"`).
///
/// # Errors
/// If `out` runs out of capacity.
pub fn encode_to<W: core::fmt::Write>(out: &mut W, data: &[u8], sep: &str) -> core::fmt::Result {
    for (i, b) in data.iter().enumerate() {
        if i > 0 {
            out.write_str(sep)?;
        }
        write!(out, "{b:02X}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex() {
        let mut out = [0u8; 4];
        assert_eq!(decode_into("de AD_be", &mut out), Ok(3));
        assert_eq!(&out[..3], &[0xde, 0xad, 0xbe]);
        assert_eq!(decode_into("abc", &mut out), Err(HexError::OddLength));
        assert_eq!(decode_into("zz", &mut out), Err(HexError::InvalidChar));
        assert_eq!(decode_into("0011223344", &mut out), Err(HexError::TooLong));
        let mut s = std::string::String::new();
        encode_to(&mut s, &[1, 0xab], " ").unwrap();
        assert_eq!(s, "01 AB");
    }
}

/// Decode standard base64 (with or without `=` padding; whitespace ignored) into `out`.
///
/// # Errors
/// `InvalidChar` for non-base64 characters or bad length, `TooLong` if `out` is too small.
pub fn decode_base64_into(s: &str, out: &mut [u8]) -> Result<usize, HexError> {
    let mut acc = 0u32;
    let mut bits = 0u8;
    let mut n = 0;
    let mut padding = false;
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding = true;
                continue;
            }
            _ => return Err(HexError::InvalidChar),
        };
        if padding {
            return Err(HexError::InvalidChar);
        }
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            *out.get_mut(n).ok_or(HexError::TooLong)? = (acc >> bits) as u8;
            n += 1;
        }
    }
    if bits >= 6 {
        return Err(HexError::InvalidChar);
    }
    Ok(n)
}

#[cfg(test)]
mod base64_tests {
    use super::*;

    #[test]
    fn base64() {
        let mut out = [0u8; 16];
        assert_eq!(decode_base64_into("SGVsbG8=", &mut out), Ok(5));
        assert_eq!(&out[..5], b"Hello");
        assert_eq!(decode_base64_into("SGVsbG8", &mut out), Ok(5));
        assert_eq!(decode_base64_into("AAEC/w==", &mut out), Ok(4));
        assert_eq!(&out[..4], &[0, 1, 2, 255]);
        assert_eq!(decode_base64_into("S", &mut out), Err(HexError::InvalidChar));
        assert_eq!(decode_base64_into("S!", &mut out), Err(HexError::InvalidChar));
    }
}

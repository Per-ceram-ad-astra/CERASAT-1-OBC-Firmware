//! GNSS (NovAtel OEM7) response parsing. Port of `gnss_receiver/gnss_time.c`.

use crate::timekeeping::utc_to_unix_seconds;

/// Parse a `#TIMEA` ASCII log into Unix time (ms). `None` if malformed or the UTC status isn't
/// `VALID`. Unlike the C, also rejects out-of-range date/time fields.
#[must_use]
pub fn parse_timea_to_unix_ms(s: &str) -> Option<u64> {
    let mut tokens: heapless::Vec<&str, 25> = heapless::Vec::new();
    for t in s.split([',', ';', '*']).filter(|t| !t.is_empty()) {
        if tokens.push(t).is_err() {
            break;
        }
    }
    if tokens.len() < 21 || tokens[20] != "VALID" {
        return None;
    }
    let n = |i: usize| tokens[i].trim().parse::<u32>().ok();
    let (year, month, day, hour, minute, ms) = (n(14)?, n(15)?, n(16)?, n(17)?, n(18)?, n(19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || ms >= 61_000 {
        return None;
    }
    Some(utc_to_unix_seconds(i64::from(year), month, day, hour, minute, 0) * 1000 + u64::from(ms))
}

/// True if `buf` ends with an OEM7 ASCII log terminator: `*` + 8 lowercase hex chars + CR/LF.
#[must_use]
pub fn ends_with_checksum(buf: &[u8]) -> bool {
    if !matches!(buf.last(), Some(b'\r' | b'\n')) {
        return false;
    }
    let body = buf.trim_ascii_end();
    let n = body.len();
    n > 10 && body[n - 9] == b'*' && body[n - 8..].iter().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T1: &str = "<OK[COM1]#TIMEA,COM1,0,80.0,FINESTEERING,2367,411646.000,02040000,9924,17402;VALID,-4.474795457e-08,9.384349250e-09,-18.00000000000,2025,5,22,21,0,28526,VALID*a2ff113a";

    #[test]
    fn timea() {
        assert_eq!(parse_timea_to_unix_ms(T1), Some(1_747_947_628_526));
        let t2 = T1.replace("2025,5,22,21,0,28526", "2027,10,10,11,9,19000");
        assert_eq!(parse_timea_to_unix_ms(&t2), Some(1_823_166_559_000));
        assert_eq!(parse_timea_to_unix_ms(&T1.replace(",VALID*", ",INVALID*")), None);
        // An invalid status earlier in the message doesn't matter.
        assert_eq!(parse_timea_to_unix_ms(&T1.replace(";VALID,", ";INVALID,")), Some(1_747_947_628_526));
        assert_eq!(parse_timea_to_unix_ms("garbage"), None);
    }

    #[test]
    fn checksum_end() {
        assert!(ends_with_checksum(b"#VERSIONA,blah*a2ff113a\r\n"));
        assert!(!ends_with_checksum(b"#VERSIONA,blah*A2FF113A\r\n"));
        assert!(!ends_with_checksum(b"short"));
    }
}

/// Minimal zero-dependency UTC ISO-8601 parsing and formatting.
/// Uses Howard Hinnant's civil-from-days / days-from-civil algorithms.

pub fn now_epoch_s() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn format_utc_iso(epoch_s: i64) -> String {
    let days = epoch_s.div_euclid(86_400);
    let secs_of_day = epoch_s.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let h = secs_of_day / 3_600;
    let min = (secs_of_day % 3_600) / 60;
    let s = secs_of_day % 60;
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, h, min, s)
}

/// Parses ISO-8601 UTC timestamps such as:
/// - `2026-12-19T16:55:11Z`
/// - `2026-12-19T16:55:11.123456Z`
/// - `2026-12-19 16:51:51.366835054+00:00`
/// Returns epoch seconds on success.
pub fn parse_iso_utc_epoch(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let sep = *bytes.get(10)?;
    if sep != b'T' && sep != b' ' {
        return None;
    }
    if bytes.get(13) != Some(&b':') || bytes.get(16) != Some(&b':') {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let h: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || sec > 60 {
        return None;
    }
    let mut days = days_from_civil(y, m, d);
    let mut base = days * 86_400 + h * 3_600 + min * 60 + sec.min(59);

    // Handle optional timezone offset at tail if not ending in Z.
    let tail = &s[19..];
    if let Some(pos) = tail.rfind(|c| c == '+' || c == '-') {
        let off = &tail[pos..];
        let sign: i64 = if off.starts_with('+') { 1 } else { -1 };
        let rest = &off[1..];
        let (oh, om) = if let Some((a, b)) = rest.split_once(':') {
            (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)
        } else if rest.len() == 4 {
            (
                rest[0..2].parse::<i64>().ok()?,
                rest[2..4].parse::<i64>().ok()?,
            )
        } else {
            (0, 0)
        };
        base -= sign * (oh * 3_600 + om * 60);
    }
    let _ = &mut days;
    Some(base)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let m = m as i64;
    let d = d as i64;
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let mp = m + if m > 2 { -3 } else { 9 }; // [0, 11]
    let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = mp + if mp < 10 { 3 } else { -9 }; // [1, 12]
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_epoch_iso() {
        let s = "2026-12-19T16:55:11Z";
        let e = parse_iso_utc_epoch(s).unwrap();
        assert_eq!(format_utc_iso(e), s);
    }

    #[test]
    fn parse_fractional_and_offset() {
        let e1 = parse_iso_utc_epoch("2026-12-19T16:55:11.987Z").unwrap();
        let e2 = parse_iso_utc_epoch("2026-12-19 10:55:11.123-06:00").unwrap();
        assert_eq!(e1, e2);
    }
}

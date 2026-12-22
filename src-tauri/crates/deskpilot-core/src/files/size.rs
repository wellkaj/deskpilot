//! Size parsing helpers shared by file tools (`"200KB"`, `"5MB"`, `"1.5GB"`).

/// Parse a human-readable size into bytes.
pub fn parse_size(s: &str) -> Option<u64> {
    let t = s.trim().to_ascii_uppercase();
    let (num, mult): (&str, u64) = if let Some(n) = t.strip_suffix("TB") {
        (n, 1_099_511_627_776)
    } else if let Some(n) = t.strip_suffix("GB") {
        (n, 1_073_741_824)
    } else if let Some(n) = t.strip_suffix("MB") {
        (n, 1_048_576)
    } else if let Some(n) = t.strip_suffix("KB") {
        (n, 1024)
    } else if let Some(n) = t.strip_suffix('B') {
        (n, 1)
    } else {
        (&t, 1)
    };
    let value: f64 = num.trim().parse().ok()?;
    if value < 0.0 || !value.is_finite() {
        return None;
    }
    Some((value * mult as f64).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_sizes() {
        assert_eq!(parse_size("200KB"), Some(200 * 1024));
        assert_eq!(parse_size("2MB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size("1.5mb"), Some(1_572_864));
        assert_eq!(parse_size("1024"), Some(1024));
        assert_eq!(parse_size("1024B"), Some(1024));
        assert_eq!(parse_size("abc"), None);
        assert_eq!(parse_size("-5MB"), None);
    }
}

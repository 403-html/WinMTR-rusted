// SPDX-License-Identifier: GPL-2.0-only
//! C library number parsing, as upstream used for command line and dialog fields.

/// C `atoi`: optional whitespace and sign, then leading digits; 0 if none.
pub fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (sign, digits) = match s.as_bytes().first() {
        Some(b'-') => (-1, &s[1..]),
        Some(b'+') => (1, &s[1..]),
        _ => (1, s),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse::<i32>().map_or(0, |v| sign * v)
}

/// C `atof`: the longest numeric prefix (`[sign]digits[.digits][e[sign]digits]`); 0.0 if none.
pub fn atof(s: &str) -> f64 {
    let s = s.trim_start();
    (1..=s.len())
        .rev()
        .filter(|&end| s.is_char_boundary(end))
        .find_map(|end| {
            let prefix = &s[..end];
            let plain = prefix.bytes().all(|b| b.is_ascii_digit() || b".+-eE".contains(&b));
            if plain { prefix.parse::<f64>().ok() } else { None }
        })
        .unwrap_or(0.0)
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // exact values are intended
mod tests {
    use super::*;

    #[test]
    fn atoi_reads_leading_integer() {
        assert_eq!(atoi("  42abc"), 42);
        assert_eq!(atoi("-7"), -7);
        assert_eq!(atoi("+3"), 3);
        assert_eq!(atoi("x1"), 0);
        assert_eq!(atoi(""), 0);
        assert_eq!(atoi("99999999999"), 0, "overflow reads as 0");
    }

    #[test]
    fn atof_reads_leading_float() {
        assert_eq!(atof("1.5s"), 1.5);
        assert_eq!(atof(" -0.25"), -0.25);
        assert_eq!(atof("2e1x"), 20.0);
        assert_eq!(atof("1e"), 1.0);
        assert_eq!(atof("abc"), 0.0);
    }
}

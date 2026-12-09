// SPDX-License-Identifier: GPL-2.0-only
//! Upstream command-line grammar (`WinMTRMain::ParseCommandLineParams`).
//!
//! Upstream does not tokenize: it searches the raw command line for
//! `"--name "` / `"-x "` substrings and takes the last token as the host
//! under a hand-written rule. Those semantics are reproduced exactly.

/// What the command line asked for. Values are raw, as upstream parsed them
/// with `atof`/`atoi`; validation happens when building `Options`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandLine {
    pub help: bool,
    pub host: Option<String>,
    pub interval_secs: Option<f64>,
    pub ping_size: Option<i32>,
    pub max_lru: Option<i32>,
    pub numeric: bool,
}

impl CommandLine {
    /// Parses the raw argument string (everything after the program name).
    pub fn parse(raw: &str) -> Self {
        if raw.is_empty() {
            return Self::default();
        }
        // Upstream: strcat(m_lpCmdLine, " ") before parsing.
        let cmd = format!("{raw} ");
        if find_option(&cmd, "help", 'h').is_some() {
            return Self {
                help: true,
                ..Self::default()
            };
        }
        Self {
            help: false,
            host: host_name(cmd.as_bytes()),
            interval_secs: find_option(&cmd, "interval", 'i').map(|v| atof(&v)),
            ping_size: find_option(&cmd, "size", 's').map(|v| atoi(&v)),
            max_lru: find_option(&cmd, "maxLRU", 'm').map(|v| atoi(&v)),
            numeric: find_option(&cmd, "numeric", 'n').is_some(),
        }
    }
}

/// Upstream `GetParamValue`: finds `"--long "` (else `"-s "`) anywhere and
/// returns the token after it.
fn find_option(cmd: &str, long: &str, short: char) -> Option<String> {
    let start = cmd
        .find(&format!("--{long} "))
        .or_else(|| cmd.find(&format!("-{short} ")))?;
    let rest = &cmd[start..];
    let after_flag = rest.find(' ').map_or("", |i| &rest[i..]);
    let value = after_flag.trim_start_matches(' ');
    Some(value.split(' ').next().unwrap_or("").to_owned())
}

/// Upstream `GetHostNameParamValue`: the last token is the host unless it
/// starts with `-`, or the token before it is an option other than `-n`/`--numeric`.
fn host_name(cmd: &[u8]) -> Option<String> {
    // Upstream reads one byte before the buffer; in practice that is the
    // separator after the program name, i.e. a space.
    let at = |i: isize| usize::try_from(i).map_or(b' ', |i| cmd[i]);
    let starts_option = |i: isize| at(i) == b'-' && at(i - 1) == b' ';

    let mut pos = isize::try_from(cmd.len()).ok()?;
    loop {
        pos -= 1;
        if pos < 0 {
            return None;
        }
        if at(pos) != b' ' {
            break;
        }
    }
    pos += 1;

    let mut name = Vec::new();
    loop {
        let more = pos != 0;
        pos -= 1;
        if !more || at(pos) == b' ' || starts_option(pos) {
            break;
        }
        name.insert(0, at(pos));
    }
    let name = String::from_utf8_lossy(&name).into_owned();
    if pos == -1 {
        return (!name.is_empty()).then_some(name);
    }
    if starts_option(pos) {
        return None;
    }

    let mut previous = Vec::new();
    loop {
        let more = pos != 0;
        pos -= 1;
        if !more || at(pos) == b' ' {
            break;
        }
        previous.insert(0, at(pos));
    }
    let accepts_host = match previous.first() {
        None => false,
        Some(b'-') => previous == b"-n" || previous == b"--numeric",
        Some(_) => true,
    };
    accepts_host.then_some(name)
}

/// C `atoi`: optional whitespace and sign, then leading digits; 0 if none.
fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (sign, digits) = match s.as_bytes().first() {
        Some(b'-') => (-1, &s[1..]),
        Some(b'+') => (1, &s[1..]),
        _ => (1, s),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse::<i32>().map_or(0, |v| sign * v)
}

/// C `atof`: the longest numeric prefix (`[sign]digits[.digits][e[sign]digits]`); 0.0 if none.
fn atof(s: &str) -> f64 {
    let s = s.trim_start();
    (1..=s.len())
        .rev()
        .filter(|&end| s.is_char_boundary(end))
        .find_map(|end| {
            let prefix = &s[..end];
            let plain = prefix
                .bytes()
                .all(|b| b.is_ascii_digit() || b".+-eE".contains(&b));
            if plain {
                prefix.parse::<f64>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(raw: &str) -> Option<String> {
        CommandLine::parse(raw).host
    }

    #[test]
    fn empty_command_line_is_default() {
        assert_eq!(CommandLine::parse(""), CommandLine::default());
    }

    #[test]
    fn bare_host_is_the_target() {
        assert_eq!(host("github.com"), Some("github.com".into()));
    }

    #[test]
    fn host_after_options_is_the_target() {
        let c = CommandLine::parse("-i 2.5 -s 100 -m 10 -n google.com");
        assert_eq!(c.host.as_deref(), Some("google.com"));
        assert_eq!(c.interval_secs, Some(2.5));
        assert_eq!(c.ping_size, Some(100));
        assert_eq!(c.max_lru, Some(10));
        assert!(c.numeric);
    }

    #[test]
    fn long_options_are_recognised() {
        let c = CommandLine::parse("--interval 0.5 --size 32 --maxLRU 5 --numeric example.org");
        assert_eq!(c.interval_secs, Some(0.5));
        assert_eq!(c.ping_size, Some(32));
        assert_eq!(c.max_lru, Some(5));
        assert!(c.numeric);
        assert_eq!(c.host.as_deref(), Some("example.org"));
    }

    #[test]
    fn help_short_and_long() {
        assert!(CommandLine::parse("-h").help);
        assert!(CommandLine::parse("--help").help);
        assert!(!CommandLine::parse("host").help);
    }

    #[test]
    fn trailing_option_means_no_host() {
        assert_eq!(host("-n"), None);
        assert_eq!(host("google.com -n"), None);
    }

    #[test]
    fn trailing_option_value_is_not_mistaken_for_host() {
        assert_eq!(host("-i 1"), None);
        assert_eq!(host("google.com -i 1"), None);
    }

    #[test]
    fn numeric_flag_directly_before_host_is_allowed() {
        assert_eq!(host("--numeric 1.2.3.4"), Some("1.2.3.4".into()));
    }

    #[test]
    fn extra_spaces_are_tolerated_at_the_end() {
        assert_eq!(host("github.com   "), Some("github.com".into()));
    }

    #[test]
    fn upstream_quirk_double_space_before_host_hides_it() {
        // The "previous token" scan hits a space immediately and sees an empty argument.
        assert_eq!(host("-n  github.com"), None);
    }

    #[test]
    fn numeric_values_follow_c_atoi_atof() {
        let c = CommandLine::parse("-s 12abc -i x -m -3 h");
        assert_eq!(c.ping_size, Some(12));
        assert_eq!(c.interval_secs, Some(0.0));
        assert_eq!(c.max_lru, Some(-3));
    }

    #[test]
    fn option_without_value_reads_as_zero() {
        // Upstream appends a space to the command line, so a bare "-s" matches "-s ".
        assert_eq!(CommandLine::parse("-s").ping_size, Some(0));
        assert_eq!(CommandLine::parse("-s").host, None);
    }
}

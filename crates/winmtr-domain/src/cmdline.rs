// SPDX-License-Identifier: GPL-2.0-only
//! Upstream command-line grammar (`WinMTRMain::ParseCommandLineParams`).
//!
//! Upstream does not tokenize: it searches the raw command line for
//! `"--name "` / `"-x "` substrings and takes the last token as the host
//! under a hand-written rule. Those semantics are reproduced exactly.

use crate::cparse::{atof, atoi};
use crate::ip_version::IpVersion;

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
    /// `-4`/`--ipv4` or `-6`/`--ipv6` (not in upstream). Both or neither: `None`.
    pub ip_version: Option<IpVersion>,
    /// `-c`/`--count`: probes per hop for the command-line report (not in upstream).
    pub count: Option<i32>,
    /// `-z`/`--aslookup`: show the AS of each hop (not in upstream; mtr's `-z`).
    pub as_lookup: bool,
    /// `-f`/`--first-ttl`: the first hop to probe (not in upstream; mtr's `-f`).
    pub first_hop: Option<i32>,
    /// `-P`/`--tcp-port`: also reach the target over TCP on this port (not in upstream).
    pub tcp_port: Option<i32>,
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
            return Self { help: true, ..Self::default() };
        }
        Self {
            help: false,
            host: host_name(cmd.as_bytes()),
            interval_secs: find_option(&cmd, "interval", 'i').map(|v| atof(&v)),
            ping_size: find_option(&cmd, "size", 's').map(|v| atoi(&v)),
            max_lru: find_option(&cmd, "maxLRU", 'm').map(|v| atoi(&v)),
            numeric: find_option(&cmd, "numeric", 'n').is_some(),
            ip_version: match (
                find_option(&cmd, "ipv4", '4').is_some(),
                find_option(&cmd, "ipv6", '6').is_some(),
            ) {
                (true, false) => Some(IpVersion::V4),
                (false, true) => Some(IpVersion::V6),
                _ => None,
            },
            count: find_option(&cmd, "count", 'c').map(|v| atoi(&v)),
            as_lookup: find_option(&cmd, "aslookup", 'z').is_some(),
            first_hop: find_option(&cmd, "first-ttl", 'f').map(|v| atoi(&v)),
            tcp_port: find_option(&cmd, "tcp-port", 'P').map(|v| atoi(&v)),
        }
    }
}

/// Upstream `GetParamValue`: finds `"--long "` (else `"-s "`) anywhere and
/// returns the token after it.
fn find_option(cmd: &str, long: &str, short: char) -> Option<String> {
    let start = cmd.find(&format!("--{long} ")).or_else(|| cmd.find(&format!("-{short} ")))?;
    let rest = &cmd[start..];
    let after_flag = rest.find(' ').map_or("", |i| &rest[i..]);
    let value = after_flag.trim_start_matches(' ');
    Some(value.split(' ').next().unwrap_or("").to_owned())
}

/// Options that take no value, so a host may follow them.
const FLAGS: [&[u8]; 8] = [b"-n", b"--numeric", b"-4", b"-6", b"--ipv4", b"--ipv6", b"-z", b"--aslookup"];

/// Upstream `GetHostNameParamValue`: the last token is the host unless it
/// starts with `-`, or the token before it is an option that takes a value
/// (anything but the flags `-n`/`--numeric` and, new here, `-4`/`-6`/`--ipv4`/`--ipv6`/`-z`/`--aslookup`).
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
        Some(b'-') => FLAGS.contains(&previous.as_slice()),
        Some(_) => true,
    };
    accepts_host.then_some(name)
}

#[cfg(test)]
#[allow(clippy::float_cmp)] // exact values are intended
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
    fn ip_version_flags() {
        assert_eq!(CommandLine::parse("-4 example.org").ip_version, Some(IpVersion::V4));
        assert_eq!(CommandLine::parse("--ipv6 example.org").ip_version, Some(IpVersion::V6));
        assert_eq!(CommandLine::parse("-4 -6 example.org").ip_version, None);
        assert_eq!(CommandLine::parse("example.org").ip_version, None);
    }

    #[test]
    fn host_may_follow_an_ip_version_flag() {
        assert_eq!(host("-6 example.org"), Some("example.org".into()));
        assert_eq!(host("-n --ipv4 example.org"), Some("example.org".into()));
    }

    #[test]
    fn as_lookup_flag_and_host_after_it() {
        let c = CommandLine::parse("-z example.org");
        assert!(c.as_lookup);
        assert_eq!(c.host.as_deref(), Some("example.org"));
        assert!(CommandLine::parse("--aslookup -n h").as_lookup);
        assert!(!CommandLine::parse("h").as_lookup);
    }

    #[test]
    fn count_option() {
        let c = CommandLine::parse("-c 5 example.org");
        assert_eq!((c.count, c.host.as_deref()), (Some(5), Some("example.org")));
        assert_eq!(CommandLine::parse("--count 3 -n h").count, Some(3));
        assert_eq!(CommandLine::parse("h").count, None);
    }

    #[test]
    fn first_ttl_option() {
        let c = CommandLine::parse("-f 3 example.org");
        assert_eq!((c.first_hop, c.host.as_deref()), (Some(3), Some("example.org")));
        assert_eq!(CommandLine::parse("--first-ttl 4 -n h").first_hop, Some(4));
        assert_eq!(CommandLine::parse("h").first_hop, None);
    }

    #[test]
    fn tcp_port_takes_a_value_and_the_host_follows() {
        let c = CommandLine::parse("-P 443 example.org");
        assert_eq!((c.tcp_port, c.host.as_deref()), (Some(443), Some("example.org")));
        assert_eq!(CommandLine::parse("--tcp-port 80 -n h").tcp_port, Some(80));
        assert_eq!(CommandLine::parse("h").tcp_port, None);
    }

    #[test]
    fn ipv6_literal_is_a_host() {
        assert_eq!(host("-6 2001:db8::1"), Some("2001:db8::1".into()));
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

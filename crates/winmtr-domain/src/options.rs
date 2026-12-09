// SPDX-License-Identifier: GPL-2.0-only
//! User options (upstream Options dialog, `HKCU\Software\WinMTR\Config`).

use std::fmt;

use crate::cmdline::CommandLine;
use crate::ip_version::IpVersion;

/// Largest payload upstream can send (its request buffer is 8192 bytes).
pub const MAX_PING_SIZE: u16 = 8192;
/// Bounds accepted for the LRU history length.
pub const MAX_LRU_RANGE: std::ops::RangeInclusive<u32> = 1..=10_000;

/// Validated options. Construct with [`Options::new`]; invalid values cannot exist.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    interval_ms: u32,
    ping_size: u16,
    max_lru: u32,
    resolve_names: bool,
    ip_version: IpVersion,
    as_lookup: bool,
}

/// Why a value was rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum OptionsError {
    Interval(f64),
    PingSize(i64),
    MaxLru(i64),
}

impl fmt::Display for OptionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interval(v) => {
                write!(f, "Interval must be between 0 and 3600 seconds (got {v}).")
            }
            Self::PingSize(v) => {
                write!(f, "Ping size must be between 0 and {MAX_PING_SIZE} bytes (got {v}).")
            }
            Self::MaxLru(v) => write!(
                f,
                "Max. hosts in LRU list must be between {} and {} (got {v}).",
                MAX_LRU_RANGE.start(),
                MAX_LRU_RANGE.end()
            ),
        }
    }
}

impl std::error::Error for OptionsError {}

impl Default for Options {
    /// Upstream defaults: 1.0 s interval, 64 bytes, 128 LRU hosts, resolve names;
    /// automatic IP version (IPv4 first, as upstream); no AS lookup.
    fn default() -> Self {
        Self {
            interval_ms: 1000,
            ping_size: 64,
            max_lru: 128,
            resolve_names: true,
            ip_version: IpVersion::Auto,
            as_lookup: false,
        }
    }
}

impl Options {
    /// Validates raw values into options.
    ///
    /// # Errors
    /// Returns the first field that is out of range.
    pub fn new(
        interval_secs: f64,
        ping_size: i64,
        max_lru: i64,
        resolve_names: bool,
    ) -> Result<Self, OptionsError> {
        if !(0.0..=3600.0).contains(&interval_secs) {
            return Err(OptionsError::Interval(interval_secs));
        }
        let ping_size = u16::try_from(ping_size)
            .ok()
            .filter(|s| *s <= MAX_PING_SIZE)
            .ok_or(OptionsError::PingSize(ping_size))?;
        let max_lru = u32::try_from(max_lru)
            .ok()
            .filter(|m| MAX_LRU_RANGE.contains(m))
            .ok_or(OptionsError::MaxLru(max_lru))?;
        // Upstream stores `(DWORD)(interval * 1000)`, i.e. truncation to whole ms.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let interval_ms = (interval_secs * 1000.0) as u32;
        Ok(Self {
            interval_ms,
            ping_size,
            max_lru,
            resolve_names,
            ip_version: IpVersion::Auto,
            as_lookup: false,
        })
    }

    /// Builds options from the registry representation (interval in ms).
    ///
    /// # Errors
    /// Returns the first field that is out of range.
    pub fn from_stored(
        interval_ms: u32,
        ping_size: i64,
        max_lru: i64,
        resolve_names: bool,
    ) -> Result<Self, OptionsError> {
        let mut o = Self::new(1.0, ping_size, max_lru, resolve_names)?;
        if interval_ms > 3_600_000 {
            return Err(OptionsError::Interval(f64::from(interval_ms) / 1000.0));
        }
        o.interval_ms = interval_ms;
        Ok(o)
    }

    pub fn interval_ms(&self) -> u32 {
        self.interval_ms
    }
    /// Interval in seconds, as shown in the Options dialog.
    pub fn interval_secs(&self) -> f64 {
        f64::from(self.interval_ms) / 1000.0
    }
    pub fn ping_size(&self) -> u16 {
        self.ping_size
    }
    pub fn max_lru(&self) -> u32 {
        self.max_lru
    }
    pub fn resolve_names(&self) -> bool {
        self.resolve_names
    }
    pub fn ip_version(&self) -> IpVersion {
        self.ip_version
    }

    /// Whether hop addresses are looked up in Team Cymru's IP-to-ASN service.
    /// Off by default: it sends each public hop address out as a DNS query.
    pub fn as_lookup(&self) -> bool {
        self.as_lookup
    }

    #[must_use]
    pub fn with_as_lookup(self, as_lookup: bool) -> Self {
        Self { as_lookup, ..self }
    }

    /// The same options tracing over `ip_version`.
    #[must_use]
    pub fn with_ip_version(self, ip_version: IpVersion) -> Self {
        Self { ip_version, ..self }
    }

    /// The Options dialog's text for the interval field (`%.1f`).
    pub fn interval_text(&self) -> String {
        format!("{:.1}", self.interval_secs())
    }

    /// Applies command-line values over stored ones (upstream `has*FromCmdLine`).
    /// Invalid command-line values are ignored and the stored value is kept.
    #[must_use]
    pub fn with_overrides(self, cmd: &CommandLine) -> Self {
        // Validate each overridden field on its own, against otherwise-default values.
        let d = Self::default();
        let (size, lru) = (d.ping_size.into(), d.max_lru.into());
        let mut o = self;
        if let Some(n) = cmd.interval_secs.and_then(|v| Self::new(v, size, lru, true).ok()) {
            o.interval_ms = n.interval_ms;
        }
        if let Some(n) = cmd.ping_size.and_then(|v| Self::new(1.0, v.into(), lru, true).ok()) {
            o.ping_size = n.ping_size;
        }
        if let Some(n) = cmd.max_lru.and_then(|v| Self::new(1.0, size, v.into(), true).ok()) {
            o.max_lru = n.max_lru;
        }
        if cmd.numeric {
            o.resolve_names = false;
        }
        if let Some(v) = cmd.ip_version {
            o.ip_version = v;
        }
        if cmd.as_lookup {
            o.as_lookup = true;
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_upstream() {
        let o = Options::default();
        assert_eq!((o.interval_ms(), o.ping_size(), o.max_lru(), o.resolve_names()), (1000, 64, 128, true));
        assert_eq!(o.interval_text(), "1.0");
        assert_eq!(o.ip_version(), IpVersion::Auto);
        assert!(!o.as_lookup());
    }

    #[test]
    fn command_line_turns_as_lookup_on() {
        assert!(Options::default().with_overrides(&CommandLine::parse("-z host")).as_lookup());
        let on = Options::default().with_as_lookup(true);
        assert!(on.with_overrides(&CommandLine::parse("host")).as_lookup());
    }

    #[test]
    fn interval_is_kept_in_whole_milliseconds_like_the_registry() {
        let o = Options::new(0.5, 64, 128, true).unwrap();
        assert_eq!(o.interval_ms(), 500);
        assert_eq!(o.interval_text(), "0.5");
        assert_eq!(Options::new(1.0009, 64, 128, true).unwrap().interval_ms(), 1000);
    }

    #[test]
    fn stored_milliseconds_round_trip_exactly() {
        for ms in [0, 1, 999, 4349, 3_600_000] {
            assert_eq!(Options::from_stored(ms, 64, 128, true).unwrap().interval_ms(), ms);
        }
        assert!(Options::from_stored(3_600_001, 64, 128, true).is_err());
    }

    #[test]
    fn rejects_out_of_range_values() {
        assert_eq!(Options::new(-1.0, 64, 128, true), Err(OptionsError::Interval(-1.0)));
        assert!(matches!(Options::new(f64::NAN, 64, 128, true), Err(OptionsError::Interval(_))));
        assert_eq!(Options::new(1.0, 8193, 128, true), Err(OptionsError::PingSize(8193)));
        assert_eq!(Options::new(1.0, -1, 128, true), Err(OptionsError::PingSize(-1)));
        assert_eq!(Options::new(1.0, 64, 0, true), Err(OptionsError::MaxLru(0)));
    }

    #[test]
    fn accepts_boundaries() {
        assert!(Options::new(0.0, 0, 1, false).is_ok());
        assert!(Options::new(3600.0, 8192, 10_000, true).is_ok());
    }

    #[test]
    fn command_line_overrides_stored_values() {
        let stored = Options::new(2.0, 100, 50, true).unwrap();
        let cmd = CommandLine::parse("-i 0.5 -s 32 -m 7 -n host");
        let o = stored.with_overrides(&cmd);
        assert_eq!((o.interval_ms(), o.ping_size(), o.max_lru(), o.resolve_names()), (500, 32, 7, false));
    }

    #[test]
    fn command_line_ip_version_overrides_stored_one() {
        let stored = Options::default().with_ip_version(IpVersion::V4);
        assert_eq!(stored.with_overrides(&CommandLine::parse("-6 host")).ip_version(), IpVersion::V6);
        assert_eq!(stored.with_overrides(&CommandLine::parse("host")).ip_version(), IpVersion::V4);
    }

    #[test]
    fn absent_or_invalid_command_line_values_keep_stored_ones() {
        let stored = Options::new(2.0, 100, 50, true).unwrap();
        let o = stored.with_overrides(&CommandLine::parse("-s 99999 host"));
        assert_eq!(o, stored);
    }
}

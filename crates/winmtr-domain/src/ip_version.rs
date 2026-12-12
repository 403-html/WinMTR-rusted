// SPDX-License-Identifier: GPL-2.0-only
//! Which IP version to trace over. Upstream WinMTR is IPv4 only.

use std::fmt;
use std::net::IpAddr;

/// The address family a trace uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IpVersion {
    /// IPv4 when the host has an IPv4 address, otherwise IPv6. Hosts that
    /// worked in WinMTR keep tracing over IPv4.
    #[default]
    Auto,
    V4,
    V6,
}

impl IpVersion {
    /// All choices, in the order the Options dialog lists them.
    pub const ALL: [Self; 3] = [Self::Auto, Self::V4, Self::V6];

    /// Picks the address to trace among those a host resolved to
    /// (in resolver order), or `None` when none has the wanted family.
    pub fn pick(self, addrs: &[IpAddr]) -> Option<IpAddr> {
        let first = |v4: bool| addrs.iter().copied().find(|a| a.is_ipv4() == v4);
        match self {
            Self::Auto => first(true).or_else(|| first(false)),
            Self::V4 => first(true),
            Self::V6 => first(false),
        }
    }

    /// Registry representation (`IPVersion`: 0, 4 or 6).
    pub fn stored(self) -> u32 {
        match self {
            Self::Auto => 0,
            Self::V4 => 4,
            Self::V6 => 6,
        }
    }

    /// Parses the registry representation; `None` for unknown values.
    pub fn from_stored(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Auto),
            4 => Some(Self::V4),
            6 => Some(Self::V6),
            _ => None,
        }
    }
}

impl fmt::Display for IpVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Auto => "Automatic",
            Self::V4 => "IPv4",
            Self::V6 => "IPv6",
        })
    }
}

/// `addrs` without repeats, first occurrences in their order.
/// (`Vec::dedup` only drops repeats that sit side by side.)
pub fn unique_in_order(mut addrs: Vec<IpAddr>) -> Vec<IpAddr> {
    let mut seen = std::collections::HashSet::new();
    addrs.retain(|a| seen.insert(*a));
    addrs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_are_dropped_wherever_they_are_keeping_first_order() {
        let (a, b) = (IpAddr::from([192, 0, 2, 1]), IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]));
        // getaddrinfo can list an address once per socket type, not side by side.
        assert_eq!(unique_in_order(vec![a, b, a, b, a]), vec![a, b]);
        assert_eq!(unique_in_order(vec![b, a]), vec![b, a]);
    }
    use std::net::{Ipv4Addr, Ipv6Addr};

    const V4: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    const V6: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1));

    #[test]
    fn auto_prefers_ipv4_even_when_ipv6_comes_first() {
        assert_eq!(IpVersion::Auto.pick(&[V6, V4]), Some(V4));
    }

    #[test]
    fn auto_falls_back_to_ipv6() {
        assert_eq!(IpVersion::Auto.pick(&[V6]), Some(V6));
    }

    #[test]
    fn forced_family_takes_only_that_family() {
        assert_eq!(IpVersion::V4.pick(&[V6, V4]), Some(V4));
        assert_eq!(IpVersion::V6.pick(&[V4, V6]), Some(V6));
        assert_eq!(IpVersion::V4.pick(&[V6]), None);
        assert_eq!(IpVersion::V6.pick(&[V4]), None);
    }

    #[test]
    fn nothing_resolved_picks_nothing() {
        assert_eq!(IpVersion::Auto.pick(&[]), None);
    }

    #[test]
    fn stored_value_round_trips_and_rejects_unknown() {
        for v in IpVersion::ALL {
            assert_eq!(IpVersion::from_stored(v.stored()), Some(v));
        }
        assert_eq!(IpVersion::from_stored(5), None);
    }
}

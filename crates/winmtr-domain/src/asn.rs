// SPDX-License-Identifier: GPL-2.0-only
//! Autonomous system (network owner) of a hop, from Team Cymru's IP-to-ASN
//! DNS service (<https://www.team-cymru.com/ip-asn-mapping>). Not in upstream
//! WinMTR; requested in White-Tiger/WinMTR#27.
//!
//! Two TXT queries per address:
//! - `4.3.2.1.origin.asn.cymru.com` (IPv6: nibbles under `origin6.asn.cymru.com`)
//!   answers `"13335 | 1.1.1.0/24 | AU | apnic | 2011-08-11"`;
//! - `AS13335.asn.cymru.com` answers
//!   `"13335 | US | arin | 2010-07-14 | CLOUDFLARENET - Cloudflare, Inc., US"`.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::untrusted;

/// Longest owner kept; registry descriptions are far shorter.
pub const MAX_OWNER_CHARS: usize = 128;

/// The network a hop belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsInfo {
    pub number: u32,
    /// Registry description, e.g. `CLOUDFLARENET - Cloudflare, Inc., US`.
    pub owner: Option<String>,
}

impl AsInfo {
    /// `AS13335`, as mtr shows it.
    pub fn label(&self) -> String {
        format!("AS{}", self.number)
    }

    /// `AS13335 CLOUDFLARENET - Cloudflare, Inc., US`, or just the number.
    pub fn full(&self) -> String {
        match &self.owner {
            Some(owner) => format!("AS{} {owner}", self.number),
            None => self.label(),
        }
    }
}

/// True for addresses that can belong to a public AS. Private, loopback,
/// link-local and similar addresses are never sent to the service.
pub fn is_public(addr: IpAddr) -> bool {
    match addr {
        IpAddr::V4(a) => is_public_v4(a),
        IpAddr::V6(a) => is_public_v6(a),
    }
}

fn is_public_v4(a: Ipv4Addr) -> bool {
    let [b0, b1, ..] = a.octets();
    let shared = b0 == 100 && (64..128).contains(&b1); // 100.64.0.0/10
    let benchmarking = b0 == 198 && (b1 == 18 || b1 == 19); // 198.18.0.0/15
    !(a.is_private()
        || a.is_loopback()
        || a.is_link_local()
        || a.is_unspecified()
        || a.is_broadcast()
        || a.is_documentation()
        || a.is_multicast()
        || shared
        || benchmarking
        || b0 == 0
        || b0 >= 240)
}

fn is_public_v6(a: Ipv6Addr) -> bool {
    // IPv4 inside IPv6: mapped and compatible (::/96), 6to4 and NAT64.
    if let Some(v4) = a.to_ipv4() {
        return is_public_v4(v4);
    }
    let (seg, o) = (a.segments(), a.octets());
    if seg[0] == 0x2002 {
        return is_public_v4(Ipv4Addr::new(o[2], o[3], o[4], o[5]));
    }
    if seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_public_v4(Ipv4Addr::new(o[12], o[13], o[14], o[15]));
    }
    let s0 = seg[0];
    let unique_local = (s0 & 0xfe00) == 0xfc00; // fc00::/7
    let link_local = (s0 & 0xffc0) == 0xfe80; // fe80::/10
    let site_local = (s0 & 0xffc0) == 0xfec0; // fec0::/10, deprecated
    let local_nat64 = s0 == 0x64 && seg[1] == 0xff9b && seg[2] == 1; // 64:ff9b:1::/48
    let documentation = s0 == 0x2001 && seg[1] == 0xdb8;
    !(a.is_loopback()
        || a.is_unspecified()
        || a.is_multicast()
        || unique_local
        || link_local
        || site_local
        || local_nat64
        || documentation)
}

/// The TXT name to ask for `addr`'s origin AS; `None` for non-public addresses.
pub fn origin_query(addr: IpAddr) -> Option<String> {
    if !is_public(addr) {
        return None;
    }
    // An IPv4-mapped address (::ffff:a.b.c.d) is an IPv4 host: ask for that.
    let addr = match addr {
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or(addr, IpAddr::V4),
        IpAddr::V4(_) => addr,
    };
    Some(match addr {
        IpAddr::V4(a) => {
            let [a, b, c, d] = a.octets();
            format!("{d}.{c}.{b}.{a}.origin.asn.cymru.com")
        }
        IpAddr::V6(a) => {
            let mut name = String::with_capacity(72 + 22);
            for byte in a.octets().iter().rev() {
                let _ = write!(name, "{:x}.{:x}.", byte & 0x0f, byte >> 4);
            }
            name.push_str("origin6.asn.cymru.com");
            name
        }
    })
}

/// The origin AS from an origin TXT answer. With several origins
/// (`"13335 209242 | ..."`) the first is taken.
pub fn parse_origin(txt: &str) -> Option<u32> {
    txt.split('|').next()?.split_whitespace().next()?.parse().ok()
}

/// The TXT name to ask for AS `number`'s description.
pub fn owner_query(number: u32) -> String {
    format!("AS{number}.asn.cymru.com")
}

/// The description (last field) from an AS TXT answer.
pub fn parse_owner(txt: &str) -> Option<String> {
    let fields: Vec<&str> = txt.split('|').map(str::trim).collect();
    if fields.len() < 5 {
        return None;
    }
    let owner = untrusted::clean(fields.last()?, MAX_OWNER_CHARS);
    (!owner.is_empty()).then_some(owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv4_mapped_ipv6_hop_is_asked_as_ipv4() {
        let mapped: IpAddr = "::ffff:1.1.1.1".parse().unwrap();
        assert_eq!(origin_query(mapped).as_deref(), Some("1.1.1.1.origin.asn.cymru.com"));
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn ipv4_origin_query_reverses_the_octets() {
        assert_eq!(origin_query(ip("1.1.1.1")).as_deref(), Some("1.1.1.1.origin.asn.cymru.com"));
        assert_eq!(origin_query(ip("8.8.4.4")).as_deref(), Some("4.4.8.8.origin.asn.cymru.com"));
        assert_eq!(origin_query(ip("62.233.1.2")).as_deref(), Some("2.1.233.62.origin.asn.cymru.com"));
    }

    #[test]
    fn ipv6_origin_query_reverses_the_nibbles() {
        assert_eq!(
            origin_query(ip("2606:4700:4700::1111")).as_deref(),
            Some("1.1.1.1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.7.4.0.0.7.4.6.0.6.2.origin6.asn.cymru.com")
        );
    }

    #[test]
    fn private_and_special_addresses_are_never_asked_about() {
        for a in [
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "127.0.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "192.0.2.1",
            "::1",
            "fe80::1",
            "fd00::1",
            "2001:db8::1",
            "::ffff:192.168.1.1",
        ] {
            assert_eq!(origin_query(ip(a)), None, "{a}");
        }
        assert!(is_public(ip("::ffff:1.1.1.1")));
    }

    #[test]
    fn private_addresses_inside_ipv6_wrappers_are_never_asked_about() {
        for a in [
            "198.18.0.1",
            "198.19.255.1",
            "2002:c0a8:101::1",
            "64:ff9b::c0a8:101",
            "64:ff9b:1::1",
            "fec0::1",
            "::192.168.1.1",
        ] {
            assert_eq!(origin_query(ip(a)), None, "{a}");
        }
        assert!(is_public(ip("2002:0101:0101::1")));
        assert!(is_public(ip("64:ff9b::101:101")));
    }

    #[test]
    fn origin_answer_gives_the_first_as() {
        assert_eq!(parse_origin("13335 | 1.1.1.0/24 | AU | apnic | 2011-08-11"), Some(13335));
        assert_eq!(parse_origin("15169 36040 | 8.8.8.0/24 | US | arin |"), Some(15169));
        assert_eq!(parse_origin("garbage"), None);
        assert_eq!(parse_origin(""), None);
    }

    #[test]
    fn owner_answer_gives_the_description() {
        assert_eq!(
            parse_owner("13335 | US | arin | 2010-07-14 | CLOUDFLARENET - Cloudflare, Inc., US").as_deref(),
            Some("CLOUDFLARENET - Cloudflare, Inc., US")
        );
        assert_eq!(parse_owner("13335 | US | arin | 2010-07-14 | "), None);
        assert_eq!(parse_owner("13335"), None);
    }

    #[test]
    fn owner_answer_loses_control_and_bidi_characters_and_is_cut() {
        assert_eq!(
            parse_owner("1 | US | arin | 2010-07-14 | EVIL\r\nAS2 GOOD\u{1b}[31m\u{2066}").as_deref(),
            Some("EVILAS2 GOOD[31m")
        );
        let long = format!("1 | US | arin | 2010-07-14 | {}", "x".repeat(500));
        assert_eq!(parse_owner(&long).map(|o| o.len()), Some(MAX_OWNER_CHARS));
    }

    #[test]
    fn owner_query_and_labels() {
        assert_eq!(owner_query(13335), "AS13335.asn.cymru.com");
        let info = AsInfo { number: 13335, owner: Some("CLOUDFLARENET - Cloudflare, Inc., US".into()) };
        assert_eq!(info.label(), "AS13335");
        assert_eq!(info.full(), "AS13335 CLOUDFLARENET - Cloudflare, Inc., US");
        assert_eq!(AsInfo { number: 1, owner: None }.full(), "AS1");
    }
}

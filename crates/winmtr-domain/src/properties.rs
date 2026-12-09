// SPDX-License-Identifier: GPL-2.0-only
//! "Host properties" dialog content (upstream `WinMTRDialog::OnDblclkList`
//! + `WinMTRProperties::OnInitDialog`).

use crate::hop::Hop;

/// All texts shown in the dialog, already formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProperties {
    pub name: String,
    pub ip: String,
    pub comment: String,
    pub loss: String,
    pub sent: String,
    pub received: String,
    pub last: String,
    pub best: String,
    pub average: String,
    pub worst: String,
}

impl HostProperties {
    pub fn from_hop(hop: &Hop) -> Self {
        let ms = |v: u32| format!("{:.1}", f64::from(v));
        let Some(addr) = hop.address() else {
            return Self {
                name: String::new(),
                ip: String::new(),
                comment: hop.display_name(),
                loss: "0".into(),
                sent: "0".into(),
                received: "0".into(),
                last: ms(0),
                best: ms(0),
                average: ms(0),
                worst: ms(0),
            };
        };
        let s = hop.stats();
        Self {
            name: hop.display_name(),
            ip: addr.to_string(),
            comment: hop
                .as_info()
                .map_or_else(|| "Host alive.".into(), |a| format!("Host alive. {}", a.full())),
            loss: s.loss_percent().to_string(),
            sent: s.sent().to_string(),
            received: s.received().to_string(),
            last: ms(s.last_ms()),
            best: ms(s.best_ms()),
            average: ms(s.avg_ms()),
            worst: ms(s.worst_ms()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::{IcmpError, ProbeOutcome};
    use crate::table::{HopTable, Ttl};
    use std::net::IpAddr;

    fn table() -> (HopTable, Ttl) {
        (HopTable::new(IpAddr::from([9, 9, 9, 9])), Ttl::new(1).unwrap())
    }

    #[test]
    fn alive_hop_shows_name_ip_and_one_decimal_times() {
        let (mut t, ttl) = table();
        let from = IpAddr::from([10, 0, 0, 1]);
        t.record(ttl, ProbeOutcome::Reply { from, rtt_ms: 3 });
        t.record(ttl, ProbeOutcome::NoReply);
        t.record(ttl, ProbeOutcome::Reply { from, rtt_ms: 8 });
        t.set_label(ttl, "gw.example");
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!(
            p,
            HostProperties {
                name: "gw.example".into(),
                ip: "10.0.0.1".into(),
                comment: "Host alive.".into(),
                loss: "34".into(),
                sent: "3".into(),
                received: "2".into(),
                last: "8.0".into(),
                best: "3.0".into(),
                average: "5.0".into(),
                worst: "8.0".into(),
            }
        );
    }

    #[test]
    fn hop_without_address_shows_its_label_as_comment_and_zeroes() {
        let (mut t, ttl) = table();
        t.record(ttl, ProbeOutcome::Error(IcmpError::BadRoute));
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!((p.name.as_str(), p.ip.as_str(), p.comment.as_str()), ("", "", "Bad route."));
        assert_eq!((p.loss.as_str(), p.sent.as_str(), p.received.as_str()), ("0", "0", "0"));
        assert_eq!(
            (p.last.as_str(), p.best.as_str(), p.average.as_str(), p.worst.as_str()),
            ("0.0", "0.0", "0.0", "0.0")
        );
    }
}

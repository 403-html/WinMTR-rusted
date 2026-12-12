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
    pub stdev: String,
    pub jitter_avg: String,
    pub jitter_max: String,
}

impl HostProperties {
    pub fn from_hop(hop: &Hop) -> Self {
        let ms = |us: u32| format!("{:.1}", f64::from(us) / 1000.0);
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
                stdev: ms(0),
                jitter_avg: ms(0),
                jitter_max: ms(0),
            };
        };
        let s = hop.stats();
        Self {
            name: hop.display_name(),
            ip: addr.to_string(),
            comment: match (hop.last_error(), hop.as_info()) {
                (Some(err), _) => err.message().into(),
                (None, None) => "Host alive.".into(),
                (None, Some(a)) => format!("Host alive. {}", a.full()),
            },
            loss: s.loss_percent().to_string(),
            sent: s.sent().to_string(),
            received: s.received().to_string(),
            last: ms(s.last_us()),
            best: ms(s.best_us()),
            average: ms(s.avg_us()),
            worst: ms(s.worst_us()),
            stdev: ms(s.stdev_us()),
            jitter_avg: ms(s.jitter_avg_us()),
            jitter_max: ms(s.jitter_max_us()),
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
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 3_000 });
        t.record(ttl, ProbeOutcome::NoReply);
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 8_000 });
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
                average: "5.5".into(),
                worst: "8.0".into(),
                stdev: "3.5".into(),
                jitter_avg: "5.0".into(),
                jitter_max: "5.0".into(),
            }
        );
    }

    #[test]
    fn times_show_tenths_of_a_millisecond() {
        let (mut t, ttl) = table();
        let from = IpAddr::from([10, 0, 0, 1]);
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 420 });
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 1_250 });
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!(
            (p.last.as_str(), p.best.as_str(), p.average.as_str(), p.worst.as_str()),
            ("1.2", "0.4", "0.8", "1.2")
        );
    }

    #[test]
    fn spread_of_times_shows_standard_deviation_and_jitter() {
        let (mut t, ttl) = table();
        let from = IpAddr::from([10, 0, 0, 1]);
        for us in [10_000, 30_000, 20_000] {
            t.record(ttl, ProbeOutcome::Reply { from, rtt_us: us });
        }
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!(
            (p.stdev.as_str(), p.jitter_avg.as_str(), p.jitter_max.as_str()),
            ("10.0", "15.0", "20.0")
        );
    }

    #[test]
    fn router_reporting_an_error_shows_the_error_as_comment() {
        let (mut t, ttl) = table();
        let from = Some(IpAddr::from([10, 0, 0, 1]));
        t.record(ttl, ProbeOutcome::Error { err: IcmpError::DestinationNetUnreachable, from });
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!(p.ip, "10.0.0.1");
        assert_eq!(p.comment, "Destination network unreachable.");
    }

    #[test]
    fn hop_without_address_shows_its_label_as_comment_and_zeroes() {
        let (mut t, ttl) = table();
        t.record(ttl, ProbeOutcome::error(IcmpError::BadRoute));
        let p = HostProperties::from_hop(t.hop(ttl));
        assert_eq!((p.name.as_str(), p.ip.as_str(), p.comment.as_str()), ("", "", "Bad route."));
        assert_eq!((p.loss.as_str(), p.sent.as_str(), p.received.as_str()), ("0", "0", "0"));
        assert_eq!(
            (p.last.as_str(), p.best.as_str(), p.average.as_str(), p.worst.as_str()),
            ("0.0", "0.0", "0.0", "0.0")
        );
    }
}

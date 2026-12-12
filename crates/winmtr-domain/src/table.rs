// SPDX-License-Identifier: GPL-2.0-only
//! The table of hops for one trace and the "how many hops to show" rule.

use std::net::IpAddr;

use crate::asn::AsInfo;
use crate::hop::Hop;
use crate::outcome::ProbeOutcome;

/// Upstream traces TTL 1..=30 (`MAX_HOPS`).
pub const MAX_TTL: u8 = 30;
/// Number of hop slots in a table.
pub const MAX_HOPS: usize = MAX_TTL as usize;

/// A time-to-live value in `1..=MAX_HOPS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ttl(u8);

impl Ttl {
    /// TTL 1, where traces start by default.
    pub const FIRST: Ttl = Ttl(1);

    /// Returns `None` outside `1..=MAX_HOPS`.
    pub fn new(value: u8) -> Option<Self> {
        (1..=MAX_TTL).contains(&value).then_some(Self(value))
    }
    pub fn get(self) -> u8 {
        self.0
    }
    /// All TTLs a trace probes, in order.
    pub fn all() -> impl Iterator<Item = Ttl> {
        (1..=MAX_TTL).map(Ttl)
    }
    fn index(self) -> usize {
        usize::from(self.0) - 1
    }
}

/// All hops of one trace towards `target`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HopTable {
    target: IpAddr,
    first: Ttl,
    hops: Vec<Hop>,
}

impl HopTable {
    pub fn new(target: IpAddr) -> Self {
        Self { target, first: Ttl::FIRST, hops: vec![Hop::default(); MAX_HOPS] }
    }

    /// A table whose trace starts at `first`: hops before it are not shown.
    #[must_use]
    pub fn starting_at(self, first: Ttl) -> Self {
        Self { first, ..self }
    }

    /// The first TTL that is probed and shown.
    pub fn first_hop(&self) -> Ttl {
        self.first
    }

    pub fn target(&self) -> IpAddr {
        self.target
    }

    pub fn hop(&self, ttl: Ttl) -> &Hop {
        &self.hops[ttl.index()]
    }

    /// Folds one probe outcome into the hop (upstream `TraceThread` body).
    pub fn record(&mut self, ttl: Ttl, outcome: ProbeOutcome) {
        let hop = &mut self.hops[ttl.index()];
        hop.stats_mut().record_sent();
        match outcome {
            ProbeOutcome::Reply { from, rtt_us } => {
                hop.stats_mut().record_reply(rtt_us);
                hop.discover_address(from);
                hop.set_last_error(None);
            }
            ProbeOutcome::Error { err, from } => {
                if let Some(from) = from {
                    hop.discover_address(from);
                }
                hop.set_last_error(Some(err));
            }
            ProbeOutcome::NoReply => {}
        }
    }

    /// Sets a resolved name for a hop (upstream `DnsResolverThread`).
    pub fn set_label(&mut self, ttl: Ttl, label: impl Into<String>) {
        self.hops[ttl.index()].set_label(label);
    }

    /// Sets the AS a hop's address belongs to.
    pub fn set_as_info(&mut self, ttl: Ttl, info: AsInfo) {
        self.hops[ttl.index()].set_as_info(info);
    }

    /// The last TTL to display and to keep probing (upstream `GetMax`): the
    /// target, or a hop whose latest answer says the path ends there.
    pub fn visible_hops(&self) -> usize {
        let addr = |i: usize| self.hops[i].address();
        let end = |i: usize| addr(i) == Some(self.target) || self.hops[i].ends_path();
        let mut max = (0..MAX_HOPS).find(|&i| end(i)).map_or(MAX_HOPS, |i| i + 1);
        if max == MAX_HOPS {
            while max > usize::from(self.first.get())
                && addr(max - 1).is_some()
                && addr(max - 1) == addr(max - 2)
            {
                max -= 1;
            }
        }
        max
    }

    /// The hops to display, in TTL order, starting at the first hop.
    pub fn visible(&self) -> &[Hop] {
        &self.hops[self.first.index()..self.visible_hops()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::IcmpError;

    const TARGET: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(8, 8, 8, 8));

    fn ttl(n: u8) -> Ttl {
        Ttl::new(n).unwrap()
    }

    fn reply(a: [u8; 4], rtt_ms: u32) -> ProbeOutcome {
        ProbeOutcome::Reply { from: IpAddr::from(a), rtt_us: rtt_ms * 1000 }
    }

    #[test]
    fn ttl_is_bounded_to_1_through_30() {
        assert!(Ttl::new(0).is_none());
        assert!(Ttl::new(31).is_none());
        assert_eq!(Ttl::new(30).map(Ttl::get), Some(30));
        assert_eq!(Ttl::all().count(), 30);
    }

    fn unreachable_from(a: [u8; 4]) -> ProbeOutcome {
        ProbeOutcome::Error { err: IcmpError::DestinationNetUnreachable, from: Some(IpAddr::from(a)) }
    }

    #[test]
    fn an_error_from_a_router_records_the_router() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(2), unreachable_from([10, 0, 0, 2]));
        assert_eq!(t.hop(ttl(2)).address(), Some(IpAddr::from([10, 0, 0, 2])));
        assert_eq!(t.hop(ttl(2)).stats().received(), 0);
    }

    #[test]
    fn a_router_saying_unreachable_ends_the_path_there() {
        // Router 2 has no route: it answers every TTL from 2 on with "net unreachable".
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 1));
        for n in 2..=30 {
            t.record(ttl(n), unreachable_from([10, 0, 0, 2]));
        }
        assert_eq!(t.visible_hops(), 2);
    }

    #[test]
    fn no_route_on_this_computer_shows_one_row() {
        let mut t = HopTable::new(TARGET);
        for n in 1..=30 {
            t.record(ttl(n), ProbeOutcome::Error { err: IcmpError::DestinationNetUnreachable, from: None });
        }
        assert_eq!(t.visible_hops(), 1);
    }

    #[test]
    fn the_path_end_moves_on_once_the_hop_answers_again() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 1));
        t.record(ttl(2), unreachable_from([10, 0, 0, 2]));
        t.record(ttl(3), unreachable_from([10, 0, 0, 3]));
        assert_eq!(t.visible_hops(), 2);
        t.record(ttl(2), reply([10, 0, 0, 2], 2));
        assert_eq!(t.visible_hops(), 3);
    }

    #[test]
    fn other_errors_do_not_end_the_path() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), ProbeOutcome::Error { err: IcmpError::PingBlocked, from: None });
        t.record(ttl(2), ProbeOutcome::Error { err: IcmpError::GeneralFailure, from: None });
        assert_eq!(t.visible_hops(), 30);
    }

    #[test]
    fn a_passing_error_does_not_replace_the_host_name_for_good() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(2), reply([10, 0, 0, 2], 3));
        t.set_label(ttl(2), "core.example");
        t.record(ttl(2), unreachable_from([10, 0, 0, 2]));
        assert_eq!(t.hop(ttl(2)).display_name(), "Destination network unreachable.");
        t.record(ttl(2), reply([10, 0, 0, 2], 3));
        assert_eq!(t.hop(ttl(2)).display_name(), "core.example");
    }

    #[test]
    fn an_early_error_gives_way_to_the_address_when_no_name_resolves() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(2), ProbeOutcome::error(IcmpError::DestinationHostUnreachable));
        t.record(ttl(2), reply([10, 0, 0, 2], 3));
        assert_eq!(t.hop(ttl(2)).display_name(), "10.0.0.2");
    }

    #[test]
    fn a_name_resolved_during_an_error_shows_once_the_hop_answers() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(2), unreachable_from([10, 0, 0, 2]));
        t.set_label(ttl(2), "core.example");
        assert_eq!(t.hop(ttl(2)).display_name(), "Destination network unreachable.");
        t.record(ttl(2), reply([10, 0, 0, 2], 3));
        assert_eq!(t.hop(ttl(2)).display_name(), "core.example");
    }

    #[test]
    fn reply_counts_sent_and_received_and_discovers_address() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 3));
        let h = t.hop(ttl(1));
        assert_eq!((h.stats().sent(), h.stats().received()), (1, 1));
        assert_eq!(h.address(), Some(IpAddr::from([10, 0, 0, 1])));
    }

    #[test]
    fn ipv6_trace_stops_at_the_ipv6_target() {
        let target = IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]);
        let mut t = HopTable::new(target);
        t.record(
            ttl(1),
            ProbeOutcome::Reply { from: IpAddr::from([0xfe80, 0, 0, 0, 0, 0, 0, 1]), rtt_us: 1_000 },
        );
        t.record(ttl(2), ProbeOutcome::Reply { from: target, rtt_us: 9_000 });
        assert_eq!(t.visible_hops(), 2);
    }

    #[test]
    fn no_reply_counts_only_sent() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(2), ProbeOutcome::NoReply);
        let h = t.hop(ttl(2));
        assert_eq!((h.stats().sent(), h.stats().received()), (1, 0));
        assert_eq!(h.display_name(), "");
    }

    #[test]
    fn error_counts_sent_and_labels_the_hop() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(3), ProbeOutcome::error(IcmpError::DestinationHostUnreachable));
        let h = t.hop(ttl(3));
        assert_eq!((h.stats().sent(), h.stats().received()), (1, 0));
        assert_eq!(h.display_name(), "Destination host unreachable.");
    }

    #[test]
    fn visible_hops_defaults_to_30_when_nothing_answered() {
        assert_eq!(HopTable::new(TARGET).visible_hops(), 30);
    }

    #[test]
    fn visible_hops_stops_at_first_hop_that_is_the_target() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 1));
        t.record(ttl(4), reply([8, 8, 8, 8], 9));
        t.record(ttl(5), reply([8, 8, 8, 8], 9));
        assert_eq!(t.visible_hops(), 4);
        assert_eq!(t.visible().len(), 4);
    }

    #[test]
    fn visible_hops_trims_trailing_repeats_when_target_never_answers() {
        // Target filters echo, last router keeps answering TTL-expired for every higher TTL.
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 1));
        for n in 2..=30 {
            t.record(ttl(n), reply([10, 0, 0, 2], 1));
        }
        assert_eq!(t.visible_hops(), 2);
    }

    #[test]
    fn trailing_trim_does_not_collapse_unanswered_hops() {
        let mut t = HopTable::new(TARGET);
        t.record(ttl(1), reply([10, 0, 0, 1], 1));
        assert_eq!(t.visible_hops(), 30);
    }

    #[test]
    fn starting_at_a_later_hop_hides_the_earlier_ones() {
        let mut t = HopTable::new(TARGET).starting_at(ttl(3));
        t.record(ttl(3), reply([10, 0, 0, 3], 1));
        t.record(ttl(5), reply([8, 8, 8, 8], 9));
        assert_eq!(t.first_hop(), ttl(3));
        assert_eq!(t.visible_hops(), 5);
        let shown: Vec<_> = t.visible().iter().map(Hop::address).collect();
        assert_eq!(shown, vec![Some(IpAddr::from([10, 0, 0, 3])), None, Some(TARGET)]);
    }

    #[test]
    fn trailing_trim_stops_at_the_first_hop() {
        let mut t = HopTable::new(TARGET).starting_at(ttl(4));
        for n in 4..=30 {
            t.record(ttl(n), reply([10, 0, 0, 4], 1));
        }
        assert_eq!(t.visible_hops(), 4);
        assert_eq!(t.visible().len(), 1);
    }

    #[test]
    fn upstream_quirk_target_at_ttl_30_still_gets_trailing_trim() {
        // GetMax runs the trim whenever max == MAX_HOPS, including a target found at TTL 30.
        let mut t = HopTable::new(TARGET);
        t.record(ttl(29), reply([8, 8, 8, 8], 1));
        t.record(ttl(30), reply([8, 8, 8, 8], 1));
        assert_eq!(t.visible_hops(), 29);
    }
}

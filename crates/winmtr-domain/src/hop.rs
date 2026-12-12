// SPDX-License-Identifier: GPL-2.0-only
//! Per-hop statistics (upstream `s_nethost` + the `WinMTRNet::Get*/Set*` rules).

use std::net::IpAddr;

use crate::asn::AsInfo;
use crate::outcome::IcmpError;
use crate::untrusted;

/// The longest DNS name, in characters.
const MAX_LABEL_CHARS: usize = 253;

/// Round-trip statistics for one hop. Times are kept in microseconds and
/// shown in whole milliseconds, truncated, as upstream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HopStats {
    sent: u32,
    received: u32,
    total_us: u64,
    last_us: u32,
    best_us: u32,
    worst_us: u32,
    /// Sum of squared RTTs, for the standard deviation (exact in integers).
    total_sq_us: u128,
    /// Sum and largest of |rtt - previous rtt| over consecutive answers.
    jitter_total_us: u64,
    jitter_max_us: u32,
}

impl HopStats {
    /// A probe was transmitted (upstream `AddXmit`).
    pub fn record_sent(&mut self) {
        self.sent = self.sent.saturating_add(1);
    }

    /// A probe was answered after `rtt_us` (upstream `SetLast`, `SetBest`, `AddReturned`).
    pub fn record_reply(&mut self, rtt_us: u32) {
        if self.received > 0 {
            let jitter = rtt_us.abs_diff(self.last_us);
            self.jitter_total_us = self.jitter_total_us.saturating_add(u64::from(jitter));
            self.jitter_max_us = self.jitter_max_us.max(jitter);
        }
        self.total_sq_us = self.total_sq_us.saturating_add(u128::from(rtt_us).pow(2));
        self.last_us = rtt_us;
        self.total_us = self.total_us.saturating_add(u64::from(rtt_us));
        if self.received == 0 || rtt_us < self.best_us {
            self.best_us = rtt_us;
        }
        self.worst_us = self.worst_us.max(rtt_us);
        self.received = self.received.saturating_add(1);
    }

    pub fn sent(&self) -> u32 {
        self.sent
    }
    pub fn received(&self) -> u32 {
        self.received
    }
    pub fn last_us(&self) -> u32 {
        self.last_us
    }
    pub fn best_us(&self) -> u32 {
        self.best_us
    }
    pub fn worst_us(&self) -> u32 {
        self.worst_us
    }
    /// Mean of the answered probes, 0 when nothing came back.
    pub fn avg_us(&self) -> u32 {
        if self.received == 0 {
            return 0;
        }
        u32::try_from(self.total_us / u64::from(self.received)).unwrap_or(u32::MAX)
    }

    /// Sample standard deviation of the answered probes; 0 below two answers.
    pub fn stdev_us(&self) -> u32 {
        let n = u128::from(self.received);
        if n < 2 {
            return 0;
        }
        let sum = u128::from(self.total_us);
        let spread = (n * self.total_sq_us).saturating_sub(sum * sum) / (n * (n - 1));
        u32::try_from(spread.isqrt()).unwrap_or(u32::MAX)
    }

    /// Mean change between consecutive answers (mtr's Javg); 0 below two answers.
    pub fn jitter_avg_us(&self) -> u32 {
        if self.received < 2 {
            return 0;
        }
        u32::try_from(self.jitter_total_us / u64::from(self.received - 1)).unwrap_or(u32::MAX)
    }

    /// Largest change between consecutive answers (mtr's Jmax).
    pub fn jitter_max_us(&self) -> u32 {
        self.jitter_max_us
    }

    pub fn last_ms(&self) -> u32 {
        self.last_us / 1000
    }
    pub fn best_ms(&self) -> u32 {
        self.best_us / 1000
    }
    pub fn worst_ms(&self) -> u32 {
        self.worst_us / 1000
    }
    /// Integer average (upstream `GetAvg`), now over microseconds: 0 when nothing came back.
    pub fn avg_ms(&self) -> u32 {
        self.avg_us() / 1000
    }

    /// Integer loss (upstream `GetPercent`): `100 - 100 * received / sent`, 0 when nothing sent.
    pub fn loss_percent(&self) -> u32 {
        if self.sent == 0 {
            return 0;
        }
        let answered = u64::from(self.received) * 100 / u64::from(self.sent);
        100 - u32::try_from(answered.min(100)).unwrap_or(100)
    }
}

/// Everything known about one hop: statistics, address and label.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Hop {
    stats: HopStats,
    address: Option<IpAddr>,
    label: Option<String>,
    as_info: Option<AsInfo>,
    /// The error the latest answered probe got, cleared by a reply.
    last_error: Option<IcmpError>,
}

impl Hop {
    pub fn stats(&self) -> &HopStats {
        &self.stats
    }
    pub fn stats_mut(&mut self) -> &mut HopStats {
        &mut self.stats
    }
    pub fn address(&self) -> Option<IpAddr> {
        self.address
    }

    /// Records the responding address; only the first address sticks (upstream `SetAddr`).
    pub fn discover_address(&mut self, addr: IpAddr) {
        if self.address.is_none() && !addr.is_unspecified() {
            self.address = Some(addr);
        }
    }

    /// Notes the outcome of a probe that got an answer: an ICMP error, or a reply (`None`).
    pub fn set_last_error(&mut self, err: Option<IcmpError>) {
        self.last_error = err;
    }

    /// Whether the hop's latest answer says the path ends here.
    pub fn ends_path(&self) -> bool {
        self.last_error.is_some_and(IcmpError::ends_path)
    }

    /// Sets the label: a resolved host name (upstream `SetName`).
    pub fn set_label(&mut self, label: impl Into<String>) {
        self.label = Some(untrusted::clean(&label.into(), MAX_LABEL_CHARS));
    }

    /// The network the hop's address belongs to (AS lookup, not in upstream).
    pub fn set_as_info(&mut self, info: AsInfo) {
        self.as_info = Some(info);
    }

    pub fn as_info(&self) -> Option<&AsInfo> {
        self.as_info.as_ref()
    }

    /// Upstream `GetName`: label if set, else dotted address, else empty.
    /// With a known AS it is prefixed like mtr's `-z`: `AS13335 one.one.one.one`.
    /// While the hop's latest answer is an ICMP error, its text is shown
    /// instead (upstream kept it for good, hiding the name).
    pub fn display_name(&self) -> String {
        if let Some(err) = self.last_error {
            return err.message().to_owned();
        }
        let name = match (&self.label, self.address) {
            (Some(label), _) if !label.is_empty() => label.clone(),
            (_, Some(addr)) => addr.to_string(),
            _ => String::new(),
        };
        match &self.as_info {
            Some(info) if !name.is_empty() => format!("{} {name}", info.label()),
            _ => name,
        }
    }

    /// The ICMP error of the latest answered probe, if it was one.
    pub fn last_error(&self) -> Option<IcmpError> {
        self.last_error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats_after(replies: &[Option<u32>]) -> HopStats {
        let mut s = HopStats::default();
        for r in replies {
            s.record_sent();
            if let Some(rtt_ms) = r {
                s.record_reply(rtt_ms * 1000);
            }
        }
        s
    }

    #[test]
    fn sub_millisecond_replies_keep_their_microseconds() {
        let mut s = HopStats::default();
        for us in [400, 600] {
            s.record_sent();
            s.record_reply(us);
        }
        assert_eq!((s.last_us(), s.best_us(), s.worst_us(), s.avg_us()), (600, 400, 600, 500));
        assert_eq!((s.last_ms(), s.avg_ms()), (0, 0));
    }

    #[test]
    fn average_is_taken_over_microseconds_then_truncated() {
        let mut s = HopStats::default();
        for us in [1_500, 2_600] {
            s.record_sent();
            s.record_reply(us);
        }
        // Whole-millisecond samples (1 and 2) averaged to 1; the true mean is 2.05 ms.
        assert_eq!(s.avg_ms(), 2);
    }

    #[test]
    fn standard_deviation_is_the_sample_one() {
        let s = stats_after(&[Some(10), Some(20), None, Some(30)]);
        assert_eq!(s.stdev_us(), 10_000);
        assert_eq!(stats_after(&[Some(10), Some(10)]).stdev_us(), 0);
    }

    #[test]
    fn standard_deviation_needs_two_answers() {
        assert_eq!(stats_after(&[Some(10)]).stdev_us(), 0);
        assert_eq!(HopStats::default().stdev_us(), 0);
    }

    #[test]
    fn jitter_is_the_change_between_consecutive_answers() {
        // Like mtr's Javg and Jmax; a lost probe in between does not reset it.
        let s = stats_after(&[Some(10), Some(30), None, Some(20)]);
        assert_eq!((s.jitter_avg_us(), s.jitter_max_us()), (15_000, 20_000));
        assert_eq!(stats_after(&[Some(10)]).jitter_avg_us(), 0);
    }

    #[test]
    fn fresh_hop_reports_zeroes() {
        let s = HopStats::default();
        assert_eq!((s.sent(), s.received(), s.avg_ms(), s.loss_percent()), (0, 0, 0, 0));
    }

    #[test]
    fn reply_updates_last_best_worst_and_average() {
        let s = stats_after(&[Some(10), Some(30), Some(20)]);
        assert_eq!(s.sent(), 3);
        assert_eq!(s.received(), 3);
        assert_eq!(s.last_ms(), 20);
        assert_eq!(s.best_ms(), 10);
        assert_eq!(s.worst_ms(), 30);
        assert_eq!(s.avg_ms(), 20);
    }

    #[test]
    fn average_uses_integer_division() {
        let s = stats_after(&[Some(1), Some(2)]);
        assert_eq!(s.avg_ms(), 1);
    }

    #[test]
    fn loss_is_integer_percentage_of_unanswered_probes() {
        let s = stats_after(&[Some(5), None, None]);
        // 100 - (100 * 1 / 3) = 100 - 33 = 67
        assert_eq!(s.loss_percent(), 67);
    }

    #[test]
    fn total_loss_is_100_percent() {
        assert_eq!(stats_after(&[None, None]).loss_percent(), 100);
    }

    #[test]
    fn best_is_seeded_by_the_first_answer_even_after_early_loss() {
        let s = stats_after(&[None, Some(40), Some(50), Some(30)]);
        assert_eq!(s.best_ms(), 30);
        assert_eq!(s.worst_ms(), 50);
        assert_eq!(stats_after(&[None, None, Some(40)]).best_ms(), 40);
    }

    #[test]
    fn best_of_zero_ms_is_kept() {
        assert_eq!(stats_after(&[Some(0), Some(3)]).best_ms(), 0);
    }

    #[test]
    fn hop_with_no_answer_has_best_zero() {
        assert_eq!(stats_after(&[None, None]).best_ms(), 0);
    }

    #[test]
    fn counters_saturate_instead_of_wrapping() {
        let mut s = HopStats { sent: u32::MAX, received: u32::MAX - 1, ..HopStats::default() };
        s.record_sent();
        s.record_reply(5_000);
        s.record_reply(5_000);
        assert_eq!((s.sent(), s.received()), (u32::MAX, u32::MAX));
        assert_eq!(s.loss_percent(), 0);
    }

    #[test]
    fn first_discovered_address_sticks() {
        let mut h = Hop::default();
        h.discover_address(IpAddr::from([10, 0, 0, 1]));
        h.discover_address(IpAddr::from([10, 0, 0, 2]));
        assert_eq!(h.address(), Some(IpAddr::from([10, 0, 0, 1])));
    }

    #[test]
    fn unspecified_address_is_not_a_discovery() {
        let mut h = Hop::default();
        h.discover_address(IpAddr::from([0, 0, 0, 0]));
        h.discover_address(IpAddr::from([0_u16; 8]));
        assert_eq!(h.address(), None);
    }

    #[test]
    fn ipv6_address_is_shown_in_compressed_form() {
        let mut h = Hop::default();
        h.discover_address(IpAddr::from([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]));
        assert_eq!(h.display_name(), "2001:db8::1");
    }

    #[test]
    fn known_as_prefixes_the_name() {
        let mut h = Hop::default();
        h.discover_address(IpAddr::from([1, 1, 1, 1]));
        h.set_as_info(AsInfo { number: 13335, owner: None });
        assert_eq!(h.display_name(), "AS13335 1.1.1.1");
        h.set_label("one.one.one.one");
        assert_eq!(h.display_name(), "AS13335 one.one.one.one");
    }

    #[test]
    fn label_from_the_network_loses_control_and_bidi_characters() {
        let mut h = Hop::default();
        h.set_label("evil\r\n|  fake row\u{1b}[2J\u{202e}moc.elgoog");
        assert_eq!(h.display_name(), "evil|  fake row[2Jmoc.elgoog");
    }

    #[test]
    fn label_is_cut_to_the_longest_dns_name() {
        let mut h = Hop::default();
        h.set_label("a".repeat(1000));
        assert_eq!(h.display_name().len(), 253);
    }

    #[test]
    fn display_name_prefers_label_then_address_then_empty() {
        let mut h = Hop::default();
        assert_eq!(h.display_name(), "");
        h.discover_address(IpAddr::from([192, 168, 1, 1]));
        assert_eq!(h.display_name(), "192.168.1.1");
        h.set_label("router.lan");
        assert_eq!(h.display_name(), "router.lan");
    }
}

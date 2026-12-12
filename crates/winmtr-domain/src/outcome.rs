// SPDX-License-Identifier: GPL-2.0-only
//! The result of a single probe, as seen by the domain.

use std::net::IpAddr;
use std::time::Duration;

/// ICMP failure reasons that upstream turns into a hop label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcmpError {
    BufferTooSmall,
    DestinationNetUnreachable,
    DestinationHostUnreachable,
    DestinationProtocolUnreachable,
    DestinationPortUnreachable,
    NoResources,
    BadOption,
    HardwareError,
    PacketTooBig,
    RequestTimedOut,
    BadRequest,
    BadRoute,
    TtlExpiredReassembly,
    ParameterProblem,
    SourceQuench,
    OptionTooBig,
    BadDestination,
    GeneralFailure,
    /// The system refused to send the echo request.
    PingBlocked,
}

impl IcmpError {
    /// Whether the path goes no further: no router beyond the one that said
    /// so can be reached (mtr ends the trace there too).
    pub fn ends_path(self) -> bool {
        matches!(
            self,
            Self::DestinationNetUnreachable
                | Self::DestinationHostUnreachable
                | Self::DestinationProtocolUnreachable
                | Self::DestinationPortUnreachable
        )
    }

    /// The exact text upstream shows in the Hostname column.
    pub fn message(self) -> &'static str {
        match self {
            Self::BufferTooSmall => "Reply buffer too small.",
            Self::DestinationNetUnreachable => "Destination network unreachable.",
            Self::DestinationHostUnreachable => "Destination host unreachable.",
            Self::DestinationProtocolUnreachable => "Destination protocol unreachable.",
            Self::DestinationPortUnreachable => "Destination port unreachable.",
            Self::NoResources => "Insufficient IP resources were available.",
            Self::BadOption => "Bad IP option was specified.",
            Self::HardwareError => "Hardware error occurred.",
            Self::PacketTooBig => "Packet was too big.",
            Self::RequestTimedOut => "Request timed out.",
            Self::BadRequest => "Bad request.",
            Self::BadRoute => "Bad route.",
            Self::TtlExpiredReassembly => "The time to live expired during fragment reassembly.",
            Self::ParameterProblem => "Parameter problem.",
            Self::SourceQuench => {
                "Datagrams are arriving too fast to be processed and datagrams may have been discarded."
            }
            Self::OptionTooBig => "An IP option was too big.",
            Self::BadDestination => "Bad destination.",
            Self::GeneralFailure => "General failure.",
            Self::PingBlocked => "Ping blocked on this computer (access denied).",
        }
    }
}

/// The round trip in microseconds, from the whole milliseconds the system
/// reports (`reported_ms`, truncated) and the time the call measurably took
/// (`elapsed`, which also holds call overhead and the thread's wake-up).
/// The measured time is used within the reported millisecond, and caps a
/// report that could not be true: a reply cannot outlast the call.
pub fn bounded_rtt_us(reported_ms: u32, elapsed: Duration) -> u32 {
    let measured = u32::try_from(elapsed.as_micros()).unwrap_or(u32::MAX);
    let ceiling = reported_ms.saturating_mul(1000).saturating_add(999);
    measured.min(ceiling)
}

/// What happened to one probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// Echo reply or TTL-expired-in-transit from `from` after `rtt_us` microseconds.
    Reply { from: IpAddr, rtt_us: u32 },
    /// An ICMP error status was returned, by router `from` when known.
    Error { err: IcmpError, from: Option<IpAddr> },
    /// Nothing came back before the timeout.
    NoReply,
}

impl ProbeOutcome {
    /// An error with no known sender, e.g. refused by this computer.
    pub fn error(err: IcmpError) -> Self {
        Self::Error { err, from: None }
    }
}

#[cfg(test)]
mod tests {
    use super::IcmpError::*;
    use super::bounded_rtt_us;
    use std::time::Duration;

    #[test]
    fn the_measured_time_refines_the_whole_milliseconds_reported() {
        assert_eq!(bounded_rtt_us(12, Duration::from_micros(12_400)), 12_400);
        assert_eq!(bounded_rtt_us(0, Duration::from_micros(80)), 80);
    }

    #[test]
    fn a_late_wake_up_does_not_stretch_the_reported_time() {
        // Reported 12 ms, but the thread only ran again after 15 ms.
        assert_eq!(bounded_rtt_us(12, Duration::from_millis(15)), 12_999);
    }

    #[test]
    fn an_implausible_report_is_capped_at_the_measured_call_time() {
        assert_eq!(bounded_rtt_us(u32::MAX - 2317, Duration::from_micros(10_200)), 10_200);
        assert_eq!(bounded_rtt_us(50, Duration::from_millis(5)), 5_000);
    }

    #[test]
    fn local_refusal_has_its_own_text() {
        assert_eq!(PingBlocked.message(), "Ping blocked on this computer (access denied).");
    }

    #[test]
    fn messages_match_upstream_text() {
        let cases = [
            (BufferTooSmall, "Reply buffer too small."),
            (DestinationNetUnreachable, "Destination network unreachable."),
            (DestinationHostUnreachable, "Destination host unreachable."),
            (DestinationProtocolUnreachable, "Destination protocol unreachable."),
            (DestinationPortUnreachable, "Destination port unreachable."),
            (NoResources, "Insufficient IP resources were available."),
            (BadOption, "Bad IP option was specified."),
            (HardwareError, "Hardware error occurred."),
            (PacketTooBig, "Packet was too big."),
            (RequestTimedOut, "Request timed out."),
            (BadRequest, "Bad request."),
            (BadRoute, "Bad route."),
            (TtlExpiredReassembly, "The time to live expired during fragment reassembly."),
            (ParameterProblem, "Parameter problem."),
            (
                SourceQuench,
                "Datagrams are arriving too fast to be processed and datagrams may have been discarded.",
            ),
            (OptionTooBig, "An IP option was too big."),
            (BadDestination, "Bad destination."),
            (GeneralFailure, "General failure."),
        ];
        for (err, text) in cases {
            assert_eq!(err.message(), text, "{err:?}");
        }
    }
}

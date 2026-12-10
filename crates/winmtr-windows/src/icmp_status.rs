// SPDX-License-Identifier: GPL-2.0-only
//! Maps `IcmpSendEcho` reply status codes (`IP_*` in ipexport.h) to domain outcomes.

use winmtr_domain::outcome::IcmpError;

/// How a reply status is to be treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    /// `IP_SUCCESS` or `IP_TTL_EXPIRED_TRANSIT`: count as an answer.
    Answer,
    Error(IcmpError),
}

/// Upstream's `switch (icmp_echo_reply->Status)` in `TraceThread`.
pub fn classify(status: u32) -> StatusKind {
    #[allow(clippy::enum_glob_use)] // a one-to-one table reads best unqualified
    use IcmpError::*;
    StatusKind::Error(match status {
        0 | 11013 => return StatusKind::Answer,
        11001 => BufferTooSmall,
        11002 => DestinationNetUnreachable,
        11003 => DestinationHostUnreachable,
        11004 => DestinationProtocolUnreachable,
        11005 => DestinationPortUnreachable,
        11006 => NoResources,
        11007 => BadOption,
        11008 => HardwareError,
        11009 => PacketTooBig,
        11010 => RequestTimedOut,
        11011 => BadRequest,
        11012 => BadRoute,
        11014 => TtlExpiredReassembly,
        11015 => ParameterProblem,
        11016 => SourceQuench,
        11017 => OptionTooBig,
        11018 => BadDestination,
        _ => GeneralFailure,
    })
}

/// `ERROR_ACCESS_DENIED`: a firewall, security product or policy refused the request.
const ACCESS_DENIED: u32 = 5;
/// `ERROR_NETWORK_UNREACHABLE`: no route, e.g. IPv6 without IPv6 connectivity.
const NETWORK_UNREACHABLE: u32 = 1231;
/// `ERROR_HOST_UNREACHABLE`.
const HOST_UNREACHABLE: u32 = 1232;
/// `IP_REQ_TIMED_OUT`.
const TIMED_OUT: u32 = 11010;
/// `IP_STATUS_BASE`..=`IP_GENERAL_FAILURE`.
const IP_STATUS: std::ops::RangeInclusive<u32> = 11000..=11050;

/// The error behind a failed `IcmpSendEcho` call (`GetLastError`), or `None` for a timeout.
pub fn classify_failure(code: u32) -> Option<IcmpError> {
    match code {
        ACCESS_DENIED => Some(IcmpError::PingBlocked),
        NETWORK_UNREACHABLE => Some(IcmpError::DestinationNetUnreachable),
        HOST_UNREACHABLE => Some(IcmpError::DestinationHostUnreachable),
        TIMED_OUT => None,
        c if IP_STATUS.contains(&c) => match classify(c) {
            StatusKind::Error(err) => Some(err),
            StatusKind::Answer => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_and_ttl_expired_in_transit_are_answers() {
        assert_eq!(classify(0), StatusKind::Answer);
        assert_eq!(classify(11013), StatusKind::Answer);
    }

    #[test]
    fn known_errors_map_one_to_one() {
        assert_eq!(classify(11003), StatusKind::Error(IcmpError::DestinationHostUnreachable));
        assert_eq!(classify(11010), StatusKind::Error(IcmpError::RequestTimedOut));
        assert_eq!(classify(11014), StatusKind::Error(IcmpError::TtlExpiredReassembly));
        assert_eq!(classify(11018), StatusKind::Error(IcmpError::BadDestination));
    }

    #[test]
    fn failed_call_timeouts_and_unknown_codes_are_no_error() {
        assert_eq!(classify_failure(11010), None);
        assert_eq!(classify_failure(0), None);
        assert_eq!(classify_failure(87), None);
        assert_eq!(classify_failure(11013), None);
    }

    #[test]
    fn failed_call_with_icmp_status_or_access_denied_is_an_error() {
        assert_eq!(classify_failure(5), Some(IcmpError::PingBlocked));
        assert_eq!(classify_failure(11050), Some(IcmpError::GeneralFailure));
        assert_eq!(classify_failure(11002), Some(IcmpError::DestinationNetUnreachable));
    }

    #[test]
    fn failed_call_without_a_route_is_unreachable() {
        assert_eq!(classify_failure(1231), Some(IcmpError::DestinationNetUnreachable));
        assert_eq!(classify_failure(1232), Some(IcmpError::DestinationHostUnreachable));
    }

    #[test]
    fn general_failure_and_unknown_codes_are_general_failure() {
        assert_eq!(classify(11050), StatusKind::Error(IcmpError::GeneralFailure));
        assert_eq!(classify(42), StatusKind::Error(IcmpError::GeneralFailure));
    }
}

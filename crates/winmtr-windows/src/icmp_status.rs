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
    fn general_failure_and_unknown_codes_are_general_failure() {
        assert_eq!(classify(11050), StatusKind::Error(IcmpError::GeneralFailure));
        assert_eq!(classify(42), StatusKind::Error(IcmpError::GeneralFailure));
    }
}

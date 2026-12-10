// SPDX-License-Identifier: GPL-2.0-only
//! Turning what the user typed into the address to trace. Shared by the
//! window and the command-line report.

use std::fmt;
use std::net::IpAddr;

use winmtr_domain::ip_version::IpVersion;

use crate::ports::{Prober, Resolver};

/// Why a host cannot be traced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// The name does not resolve at all (upstream message).
    Unresolved,
    /// The name resolves, but not to the forced IP version. Windows also hides
    /// AAAA records on machines without IPv6 connectivity.
    NoAddress { version: IpVersion, host: String },
    /// This computer cannot ping that IP version (no IPv6 stack).
    Unavailable { version: IpVersion },
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unresolved => f.write_str("Unable to resolve hostname."),
            Self::NoAddress { version, host } => write!(f, "No {version} address found for {host}."),
            Self::Unavailable { version } => write!(f, "{version} is not available on this computer."),
        }
    }
}

impl std::error::Error for TargetError {}

/// Resolves `host` to the address to trace and checks that `prober` can reach it.
///
/// # Errors
/// [`TargetError`] when there is nothing to trace.
pub fn resolve_target(
    resolver: &dyn Resolver,
    prober: &dyn Prober,
    host: &str,
    version: IpVersion,
) -> Result<IpAddr, TargetError> {
    let addrs = resolver.resolve(host).map_err(|_| TargetError::Unresolved)?;
    let addr =
        version.pick(&addrs).ok_or_else(|| TargetError::NoAddress { version, host: host.to_owned() })?;
    if !prober.can_probe(addr) {
        let version = if addr.is_ipv6() { IpVersion::V6 } else { IpVersion::V4 };
        return Err(TargetError::Unavailable { version });
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeNetwork, FakeResolver};

    fn resolve_target(r: &FakeResolver, host: &str, v: IpVersion) -> Result<IpAddr, TargetError> {
        super::resolve_target(r, &FakeNetwork::default(), host, v)
    }

    #[test]
    fn ipv6_target_without_an_ipv6_stack_says_so() {
        let net = FakeNetwork::default().without_ipv6();
        let err = super::resolve_target(&FakeResolver::default(), &net, "2001:db8::1", IpVersion::Auto);
        assert_eq!(err.unwrap_err().to_string(), "IPv6 is not available on this computer.");
        let v4 = super::resolve_target(&FakeResolver::default(), &net, "192.0.2.1", IpVersion::Auto);
        assert_eq!(v4, Ok(IpAddr::from([192, 0, 2, 1])));
    }

    #[test]
    fn unknown_host_is_unresolved_with_the_upstream_message() {
        let err = resolve_target(&FakeResolver::default(), "nope", IpVersion::Auto).unwrap_err();
        assert_eq!(err.to_string(), "Unable to resolve hostname.");
    }

    #[test]
    fn host_without_the_wanted_family_names_it() {
        let r = FakeResolver::default().host("v4.example", [192, 0, 2, 1]);
        let err = resolve_target(&r, "v4.example", IpVersion::V6).unwrap_err();
        assert_eq!(err.to_string(), "No IPv6 address found for v4.example.");
    }

    #[test]
    fn picks_by_version() {
        let r = FakeResolver::default().host("v4.example", [192, 0, 2, 1]);
        assert_eq!(resolve_target(&r, "v4.example", IpVersion::Auto), Ok(IpAddr::from([192, 0, 2, 1])));
    }
}

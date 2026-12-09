// SPDX-License-Identifier: GPL-2.0-only
//! Turning what the user typed into the address to trace. Shared by the
//! window and the command-line report.

use std::fmt;
use std::net::IpAddr;

use winmtr_domain::ip_version::IpVersion;

use crate::ports::Resolver;

/// Why a host cannot be traced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// The name does not resolve at all (upstream message).
    Unresolved,
    /// The name resolves, but not to the forced IP version. Windows also hides
    /// AAAA records on machines without IPv6 connectivity.
    NoAddress { version: IpVersion, host: String },
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unresolved => f.write_str("Unable to resolve hostname."),
            Self::NoAddress { version, host } => write!(f, "No {version} address found for {host}."),
        }
    }
}

impl std::error::Error for TargetError {}

/// Resolves `host` and picks the address to trace for `version`.
///
/// # Errors
/// [`TargetError`] when there is nothing to trace.
pub fn resolve_target(
    resolver: &dyn Resolver,
    host: &str,
    version: IpVersion,
) -> Result<IpAddr, TargetError> {
    let addrs = resolver.resolve(host).map_err(|_| TargetError::Unresolved)?;
    version.pick(&addrs).ok_or_else(|| TargetError::NoAddress { version, host: host.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeResolver;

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

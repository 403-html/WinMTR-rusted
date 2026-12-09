// SPDX-License-Identifier: GPL-2.0-only
//! Port traits. Each is small and role-specific (interface segregation).

use std::fmt;
use std::net::Ipv4Addr;
use std::time::Duration;

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

/// Upstream `ECHO_REPLY_TIMEOUT`.
pub const ECHO_TIMEOUT: Duration = Duration::from_secs(5);

/// One ICMP echo request with a given TTL (upstream `IcmpSendEcho` call).
pub trait Prober: Send + Sync {
    /// Sends `payload_size` bytes of `0x20` with the don't-fragment flag and waits
    /// at most `timeout` for an answer.
    fn probe(&self, target: Ipv4Addr, ttl: Ttl, payload_size: u16, timeout: Duration) -> ProbeOutcome;
}

/// Name resolution (IPv4 only, as upstream).
pub trait Resolver: Send + Sync {
    /// Forward lookup. Dotted-quad input resolves to itself.
    ///
    /// # Errors
    /// [`ResolveError`] when the name cannot be resolved.
    fn resolve(&self, host: &str) -> Result<Ipv4Addr, ResolveError>;
    /// Reverse lookup; `None` when there is no PTR record.
    fn reverse(&self, addr: Ipv4Addr) -> Option<String>;
}

/// Waiting between probes; abstracted so tests do not sleep.
pub trait Sleeper: Send + Sync {
    fn sleep(&self, duration: Duration);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveError {
    pub host: String,
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unable to resolve hostname {}.", self.host)
    }
}

impl std::error::Error for ResolveError {}

/// The real-time sleeper.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

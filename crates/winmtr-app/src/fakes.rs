// SPDX-License-Identifier: GPL-2.0-only
//! In-memory fakes for every port.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

use crate::ports::{Prober, ResolveError, Resolver, Sleeper};

/// A network where each TTL always yields the same outcome.
#[derive(Debug, Clone, Default)]
pub struct FakeNetwork {
    by_ttl: HashMap<u8, ProbeOutcome>,
}

impl FakeNetwork {
    /// A path of routers; the last address answers every TTL beyond the path.
    pub fn route(hops: &[([u8; 4], u32)]) -> Self {
        let mut by_ttl = HashMap::new();
        for ttl in Ttl::all() {
            let i = usize::from(ttl.get() - 1).min(hops.len().saturating_sub(1));
            if let Some((addr, rtt_ms)) = hops.get(i) {
                by_ttl
                    .insert(ttl.get(), ProbeOutcome::Reply { from: Ipv4Addr::from(*addr), rtt_ms: *rtt_ms });
            }
        }
        Self { by_ttl }
    }

    #[must_use]
    pub fn with(mut self, ttl: u8, outcome: ProbeOutcome) -> Self {
        self.by_ttl.insert(ttl, outcome);
        self
    }
}

impl Prober for FakeNetwork {
    fn probe(&self, _target: Ipv4Addr, ttl: Ttl, _size: u16, _timeout: Duration) -> ProbeOutcome {
        // Yield so that tight loops in tests do not starve other threads.
        std::thread::sleep(Duration::from_millis(1));
        self.by_ttl.get(&ttl.get()).copied().unwrap_or(ProbeOutcome::NoReply)
    }
}

/// A resolver backed by fixed tables.
#[derive(Debug, Clone, Default)]
pub struct FakeResolver {
    pub forward: HashMap<String, Ipv4Addr>,
    pub reverse: HashMap<Ipv4Addr, String>,
}

impl FakeResolver {
    #[must_use]
    pub fn host(mut self, name: &str, addr: [u8; 4]) -> Self {
        self.forward.insert(name.to_owned(), Ipv4Addr::from(addr));
        self
    }
    #[must_use]
    pub fn ptr(mut self, addr: [u8; 4], name: &str) -> Self {
        self.reverse.insert(Ipv4Addr::from(addr), name.to_owned());
        self
    }
}

impl Resolver for FakeResolver {
    fn resolve(&self, host: &str) -> Result<Ipv4Addr, ResolveError> {
        host.parse()
            .ok()
            .or_else(|| self.forward.get(host).copied())
            .ok_or_else(|| ResolveError { host: host.to_owned() })
    }
    fn reverse(&self, addr: Ipv4Addr) -> Option<String> {
        self.reverse.get(&addr).cloned()
    }
}

/// A sleeper that returns immediately.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _duration: Duration) {}
}

// SPDX-License-Identifier: GPL-2.0-only
//! IPv4 and IPv6 name resolution through the system resolver.
#![allow(unsafe_code)] // FFI boundary for getnameinfo.

use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Once;

use windows::Win32::Networking::WinSock::{
    GetNameInfoW, NI_MAXHOST, NI_NAMEREQD, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6, WSADATA, WSAStartup,
    socklen_t,
};

use crate::sockaddr;

use winmtr_app::ports::{ResolveError, Resolver};
use winmtr_domain::ip_version::unique_in_order;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, ResolveError> {
        if let Ok(addr) = host.parse::<IpAddr>() {
            return Ok(vec![addr]);
        }
        let addrs = unique_in_order(
            (host, 0).to_socket_addrs().map(|a| a.map(|sa| sa.ip()).collect()).unwrap_or_default(),
        );
        if addrs.is_empty() {
            return Err(ResolveError { host: host.to_owned() });
        }
        Ok(addrs)
    }

    fn reverse(&self, addr: IpAddr) -> Option<String> {
        ensure_winsock();
        let (v4, v6) = (addr_v4(addr), addr_v6(addr));
        let (sa, len): (*const SOCKADDR, usize) = match (&v4, &v6) {
            (Some(sa), _) => ((&raw const *sa).cast(), size_of::<SOCKADDR_IN>()),
            (_, Some(sa)) => ((&raw const *sa).cast(), size_of::<SOCKADDR_IN6>()),
            _ => return None,
        };
        let mut host = [0_u16; NI_MAXHOST as usize];
        // SAFETY: `sa` points to a live SOCKADDR_IN or SOCKADDR_IN6 of the size
        // passed; `host` is a writable buffer.
        let rc = unsafe {
            GetNameInfoW(
                sa,
                socklen_t(i32::try_from(len).ok()?),
                Some(&mut host),
                None,
                i32::try_from(NI_NAMEREQD).ok()?,
            )
        };
        if rc != 0 {
            return None;
        }
        let len = host.iter().position(|&c| c == 0).unwrap_or(host.len());
        Some(String::from_utf16_lossy(&host[..len]))
    }
}

fn addr_v4(addr: IpAddr) -> Option<SOCKADDR_IN> {
    match addr {
        IpAddr::V4(a) => Some(sockaddr::v4(a)),
        IpAddr::V6(_) => None,
    }
}

fn addr_v6(addr: IpAddr) -> Option<SOCKADDR_IN6> {
    match addr {
        IpAddr::V6(a) => Some(sockaddr::v6(a)),
        IpAddr::V4(_) => None,
    }
}

/// getnameinfo needs Winsock initialised; std only does that lazily.
pub(crate) fn ensure_winsock() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let mut data = WSADATA::default();
        // SAFETY: `data` is a valid out-pointer; the matching WSACleanup is left to process exit.
        let _ = unsafe { WSAStartup(0x0202, &raw mut data) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn ip_literals_resolve_to_themselves() {
        assert_eq!(SystemResolver.resolve("10.1.2.3"), Ok(vec![IpAddr::from([10, 1, 2, 3])]));
        assert_eq!(SystemResolver.resolve("2001:db8::1"), Ok(vec!["2001:db8::1".parse().unwrap()]));
    }

    #[test]
    fn localhost_resolves_to_loopback() {
        let addrs = SystemResolver.resolve("localhost").unwrap();
        assert!(addrs.iter().all(IpAddr::is_loopback), "{addrs:?}");
        assert!(addrs.contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)), "{addrs:?}");
    }

    #[test]
    fn invalid_name_fails() {
        assert!(SystemResolver.resolve("no-such-host.invalid").is_err());
    }

    #[test]
    fn loopback_has_a_reverse_name() {
        assert!(SystemResolver.reverse(Ipv4Addr::LOCALHOST.into()).is_some_and(|n| !n.is_empty()));
    }

    #[test]
    fn ipv6_loopback_has_a_reverse_name() {
        assert!(SystemResolver.reverse(Ipv6Addr::LOCALHOST.into()).is_some_and(|n| !n.is_empty()));
    }
}

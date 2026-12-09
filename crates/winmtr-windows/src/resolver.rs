// SPDX-License-Identifier: GPL-2.0-only
//! IPv4 name resolution through the system resolver.
#![allow(unsafe_code)] // FFI boundary for getnameinfo.

use std::net::{Ipv4Addr, ToSocketAddrs};
use std::sync::Once;

use windows::Win32::Networking::WinSock::{
    AF_INET, GetNameInfoW, IN_ADDR, IN_ADDR_0, NI_MAXHOST, NI_NAMEREQD, SOCKADDR, SOCKADDR_IN, WSADATA,
    WSAStartup, socklen_t,
};

use winmtr_app::ports::{ResolveError, Resolver};

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str) -> Result<Ipv4Addr, ResolveError> {
        if let Ok(addr) = host.parse::<Ipv4Addr>() {
            return Ok(addr);
        }
        (host, 0)
            .to_socket_addrs()
            .ok()
            .and_then(|mut addrs| {
                addrs.find_map(|a| match a.ip() {
                    std::net::IpAddr::V4(v4) => Some(v4),
                    std::net::IpAddr::V6(_) => None,
                })
            })
            .ok_or_else(|| ResolveError { host: host.to_owned() })
    }

    fn reverse(&self, addr: Ipv4Addr) -> Option<String> {
        ensure_winsock();
        let sa = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: 0,
            sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(addr.octets()) } },
            sin_zero: [0; 8],
        };
        let mut host = [0_u16; NI_MAXHOST as usize];
        // SAFETY: `sa` is a valid SOCKADDR_IN of the size passed; `host` is a writable buffer.
        let rc = unsafe {
            GetNameInfoW(
                (&raw const sa).cast::<SOCKADDR>(),
                socklen_t(i32::try_from(size_of::<SOCKADDR_IN>()).ok()?),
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

/// getnameinfo needs Winsock initialised; std only does that lazily.
fn ensure_winsock() {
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

    #[test]
    fn dotted_quad_resolves_to_itself() {
        assert_eq!(SystemResolver.resolve("10.1.2.3"), Ok(Ipv4Addr::new(10, 1, 2, 3)));
    }

    #[test]
    fn localhost_resolves_to_loopback() {
        assert_eq!(SystemResolver.resolve("localhost"), Ok(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn invalid_name_fails() {
        assert!(SystemResolver.resolve("no-such-host.invalid").is_err());
    }

    #[test]
    fn loopback_has_a_reverse_name() {
        assert!(SystemResolver.reverse(Ipv4Addr::LOCALHOST).is_some_and(|n| !n.is_empty()));
    }
}

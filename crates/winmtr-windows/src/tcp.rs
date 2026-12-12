// SPDX-License-Identifier: GPL-2.0-only
//! TCP connection attempts with a chosen TTL, for TCP mode: plain Winsock
//! sockets, no raw sockets, no administrator rights.
#![allow(unsafe_code)] // FFI boundary; every block documents its invariants.

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, FD_SET, FIONBIO, IP_TTL, IPPROTO_IP, IPPROTO_IPV6, IPPROTO_TCP, IPV6_UNICAST_HOPS,
    LINGER, SIO_TCP_INITIAL_RTO, SO_ERROR, SO_LINGER, SOCK_STREAM, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6,
    SOCKET, SOL_SOCKET, TCP_INITIAL_RTO_PARAMETERS, TIMEVAL, WSAECONNREFUSED, WSAIoctl, closesocket, connect,
    getsockopt, ioctlsocket, select, setsockopt, socket,
};

use winmtr_app::ports::{TcpConnector, TcpOutcome};
use winmtr_domain::table::Ttl;

use crate::resolver::ensure_winsock;
use crate::sockaddr;

/// `TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS`, which Windows defines as `(UCHAR)-2`.
const NO_SYN_RETRANSMISSIONS: u8 = 0xFE;

/// How often a pending attempt looks at its cancel flag.
const SLICE: Duration = Duration::from_millis(20);

/// Opens a TCP connection to the target and closes it straight away.
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpProber;

/// A socket closed on drop with a reset, so no connection lingers in
/// TIME_WAIT and the target sees no half-open connection.
struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        let linger = LINGER { l_onoff: 1, l_linger: 0 };
        // SAFETY: `self.0` is an open socket; LINGER is SO_LINGER's value type.
        unsafe {
            setsockopt(self.0, SOL_SOCKET, SO_LINGER, Some(as_bytes(&linger)));
            closesocket(self.0);
        }
    }
}

fn as_bytes<T>(value: &T) -> &[u8] {
    // SAFETY: any initialised value can be viewed as its bytes for its lifetime.
    unsafe { std::slice::from_raw_parts(std::ptr::from_ref(value).cast::<u8>(), size_of::<T>()) }
}

/// Starts a non-blocking connect; `None` if the socket could not be set up.
/// Also returns when the SYN went out, so socket setup is not timed.
fn start(target: IpAddr, port: u16, ttl: Ttl, timeout: Duration) -> Option<(Socket, Instant)> {
    let ttl = i32::from(ttl.get());
    let family = if target.is_ipv4() { AF_INET } else { AF_INET6 };
    // SAFETY: plain socket creation; the handle is owned by `Socket` from here on.
    let socket = Socket(unsafe { socket(i32::from(family.0), SOCK_STREAM, IPPROTO_TCP.0) }.ok()?);
    let (level, name) =
        if target.is_ipv4() { (IPPROTO_IP.0, IP_TTL) } else { (IPPROTO_IPV6.0, IPV6_UNICAST_HOPS) };
    let mut non_blocking: u32 = 1;
    // SAFETY: `socket.0` is open; the option values are an i32 and a u32 out-parameter.
    unsafe {
        if setsockopt(socket.0, level, name, Some(&ttl.to_ne_bytes())) != 0
            || ioctlsocket(socket.0, FIONBIO, &raw mut non_blocking) != 0
        {
            return None;
        }
    }
    // One SYN per probe, as one echo per ICMP probe. This also stops Windows
    // from re-sending the SYN after a reset, which delays "connection
    // refused" by about two seconds.
    let rto = TCP_INITIAL_RTO_PARAMETERS {
        Rtt: u16::try_from(timeout.as_millis()).unwrap_or(u16::MAX),
        MaxSynRetransmissions: NO_SYN_RETRANSMISSIONS,
    };
    let mut returned = 0_u32;
    // SAFETY: the input buffer is a TCP_INITIAL_RTO_PARAMETERS of the size
    // passed; no output buffer, no overlapped I/O. Failure (older Windows)
    // only means slower refusals, so it is ignored.
    unsafe {
        let _ = WSAIoctl(
            socket.0,
            SIO_TCP_INITIAL_RTO,
            Some(std::ptr::from_ref(&rto).cast()),
            u32::try_from(size_of::<TCP_INITIAL_RTO_PARAMETERS>()).unwrap_or(0),
            None,
            0,
            &raw mut returned,
            None,
            None,
        );
    }
    let sent = Instant::now();
    let result = match target {
        IpAddr::V4(v4) => {
            let addr = SOCKADDR_IN { sin_port: port.to_be(), ..sockaddr::v4(v4) };
            // SAFETY: `addr` is a valid SOCKADDR_IN of the length passed.
            unsafe { connect(socket.0, std::ptr::from_ref(&addr).cast::<SOCKADDR>(), len::<SOCKADDR_IN>()) }
        }
        IpAddr::V6(v6) => {
            let addr = SOCKADDR_IN6 { sin6_port: port.to_be(), ..sockaddr::v6(v6) };
            // SAFETY: as above, for SOCKADDR_IN6.
            unsafe { connect(socket.0, std::ptr::from_ref(&addr).cast::<SOCKADDR>(), len::<SOCKADDR_IN6>()) }
        }
    };
    // A non-blocking connect returns SOCKET_ERROR (WSAEWOULDBLOCK) while pending;
    // anything else surfaces through select below.
    let _ = result;
    Some((socket, sent))
}

fn len<T>() -> i32 {
    i32::try_from(size_of::<T>()).unwrap_or(i32::MAX)
}

/// The pending error of a failed connect (`SO_ERROR`).
fn pending_error(socket: &Socket) -> i32 {
    let mut error = 0_i32;
    let mut size = len::<i32>();
    // SAFETY: `error` is an i32 buffer of the length passed.
    unsafe {
        getsockopt(
            socket.0,
            SOL_SOCKET,
            SO_ERROR,
            windows::core::PSTR(std::ptr::from_mut(&mut error).cast()),
            &raw mut size,
        );
    }
    error
}

fn set_of(socket: &Socket) -> FD_SET {
    let mut set = FD_SET { fd_count: 1, ..FD_SET::default() };
    set.fd_array[0] = socket.0;
    set
}

impl TcpConnector for TcpProber {
    fn connect(
        &self,
        target: IpAddr,
        port: u16,
        ttl: Ttl,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> TcpOutcome {
        ensure_winsock();
        let Some((socket, started)) = start(target, port, ttl, timeout) else { return TcpOutcome::NoAnswer };
        while !cancel.load(Ordering::SeqCst) {
            let left = timeout.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            let wait = left.min(SLICE);
            let tv = TIMEVAL { tv_sec: 0, tv_usec: i32::try_from(wait.as_micros()).unwrap_or(i32::MAX) };
            let (mut writable, mut failed) = (set_of(&socket), set_of(&socket));
            // SAFETY: both sets hold one open socket; `tv` outlives the call.
            let ready = unsafe {
                select(0, None, Some(&raw mut writable), Some(&raw mut failed), Some(&raw const tv))
            };
            if ready < 0 {
                break;
            }
            let rtt_us = u32::try_from(started.elapsed().as_micros()).unwrap_or(u32::MAX);
            if writable.fd_count > 0 {
                return TcpOutcome::Reached { rtt_us }; // SYN-ACK: the port is open
            }
            if failed.fd_count > 0 {
                // A reset means the target itself answered: it is reachable,
                // only that port is closed.
                return if pending_error(&socket) == WSAECONNREFUSED.0 {
                    TcpOutcome::Reached { rtt_us }
                } else {
                    TcpOutcome::NoAnswer
                };
            }
        }
        TcpOutcome::NoAnswer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};

    fn ttl(n: u8) -> Ttl {
        Ttl::new(n).unwrap()
    }

    fn attempt(target: IpAddr, port: u16) -> TcpOutcome {
        TcpProber.connect(target, port, ttl(30), Duration::from_secs(5), &AtomicBool::new(false))
    }

    #[test]
    fn an_open_port_is_reached() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(matches!(attempt(IpAddr::V4(Ipv4Addr::LOCALHOST), port), TcpOutcome::Reached { .. }));
    }

    #[test]
    fn an_open_ipv6_port_is_reached() {
        let Ok(listener) = TcpListener::bind("[::1]:0") else { return }; // no IPv6 stack
        let port = listener.local_addr().unwrap().port();
        assert!(matches!(attempt(IpAddr::V6(Ipv6Addr::LOCALHOST), port), TcpOutcome::Reached { .. }));
    }

    #[test]
    fn a_closed_port_still_means_the_host_was_reached_without_retry_delay() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); // now closed
        let outcome = attempt(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        assert!(matches!(outcome, TcpOutcome::Reached { rtt_us } if rtt_us < 500_000), "{outcome:?}");
    }

    #[test]
    fn cancel_ends_a_pending_attempt_quickly() {
        // TEST-NET-1 (RFC 5737): nothing answers there.
        let cancel = AtomicBool::new(true);
        let started = Instant::now();
        let outcome =
            TcpProber.connect(IpAddr::from([192, 0, 2, 1]), 443, ttl(30), Duration::from_secs(5), &cancel);
        assert_eq!(outcome, TcpOutcome::NoAnswer);
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}

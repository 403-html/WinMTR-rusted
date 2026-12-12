// SPDX-License-Identifier: GPL-2.0-only
//! ICMP echo through `IcmpSendEcho` (iphlpapi.dll), as upstream, and ICMPv6
//! echo through `Icmp6SendEcho2`: no raw sockets, no administrator rights.
#![allow(unsafe_code)] // FFI boundary; every block documents its invariants.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{GetLastError, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, IP_OPTION_INFORMATION, Icmp6CreateFile, Icmp6SendEcho2,
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

use winmtr_app::ports::Prober;
use winmtr_domain::options::MAX_PING_SIZE;
use winmtr_domain::outcome::{ProbeOutcome, bounded_rtt_us};
use winmtr_domain::table::Ttl;

use crate::icmp_status::{StatusKind, classify, classify_failure};
use crate::sockaddr;

/// Upstream `IPFLAG_DONT_FRAGMENT`.
const DONT_FRAGMENT: u8 = 0x02;
/// Room for the reply header, the echoed payload, and an ICMP error's quoted
/// datagram (plus, for ICMPv6, the 8-byte header and an `IO_STATUS_BLOCK`).
const REPLY_BUFFER: usize =
    size_of::<ICMP_ECHO_REPLY>() + size_of::<ICMPV6_ECHO_REPLY_LH>() + MAX_PING_SIZE as usize + 128;
/// Reply storage in u64 words, which keeps the reply header aligned.
const REPLY_WORDS: usize = REPLY_BUFFER.div_ceil(8);
/// The payload upstream sends: spaces. Requests borrow a prefix of it.
static PAYLOAD: [u8; MAX_PING_SIZE as usize] = [b' '; MAX_PING_SIZE as usize];

/// Open ICMP and ICMPv6 handles shared by all TTL workers, as upstream.
#[derive(Debug)]
pub struct IcmpProber {
    handle: HANDLE,
    /// `None` when the system has no IPv6 stack; IPv6 probes then get no reply.
    handle6: Option<HANDLE>,
}

// SAFETY: ICMP handles may be used from several threads concurrently;
// upstream calls IcmpSendEcho on one handle from 30 threads.
unsafe impl Send for IcmpProber {}
// SAFETY: see above; the handles are never mutated after creation.
unsafe impl Sync for IcmpProber {}

impl IcmpProber {
    /// Opens the ping services (upstream `IcmpCreateFile`, plus `Icmp6CreateFile`).
    ///
    /// # Errors
    /// The OS error if no IPv4 ICMP handle can be created.
    pub fn open() -> windows::core::Result<Self> {
        // SAFETY: no arguments; the returned handles are validated by the wrapper.
        let handle = unsafe { IcmpCreateFile()? };
        // SAFETY: as above.
        let handle6 = unsafe { Icmp6CreateFile() }.ok();
        Ok(Self { handle, handle6 })
    }

    fn probe_v4(
        &self,
        target: Ipv4Addr,
        request: &[u8],
        options: &IP_OPTION_INFORMATION,
        timeout_ms: u32,
    ) -> ProbeOutcome {
        let mut reply = [0_u64; REPLY_WORDS];
        let started = Instant::now();
        // SAFETY: request/reply buffers outlive the call and their sizes are passed
        // exactly; `options` is borrowed for the duration of the call.
        let count = unsafe {
            IcmpSendEcho(
                self.handle,
                u32::from_ne_bytes(target.octets()),
                request.as_ptr().cast(),
                u16::try_from(request.len()).unwrap_or(MAX_PING_SIZE),
                Some(std::ptr::from_ref(options)),
                reply.as_mut_ptr().cast(),
                u32::try_from(size_of_val(&reply)).unwrap_or(u32::MAX),
                timeout_ms,
            )
        };
        let elapsed = started.elapsed();
        if count == 0 {
            return no_reply();
        }
        // SAFETY: on success the buffer starts with an ICMP_ECHO_REPLY; it is aligned (u64 storage).
        let echo = unsafe { &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>() };
        let from = IpAddr::V4(Ipv4Addr::from(echo.Address.to_ne_bytes()));
        match classify(echo.Status) {
            StatusKind::Answer => {
                ProbeOutcome::Reply { from, rtt_us: bounded_rtt_us(echo.RoundTripTime, elapsed) }
            }
            // The address is the router that sent the error.
            StatusKind::Error(err) => ProbeOutcome::Error { err, from: Some(from) },
        }
    }

    fn probe_v6(
        &self,
        target: Ipv6Addr,
        request: &[u8],
        options: &IP_OPTION_INFORMATION,
        timeout_ms: u32,
    ) -> ProbeOutcome {
        let Some(handle) = self.handle6 else {
            return ProbeOutcome::NoReply;
        };
        let source = sockaddr::v6(Ipv6Addr::UNSPECIFIED);
        let destination = sockaddr::v6(target);
        let mut reply = [0_u64; REPLY_WORDS];
        let started = Instant::now();
        // SAFETY: synchronous call (no event, no APC); every buffer outlives it
        // and its size is passed exactly; the sockaddrs and options live on the stack.
        let count = unsafe {
            Icmp6SendEcho2(
                handle,
                None,
                None,
                None,
                &raw const source,
                &raw const destination,
                request.as_ptr().cast(),
                u16::try_from(request.len()).unwrap_or(MAX_PING_SIZE),
                Some(std::ptr::from_ref(options)),
                reply.as_mut_ptr().cast(),
                u32::try_from(size_of_val(&reply)).unwrap_or(u32::MAX),
                timeout_ms,
            )
        };
        let elapsed = started.elapsed();
        if count == 0 {
            return no_reply();
        }
        // SAFETY: on success the buffer starts with an ICMPV6_ECHO_REPLY; it is aligned (u64 storage).
        let echo = unsafe { &*reply.as_ptr().cast::<ICMPV6_ECHO_REPLY_LH>() };
        // Copy out of the packed address before use.
        let words = echo.Address.sin6_addr;
        let from = IpAddr::V6(sockaddr::ipv6_from_words(words));
        match classify(echo.Status) {
            StatusKind::Answer => {
                ProbeOutcome::Reply { from, rtt_us: bounded_rtt_us(echo.RoundTripTime, elapsed) }
            }
            StatusKind::Error(err) => ProbeOutcome::Error { err, from: Some(from) },
        }
    }
}

/// Why a call got no reply. Must run right after the call, on the same thread.
fn no_reply() -> ProbeOutcome {
    // SAFETY: no arguments; reads this thread's last-error value.
    let code = unsafe { GetLastError() }.0;
    classify_failure(code).map_or(ProbeOutcome::NoReply, ProbeOutcome::error)
}

impl Drop for IcmpProber {
    fn drop(&mut self) {
        // SAFETY: each handle came from Icmp(6)CreateFile and is closed exactly once.
        let _ = unsafe { IcmpCloseHandle(self.handle) };
        if let Some(handle6) = self.handle6 {
            // SAFETY: as above.
            let _ = unsafe { IcmpCloseHandle(handle6) };
        }
    }
}

impl Prober for IcmpProber {
    fn probe(&self, target: IpAddr, ttl: Ttl, payload_size: u16, timeout: Duration) -> ProbeOutcome {
        let request = &PAYLOAD[..usize::from(payload_size.min(MAX_PING_SIZE))];
        let options = IP_OPTION_INFORMATION {
            Ttl: ttl.get(),
            Tos: 0,
            // IPv6 routers never fragment, so the flag only applies to IPv4.
            Flags: if target.is_ipv4() { DONT_FRAGMENT } else { 0 },
            OptionsSize: 0,
            OptionsData: std::ptr::null_mut(),
        };
        let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        match target {
            IpAddr::V4(v4) => self.probe_v4(v4, request, &options, timeout_ms),
            IpAddr::V6(v6) => self.probe_v6(v6, request, &options, timeout_ms),
        }
    }

    fn can_probe(&self, target: IpAddr) -> bool {
        target.is_ipv4() || self.handle6.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_answers_from_itself() {
        let prober = IcmpProber::open().unwrap();
        let localhost = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let outcome = prober.probe(localhost, Ttl::new(1).unwrap(), 64, Duration::from_secs(2));
        assert!(matches!(outcome, ProbeOutcome::Reply { from, .. } if from == localhost), "{outcome:?}");
    }

    #[test]
    fn ipv6_loopback_answers_from_itself() {
        let prober = IcmpProber::open().unwrap();
        let localhost = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let outcome = prober.probe(localhost, Ttl::new(1).unwrap(), 64, Duration::from_secs(2));
        assert!(matches!(outcome, ProbeOutcome::Reply { from, .. } if from == localhost), "{outcome:?}");
    }

    #[test]
    fn ipv6_maximum_payload_is_accepted() {
        let prober = IcmpProber::open().unwrap();
        let outcome = prober.probe(
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            Ttl::new(30).unwrap(),
            MAX_PING_SIZE,
            Duration::from_secs(2),
        );
        assert!(matches!(outcome, ProbeOutcome::Reply { .. }), "{outcome:?}");
    }

    #[test]
    fn maximum_payload_is_accepted() {
        let prober = IcmpProber::open().unwrap();
        let outcome = prober.probe(
            Ipv4Addr::LOCALHOST.into(),
            Ttl::new(30).unwrap(),
            MAX_PING_SIZE,
            Duration::from_secs(2),
        );
        assert!(matches!(outcome, ProbeOutcome::Reply { .. }), "{outcome:?}");
    }
}

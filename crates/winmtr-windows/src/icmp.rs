// SPDX-License-Identifier: GPL-2.0-only
//! ICMP echo through `IcmpSendEcho` (iphlpapi.dll), as upstream: no raw
//! sockets, no administrator rights.
#![allow(unsafe_code)] // FFI boundary; every block documents its invariants.

use std::net::Ipv4Addr;
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IP_OPTION_INFORMATION, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

use winmtr_app::ports::Prober;
use winmtr_domain::options::MAX_PING_SIZE;
use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

use crate::icmp_status::{StatusKind, classify};

/// Upstream `IPFLAG_DONT_FRAGMENT`.
const DONT_FRAGMENT: u8 = 0x02;
/// Room for the reply header, the echoed payload, and an ICMP error's quoted datagram.
const REPLY_BUFFER: usize = size_of::<ICMP_ECHO_REPLY>() + MAX_PING_SIZE as usize + 64;

/// An open ICMP handle shared by all TTL workers, as upstream.
#[derive(Debug)]
pub struct IcmpProber {
    handle: HANDLE,
}

// SAFETY: an ICMP handle may be used from several threads concurrently;
// upstream calls IcmpSendEcho on one handle from 30 threads.
unsafe impl Send for IcmpProber {}
// SAFETY: see above; the handle is never mutated after creation.
unsafe impl Sync for IcmpProber {}

impl IcmpProber {
    /// Opens the ping service (upstream `IcmpCreateFile`).
    ///
    /// # Errors
    /// The OS error if no ICMP handle can be created.
    pub fn open() -> windows::core::Result<Self> {
        // SAFETY: no arguments; the returned handle is validated by the wrapper.
        let handle = unsafe { IcmpCreateFile()? };
        Ok(Self { handle })
    }
}

impl Drop for IcmpProber {
    fn drop(&mut self) {
        // SAFETY: the handle came from IcmpCreateFile and is closed exactly once.
        let _ = unsafe { IcmpCloseHandle(self.handle) };
    }
}

impl Prober for IcmpProber {
    fn probe(&self, target: Ipv4Addr, ttl: Ttl, payload_size: u16, timeout: Duration) -> ProbeOutcome {
        let request = vec![b' '; usize::from(payload_size.min(MAX_PING_SIZE))];
        let options = IP_OPTION_INFORMATION {
            Ttl: ttl.get(),
            Tos: 0,
            Flags: DONT_FRAGMENT,
            OptionsSize: 0,
            OptionsData: std::ptr::null_mut(),
        };
        // u64 storage keeps the reply header suitably aligned.
        let mut reply = vec![0_u64; REPLY_BUFFER.div_ceil(8)];
        let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: request/reply buffers outlive the call and their sizes are passed
        // exactly; `options` lives on the stack for the duration of the call.
        let count = unsafe {
            IcmpSendEcho(
                self.handle,
                u32::from_ne_bytes(target.octets()),
                request.as_ptr().cast(),
                u16::try_from(request.len()).unwrap_or(MAX_PING_SIZE),
                Some(&raw const options),
                reply.as_mut_ptr().cast(),
                u32::try_from(reply.len() * 8).unwrap_or(u32::MAX),
                timeout_ms,
            )
        };
        if count == 0 {
            return ProbeOutcome::NoReply;
        }
        // SAFETY: on success the buffer starts with an ICMP_ECHO_REPLY; it is aligned (u64 storage).
        let echo = unsafe { &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>() };
        match classify(echo.Status) {
            StatusKind::Answer => ProbeOutcome::Reply {
                from: Ipv4Addr::from(echo.Address.to_ne_bytes()),
                rtt_ms: echo.RoundTripTime,
            },
            StatusKind::Error(err) => ProbeOutcome::Error(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_answers_from_itself() {
        let prober = IcmpProber::open().unwrap();
        let outcome = prober.probe(Ipv4Addr::LOCALHOST, Ttl::new(1).unwrap(), 64, Duration::from_secs(2));
        assert!(
            matches!(outcome, ProbeOutcome::Reply { from, .. } if from == Ipv4Addr::LOCALHOST),
            "{outcome:?}"
        );
    }

    #[test]
    fn maximum_payload_is_accepted() {
        let prober = IcmpProber::open().unwrap();
        let outcome =
            prober.probe(Ipv4Addr::LOCALHOST, Ttl::new(30).unwrap(), MAX_PING_SIZE, Duration::from_secs(2));
        assert!(matches!(outcome, ProbeOutcome::Reply { .. }), "{outcome:?}");
    }
}

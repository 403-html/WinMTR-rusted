// SPDX-License-Identifier: GPL-2.0-only
//! TCP mode (not in upstream): for targets that drop pings.
//!
//! Each probe sends an ICMP echo and, at the same time, a TCP connection
//! attempt to the target with the same TTL. Routers on the way still show up
//! through ICMP "time exceeded"; the target shows up when it accepts or
//! refuses the connection, even if it never answers a ping.
//!
//! A TCP-only trace is not possible here: Windows tells a program nothing
//! about the routers that drop its TCP packets (that needs raw sockets, which
//! Windows does not allow for TCP, or a packet-capture driver).

use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

use crate::ports::{Prober, TcpConnector, TcpOutcome};

/// Whether the answers so far settle the probe, and as what. The first
/// answer that locates the probe wins: a router's ICMP reply (the TCP attempt
/// died at that router too), or the target over ICMP or TCP. Otherwise both
/// answers are needed, and ICMP's says why nothing came back.
pub fn decide(target: IpAddr, icmp: Option<ProbeOutcome>, tcp: Option<TcpOutcome>) -> Option<ProbeOutcome> {
    match (icmp, tcp) {
        (Some(reply @ ProbeOutcome::Reply { .. }), _) => Some(reply),
        (_, Some(TcpOutcome::Reached { rtt_ms })) => Some(ProbeOutcome::Reply { from: target, rtt_ms }),
        (Some(icmp), Some(TcpOutcome::NoAnswer)) => Some(icmp),
        _ => None,
    }
}

enum Answer {
    Icmp(ProbeOutcome),
    Tcp(TcpOutcome),
}

/// One probe in TCP mode: an ICMP echo and a TCP attempt with the same TTL,
/// sent together; returns as soon as [`decide`] can. A TCP attempt still
/// running is cancelled; an ICMP echo still waiting ends on its own timeout.
pub fn probe(
    icmp: &Arc<dyn Prober>,
    tcp: &Arc<dyn TcpConnector>,
    target: IpAddr,
    port: u16,
    ttl: Ttl,
    payload_size: u16,
    timeout: Duration,
) -> ProbeOutcome {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let (icmp, tx) = (Arc::clone(icmp), tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Answer::Icmp(icmp.probe(target, ttl, payload_size, timeout)));
        });
    }
    {
        let (tcp, cancel) = (Arc::clone(tcp), Arc::clone(&cancel));
        std::thread::spawn(move || {
            let _ = tx.send(Answer::Tcp(tcp.connect(target, port, ttl, timeout, &cancel)));
        });
    }
    let (mut echo, mut attempt) = (None, None);
    let decided = loop {
        match rx.recv() {
            Ok(Answer::Icmp(o)) => echo = Some(o),
            Ok(Answer::Tcp(o)) => attempt = Some(o),
            Err(_) => break ProbeOutcome::NoReply,
        }
        if let Some(outcome) = decide(target, echo, attempt) {
            break outcome;
        }
    };
    cancel.store(true, Ordering::SeqCst);
    decided
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use winmtr_domain::outcome::IcmpError;

    const TARGET: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(8, 8, 8, 8));
    const ROUTER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 1));
    const REACHED: TcpOutcome = TcpOutcome::Reached { rtt_ms: 12 };

    #[test]
    fn a_router_answering_icmp_settles_it_alone() {
        let icmp = ProbeOutcome::Reply { from: ROUTER, rtt_ms: 3 };
        assert_eq!(decide(TARGET, Some(icmp), None), Some(icmp));
    }

    #[test]
    fn the_target_reached_over_tcp_counts_when_it_drops_pings() {
        let reached = Some(ProbeOutcome::Reply { from: TARGET, rtt_ms: 12 });
        assert_eq!(decide(TARGET, None, Some(REACHED)), reached);
        assert_eq!(decide(TARGET, Some(ProbeOutcome::NoReply), Some(REACHED)), reached);
        let err = ProbeOutcome::Error(IcmpError::DestinationHostUnreachable);
        assert_eq!(decide(TARGET, Some(err), Some(REACHED)), reached);
    }

    #[test]
    fn a_target_answering_pings_needs_no_tcp() {
        let echo = ProbeOutcome::Reply { from: TARGET, rtt_ms: 10 };
        assert_eq!(decide(TARGET, Some(echo), None), Some(echo));
    }

    #[test]
    fn otherwise_both_answers_are_needed_and_icmp_says_why() {
        assert_eq!(decide(TARGET, Some(ProbeOutcome::NoReply), None), None);
        assert_eq!(decide(TARGET, None, Some(TcpOutcome::NoAnswer)), None);
        let err = ProbeOutcome::Error(IcmpError::DestinationNetUnreachable);
        assert_eq!(decide(TARGET, Some(err), Some(TcpOutcome::NoAnswer)), Some(err));
    }

    struct InstantRouter;
    impl Prober for InstantRouter {
        fn probe(&self, _: IpAddr, _: Ttl, _: u16, _: Duration) -> ProbeOutcome {
            ProbeOutcome::Reply { from: ROUTER, rtt_ms: 1 }
        }
    }

    /// Never answers; returns only when cancelled, and says whether it was.
    struct Hanging(mpsc::Sender<bool>);
    impl TcpConnector for Hanging {
        fn connect(&self, _: IpAddr, _: u16, _: Ttl, timeout: Duration, cancel: &AtomicBool) -> TcpOutcome {
            let deadline = Instant::now() + timeout;
            while !cancel.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = self.0.send(cancel.load(Ordering::SeqCst));
            TcpOutcome::NoAnswer
        }
    }

    #[test]
    fn a_router_reply_returns_at_once_and_cancels_the_tcp_attempt() {
        let (tx, cancelled) = mpsc::channel();
        let icmp: Arc<dyn Prober> = Arc::new(InstantRouter);
        let tcp: Arc<dyn TcpConnector> = Arc::new(Hanging(tx));
        let started = Instant::now();
        let ttl = Ttl::new(1).unwrap();
        let outcome = probe(&icmp, &tcp, TARGET, 443, ttl, 64, Duration::from_secs(5));
        assert_eq!(outcome, ProbeOutcome::Reply { from: ROUTER, rtt_ms: 1 });
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(cancelled.recv_timeout(Duration::from_secs(2)), Ok(true));
    }
}

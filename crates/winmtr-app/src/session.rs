// SPDX-License-Identifier: GPL-2.0-only
//! A running trace (upstream `WinMTRNet::DoTrace` + `TraceThread` + `DnsResolverThread`).
//!
//! Concurrency design: one worker thread per TTL sends [`Update`]s over a
//! channel to a single aggregator thread, which is the only writer of the
//! [`HopTable`]. Readers take cloned snapshots. Reverse-DNS jobs report back
//! through the same channel. The session is finished once every worker and
//! DNS job has dropped its sender.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use winmtr_domain::asn::{AsInfo, is_public};
use winmtr_domain::cycles::Cycles;
use winmtr_domain::options::Options;
use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::{HopTable, MAX_HOPS, Ttl};

use crate::asn_lookup::lookup_as;
use crate::ports::{ECHO_TIMEOUT, Prober, Resolver, Sleeper, StopSignal, TcpConnector, TxtLookup};
use crate::tcp_assist;

/// Collaborators a session needs.
#[derive(Clone)]
pub struct SessionDeps {
    pub prober: Arc<dyn Prober>,
    pub resolver: Arc<dyn Resolver>,
    pub sleeper: Arc<dyn Sleeper>,
    /// TXT queries for the optional AS lookup.
    pub txt: Arc<dyn TxtLookup>,
    /// TCP connection attempts for TCP mode.
    pub tcp: Arc<dyn TcpConnector>,
}

impl std::fmt::Debug for SessionDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionDeps").finish_non_exhaustive()
    }
}

/// Handle to a running trace.
#[derive(Debug)]
pub struct TraceSession {
    shared: Arc<Shared>,
    aggregator: Option<JoinHandle<()>>,
}

#[derive(Debug)]
struct Shared {
    stop: StopSignal,
    visible_hops: AtomicUsize,
    table: Mutex<HopTable>,
}

/// Messages to the aggregator, the single writer of the table.
enum Update {
    Probe(Ttl, ProbeOutcome),
    Name(Ttl, Option<String>),
    As(Ttl, Option<AsInfo>),
    WorkerDone,
}

impl TraceSession {
    /// Starts probing `target` with `options`: one worker per TTL 1..=30,
    /// until [`stop`](Self::stop).
    pub fn start(target: IpAddr, options: Options, deps: SessionDeps) -> Self {
        Self::spawn(target, options, None, deps)
    }

    /// Like [`start`](Self::start), but each worker sends at most `cycles`
    /// probes and then ends on its own (command-line report mode).
    pub fn start_cycles(target: IpAddr, options: Options, cycles: Cycles, deps: SessionDeps) -> Self {
        Self::spawn(target, options, Some(cycles.get()), deps)
    }

    fn spawn(target: IpAddr, options: Options, cycles: Option<u32>, deps: SessionDeps) -> Self {
        let shared = Arc::new(Shared {
            stop: StopSignal::default(),
            visible_hops: AtomicUsize::new(MAX_HOPS),
            table: Mutex::new(HopTable::new(target).starting_at(options.first_hop())),
        });
        let (tx, rx) = mpsc::channel();
        let ttls: Vec<Ttl> = Ttl::all().filter(|t| *t >= options.first_hop()).collect();
        let workers = ttls.len();
        for ttl in ttls {
            let worker =
                Worker { ttl, target, options, cycles, shared: Arc::clone(&shared), deps: deps.clone() };
            let tx = tx.clone();
            std::thread::spawn(move || worker.run(&tx));
        }
        let aggregator = Aggregator { shared: Arc::clone(&shared), deps, options, tx, workers };
        let handle = std::thread::spawn(move || aggregator.run(&rx));
        Self { shared, aggregator: Some(handle) }
    }

    /// Asks every worker to stop after its in-flight probe (upstream `StopTrace`).
    pub fn stop(&self) {
        self.shared.stop.stop();
    }

    /// True once all workers and DNS jobs have ended.
    pub fn is_finished(&self) -> bool {
        self.aggregator.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Blocks until every worker and DNS job has ended, then returns the final table.
    pub fn wait(mut self) -> HopTable {
        if let Some(handle) = self.aggregator.take() {
            let _ = handle.join();
        }
        self.snapshot()
    }

    /// A consistent copy of the current table.
    pub fn snapshot(&self) -> HopTable {
        self.shared.table.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for TraceSession {
    /// Never blocks the caller: workers finish their in-flight probe in the background.
    fn drop(&mut self) {
        self.stop();
    }
}

/// Probes one TTL in a loop (upstream `TraceThread`).
struct Worker {
    ttl: Ttl,
    target: IpAddr,
    options: Options,
    /// Probes to send before ending; `None` means until stopped.
    cycles: Option<u32>,
    shared: Arc<Shared>,
    deps: SessionDeps,
}

impl Worker {
    fn run(self, tx: &mpsc::Sender<Update>) {
        let interval = Duration::from_millis(self.options.interval_ms().into());
        let mut sent = 0_u32;
        while !self.shared.stop.is_stopped()
            && usize::from(self.ttl.get()) <= self.shared.visible_hops.load(Ordering::SeqCst)
            && self.cycles.is_none_or(|max| sent < max)
        {
            sent += 1;
            let started = Instant::now();
            let size = self.options.ping_size();
            let outcome = match self.options.tcp_port() {
                None => self.deps.prober.probe(self.target, self.ttl, size, ECHO_TIMEOUT),
                Some(port) => tcp_assist::probe(
                    &self.deps.prober,
                    &self.deps.tcp,
                    self.target,
                    port,
                    self.ttl,
                    size,
                    ECHO_TIMEOUT,
                ),
            };
            if tx.send(Update::Probe(self.ttl, outcome)).is_err() {
                break;
            }
            // One probe per interval: wait out what the probe did not use.
            let used = match outcome {
                ProbeOutcome::Reply { rtt_ms, .. } => Duration::from_millis(rtt_ms.into()),
                ProbeOutcome::Error(_) | ProbeOutcome::NoReply => started.elapsed(),
            };
            if let Some(wait) = interval.checked_sub(used).filter(|w| !w.is_zero()) {
                self.deps.sleeper.sleep(wait, &self.shared.stop);
            }
        }
        let _ = tx.send(Update::WorkerDone);
    }
}

/// Folds updates into the table and starts reverse-DNS jobs.
struct Aggregator {
    shared: Arc<Shared>,
    deps: SessionDeps,
    options: Options,
    tx: mpsc::Sender<Update>,
    /// Workers started, one per probed TTL.
    workers: usize,
}

impl Aggregator {
    fn run(self, rx: &mpsc::Receiver<Update>) {
        let mut workers = self.workers;
        let mut dns_pending = 0_usize;
        while workers > 0 || dns_pending > 0 {
            let Ok(update) = rx.recv() else { break };
            match update {
                Update::Probe(ttl, outcome) => dns_pending += self.record(ttl, outcome),
                Update::Name(ttl, name) => {
                    dns_pending -= 1;
                    if let Some(name) = name {
                        self.table().set_label(ttl, name);
                    }
                }
                Update::As(ttl, info) => {
                    dns_pending -= 1;
                    if let Some(info) = info {
                        self.table().set_as_info(ttl, info);
                    }
                }
                Update::WorkerDone => workers -= 1,
            }
        }
    }

    /// Records an outcome; returns how many lookups (reverse DNS, AS) were started.
    fn record(&self, ttl: Ttl, outcome: ProbeOutcome) -> usize {
        let mut table = self.table();
        let had_address = table.hop(ttl).address().is_some();
        table.record(ttl, outcome);
        self.shared.visible_hops.store(table.visible_hops(), Ordering::SeqCst);
        let discovered = table.hop(ttl).address().filter(|_| !had_address);
        drop(table);
        let Some(addr) = discovered else { return 0 };
        let mut started = 0;
        if self.options.resolve_names() {
            let resolver = Arc::clone(&self.deps.resolver);
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Update::Name(ttl, resolver.reverse(addr)));
            });
            started += 1;
        }
        if self.options.as_lookup() && is_public(addr) {
            let txt = Arc::clone(&self.deps.txt);
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Update::As(ttl, lookup_as(txt.as_ref(), addr)));
            });
            started += 1;
        }
        started
    }

    fn table(&self) -> std::sync::MutexGuard<'_, HopTable> {
        self.shared.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeNetwork, FakeResolver, FakeTcp, FakeTxt, NoSleep};

    const TARGET: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(8, 8, 8, 8));

    fn deps(net: FakeNetwork, resolver: FakeResolver) -> SessionDeps {
        SessionDeps {
            prober: Arc::new(net),
            resolver: Arc::new(resolver),
            sleeper: Arc::new(NoSleep),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        }
    }

    fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cond() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn ttl(n: u8) -> Ttl {
        Ttl::new(n).unwrap()
    }

    fn three_hop_route() -> FakeNetwork {
        FakeNetwork::route(&[([10, 0, 0, 1], 1), ([10, 0, 0, 2], 5), ([8, 8, 8, 8], 9)])
    }

    #[test]
    fn traces_until_target_and_shows_only_hops_up_to_it() {
        let s =
            TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), FakeResolver::default()));
        wait_until("three hops", || {
            let t = s.snapshot();
            t.visible_hops() == 3 && t.visible().iter().all(|h| h.stats().received() > 0)
        });
        let t = s.snapshot();
        assert_eq!(t.hop(ttl(1)).address(), Some(IpAddr::from([10, 0, 0, 1])));
        assert_eq!(t.hop(ttl(3)).address(), Some(TARGET));
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn tcp_mode_finds_a_target_that_drops_pings() {
        // Two routers answer ICMP; the target (hop 3) drops pings but answers TCP.
        let net =
            FakeNetwork::route(&[([10, 0, 0, 1], 1), ([10, 0, 0, 2], 5)]).with(3, ProbeOutcome::NoReply);
        let net = (3..=30).fold(net, |n, t| n.with(t, ProbeOutcome::NoReply));
        let tcp = Arc::new(FakeTcp::reached_at(3, 20));
        let d = SessionDeps { tcp: tcp.clone(), ..deps(net, FakeResolver::default()) };
        let s = TraceSession::start(TARGET, Options::default().with_tcp_port(Some(443)), d);
        wait_until("all three hops", || {
            let t = s.snapshot();
            t.visible_hops() == 3 && t.visible().iter().all(|h| h.address().is_some())
        });
        let t = s.snapshot();
        assert_eq!(t.hop(ttl(1)).address(), Some(IpAddr::from([10, 0, 0, 1])));
        assert_eq!(t.hop(ttl(3)).address(), Some(TARGET));
        s.stop();
        wait_until("finish", || s.is_finished());
        assert!(tcp.ports.lock().unwrap().iter().all(|p| *p == 443));
    }

    #[test]
    fn icmp_mode_makes_no_tcp_attempts() {
        let tcp = Arc::new(FakeTcp::reached_at(1, 1));
        let d = SessionDeps { tcp: tcp.clone(), ..deps(three_hop_route(), FakeResolver::default()) };
        let s = TraceSession::start(TARGET, Options::default(), d);
        wait_until("three hops", || s.snapshot().visible_hops() == 3);
        s.stop();
        wait_until("finish", || s.is_finished());
        assert!(tcp.ports.lock().unwrap().is_empty());
    }

    #[test]
    fn workers_beyond_the_target_exit_on_their_own() {
        let s =
            TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), FakeResolver::default()));
        wait_until("target found", || s.snapshot().visible_hops() == 3);
        // Give the far workers a moment to notice, then make sure their counters freeze.
        std::thread::sleep(Duration::from_millis(50));
        let before = s.snapshot().hop(ttl(20)).stats().sent();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(s.snapshot().hop(ttl(20)).stats().sent(), before);
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn cycle_limit_sends_exactly_that_many_probes_per_visible_hop_then_ends() {
        let cycles = Cycles::from_arg(Some(4)).unwrap();
        let s = TraceSession::start_cycles(
            TARGET,
            Options::default(),
            cycles,
            deps(three_hop_route(), FakeResolver::default()),
        );
        let t = s.wait();
        assert_eq!(t.visible_hops(), 3);
        assert!(t.visible().iter().all(|h| h.stats().sent() == 4), "{t:?}");
    }

    #[test]
    fn wait_includes_names_resolved_before_the_end() {
        let resolver = FakeResolver::default().ptr([10, 0, 0, 1], "gw.lan");
        let cycles = Cycles::from_arg(Some(1)).unwrap();
        let t =
            TraceSession::start_cycles(TARGET, Options::default(), cycles, deps(three_hop_route(), resolver))
                .wait();
        assert_eq!(t.hop(ttl(1)).display_name(), "gw.lan");
    }

    fn cymru() -> FakeTxt {
        FakeTxt::default()
            .record("8.8.8.8.origin.asn.cymru.com", "15169 | 8.8.8.0/24 | US | arin | 2023-12-28")
            .record("AS15169.asn.cymru.com", "15169 | US | arin | 2000-03-30 | GOOGLE - Google LLC, US")
    }

    #[test]
    fn as_lookup_labels_public_hops_and_skips_private_ones() {
        let txt = Arc::new(cymru());
        let mut d = deps(three_hop_route(), FakeResolver::default());
        d.txt = txt.clone();
        let options = Options::default().with_as_lookup(true);
        let t = TraceSession::start_cycles(TARGET, options, Cycles::from_arg(Some(1)).unwrap(), d).wait();
        assert_eq!(t.hop(ttl(3)).display_name(), "AS15169 8.8.8.8");
        assert_eq!(t.hop(ttl(3)).as_info().and_then(|a| a.owner.as_deref()), Some("GOOGLE - Google LLC, US"));
        assert_eq!(t.hop(ttl(1)).display_name(), "10.0.0.1");
        let asked = txt.asked.lock().unwrap().clone();
        assert!(asked.iter().all(|n| !n.contains("0.0.10")), "{asked:?}");
    }

    #[test]
    fn as_lookup_is_off_by_default_and_sends_nothing() {
        let txt = Arc::new(cymru());
        let mut d = deps(three_hop_route(), FakeResolver::default());
        d.txt = txt.clone();
        let t = TraceSession::start_cycles(TARGET, Options::default(), Cycles::from_arg(Some(1)).unwrap(), d)
            .wait();
        assert_eq!(t.hop(ttl(3)).display_name(), "8.8.8.8");
        assert_eq!(*txt.asked.lock().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn first_hop_skips_earlier_ttls_entirely() {
        let options = Options::default().with_first_hop(ttl(2));
        let t = TraceSession::start_cycles(
            TARGET,
            options,
            Cycles::from_arg(Some(2)).unwrap(),
            deps(three_hop_route(), FakeResolver::default()),
        )
        .wait();
        assert_eq!(t.hop(ttl(1)).stats().sent(), 0);
        assert_eq!(t.visible().len(), 2);
        assert!(t.visible().iter().all(|h| h.stats().sent() == 2), "{t:?}");
        assert_eq!(t.visible()[1].address(), Some(TARGET));
    }

    #[test]
    fn stop_interrupts_a_long_interval_wait() {
        let d = SessionDeps {
            sleeper: Arc::new(crate::ports::ThreadSleeper),
            ..deps(three_hop_route(), FakeResolver::default())
        };
        let hour = Options::new(3600.0, 64, 128, false).unwrap();
        let s = TraceSession::start(TARGET, hour, d);
        wait_until("three hops", || s.snapshot().visible().iter().all(|h| h.stats().sent() > 0));
        let asked = Instant::now();
        s.stop();
        wait_until("finish", || s.is_finished());
        assert!(asked.elapsed() < Duration::from_secs(1), "stop took {:?}", asked.elapsed());
    }

    #[test]
    fn stop_ends_the_session() {
        let s =
            TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), FakeResolver::default()));
        assert!(!s.is_finished());
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn resolves_hop_names_when_enabled() {
        let resolver = FakeResolver::default().ptr([10, 0, 0, 1], "gw.lan");
        let s = TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), resolver));
        wait_until("name", || s.snapshot().hop(ttl(1)).display_name() == "gw.lan");
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn unresolvable_hop_keeps_its_address_as_name() {
        let s =
            TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), FakeResolver::default()));
        wait_until("hop 2", || s.snapshot().hop(ttl(2)).address().is_some());
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(s.snapshot().hop(ttl(2)).display_name(), "10.0.0.2");
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn does_not_resolve_names_in_numeric_mode() {
        let resolver = FakeResolver::default().ptr([10, 0, 0, 1], "gw.lan");
        let numeric = Options::new(1.0, 64, 128, false).unwrap();
        let s = TraceSession::start(TARGET, numeric, deps(three_hop_route(), resolver));
        wait_until("hop 1", || s.snapshot().hop(ttl(1)).address().is_some());
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(s.snapshot().hop(ttl(1)).display_name(), "10.0.0.1");
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn icmp_errors_label_the_hop() {
        use winmtr_domain::outcome::IcmpError;
        let net = three_hop_route().with(2, ProbeOutcome::Error(IcmpError::DestinationNetUnreachable));
        let s = TraceSession::start(TARGET, Options::default(), deps(net, FakeResolver::default()));
        wait_until("label", || s.snapshot().hop(ttl(2)).display_name() == "Destination network unreachable.");
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    #[test]
    fn sleeps_interval_minus_rtt_after_a_reply() {
        use std::sync::Mutex as StdMutex;
        #[derive(Default)]
        struct Recorder(StdMutex<Vec<Duration>>);
        impl Sleeper for Recorder {
            fn sleep(&self, d: Duration, _: &StopSignal) {
                self.0.lock().unwrap().push(d);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let recorder = Arc::new(Recorder::default());
        let net = FakeNetwork::route(&[([8, 8, 8, 8], 300)]);
        let d = SessionDeps {
            prober: Arc::new(net),
            resolver: Arc::new(FakeResolver::default()),
            sleeper: recorder.clone(),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        };
        let s = TraceSession::start(TARGET, Options::default(), d);
        wait_until("a sleep", || !recorder.0.lock().unwrap().is_empty());
        s.stop();
        wait_until("finish", || s.is_finished());
        assert!(recorder.0.lock().unwrap().iter().all(|d| *d == Duration::from_millis(700)));
    }

    /// Records sleeps; the session under test uses a fixed one-hop route.
    #[derive(Default)]
    struct SleepLog(std::sync::Mutex<Vec<Duration>>);
    impl Sleeper for SleepLog {
        fn sleep(&self, d: Duration, _: &StopSignal) {
            self.0.lock().unwrap().push(d);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn sleeps_after(outcome: ProbeOutcome, interval_secs: f64) -> Vec<Duration> {
        let log = Arc::new(SleepLog::default());
        let d = SessionDeps {
            prober: Arc::new(FakeNetwork::default().with(1, outcome)),
            resolver: Arc::new(FakeResolver::default()),
            sleeper: log.clone(),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        };
        let options = Options::new(interval_secs, 64, 128, false).unwrap();
        TraceSession::start_cycles(TARGET, options, Cycles::from_arg(Some(3)).unwrap(), d).wait();
        log.0.lock().unwrap().clone()
    }

    #[test]
    fn a_probe_that_fails_at_once_still_waits_for_the_interval() {
        let sleeps = sleeps_after(ProbeOutcome::NoReply, 1.0);
        assert!(sleeps.len() >= 3, "{sleeps:?}");
        assert!(sleeps.iter().all(|d| *d > Duration::from_millis(900)), "{sleeps:?}");
    }

    #[test]
    fn an_icmp_error_waits_for_the_rest_of_the_interval() {
        use winmtr_domain::outcome::IcmpError;
        let sleeps = sleeps_after(ProbeOutcome::Error(IcmpError::PingBlocked), 1.0);
        assert!(sleeps.len() >= 3, "{sleeps:?}");
        assert!(sleeps.iter().all(|d| *d > Duration::from_millis(900) && *d <= Duration::from_secs(1)));
    }

    #[test]
    fn a_probe_that_used_the_whole_interval_does_not_wait() {
        struct Slow;
        impl Prober for Slow {
            fn probe(&self, _: IpAddr, _: Ttl, _: u16, _: Duration) -> ProbeOutcome {
                std::thread::sleep(Duration::from_millis(150));
                ProbeOutcome::NoReply
            }
        }
        let log = Arc::new(SleepLog::default());
        let d = SessionDeps {
            prober: Arc::new(Slow),
            resolver: Arc::new(FakeResolver::default()),
            sleeper: log.clone(),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        };
        // 100 ms interval, 150 ms probes: like a 5 s timeout with a 1 s interval.
        let options = Options::new(0.1, 64, 128, false).unwrap();
        TraceSession::start_cycles(TARGET, options, Cycles::from_arg(Some(2)).unwrap(), d).wait();
        assert_eq!(*log.0.lock().unwrap(), Vec::<Duration>::new());
    }

    #[test]
    fn a_long_run_starts_at_most_one_lookup_per_hop() {
        #[derive(Default)]
        struct Counting(std::sync::atomic::AtomicUsize);
        impl Resolver for Counting {
            fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, crate::ports::ResolveError> {
                Err(crate::ports::ResolveError { host: host.to_owned() })
            }
            fn reverse(&self, _: IpAddr) -> Option<String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                None
            }
        }
        let resolver = Arc::new(Counting::default());
        let d = SessionDeps {
            prober: Arc::new(three_hop_route()),
            resolver: resolver.clone(),
            sleeper: Arc::new(NoSleep),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        };
        let t =
            TraceSession::start_cycles(TARGET, Options::default(), Cycles::from_arg(Some(500)).unwrap(), d)
                .wait();
        assert!(t.visible().iter().all(|h| h.stats().sent() == 500));
        assert!(resolver.0.load(Ordering::SeqCst) <= winmtr_domain::table::MAX_HOPS);
    }

    #[test]
    fn a_reply_slower_than_the_interval_is_reported_in_full() {
        use winmtr_domain::report::ReportRow;
        let net = FakeNetwork::route(&[([10, 0, 0, 1], 4_500), ([8, 8, 8, 8], 4_900)]);
        let t = TraceSession::start_cycles(
            TARGET,
            Options::default(),
            Cycles::from_arg(Some(3)).unwrap(),
            deps(net, FakeResolver::default()),
        )
        .wait();
        let rows: Vec<_> = t.visible().iter().map(ReportRow::from_hop).collect();
        let summary: Vec<_> =
            rows.iter().map(|r| (r.loss_percent, r.received, r.best_ms, r.worst_ms, r.last_ms)).collect();
        assert_eq!(summary, [(0, 3, 4_500, 4_500, 4_500), (0, 3, 4_900, 4_900, 4_900)]);
    }
}

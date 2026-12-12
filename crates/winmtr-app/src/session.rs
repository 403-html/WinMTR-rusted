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
use std::time::Duration;

use winmtr_domain::asn::{AsInfo, is_public};
use winmtr_domain::cycles::Cycles;
use winmtr_domain::options::Options;
use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::{HopTable, MAX_HOPS, Ttl};

use crate::asn_lookup::lookup_as;
use crate::ports::{ECHO_TIMEOUT, Prober, Resolver, Sleeper, StopSignal, TcpConnector, TxtLookup};
use crate::tcp_assist;
use crate::threads;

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
    /// How many hops to probe. A hint read on its own, so `Relaxed` is enough:
    /// a worker that sees it a probe late only sends one probe more or less.
    visible_hops: AtomicUsize,
    /// Copy-on-write: snapshots share it until the aggregator next writes.
    table: Mutex<Arc<HopTable>>,
    /// Probe worker threads alive right now.
    running_workers: AtomicUsize,
}

/// Hops start spread over one interval, but never over more than this.
const MAX_STAGGER: Duration = Duration::from_secs(1);

/// The start offset of the `i`-th of `n` workers within `spread`.
fn stagger(spread: Duration, i: usize, n: usize) -> Duration {
    let (i, n) = (u32::try_from(i).unwrap_or(u32::MAX), u32::try_from(n.max(1)).unwrap_or(u32::MAX));
    spread * i / n
}

/// A TTL's place in per-hop arrays.
fn slot(ttl: Ttl) -> usize {
    usize::from(ttl.get()) - 1
}

/// Messages to the aggregator, the single writer of the table.
enum Update {
    Probe(Ttl, ProbeOutcome),
    Name(Ttl, Option<String>),
    As(Ttl, Option<AsInfo>),
    WorkerDone,
    /// A live trace's worker found itself beyond the end of the path and ended;
    /// the aggregator starts it again if the path grows.
    WorkerParked(Ttl),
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
            table: Mutex::new(Arc::new(HopTable::new(target).starting_at(options.first_hop()))),
            running_workers: AtomicUsize::new(0),
        });
        let (tx, rx) = mpsc::channel();
        let ttls: Vec<Ttl> = Ttl::all().filter(|t| *t >= options.first_hop()).collect();
        let workers = ttls.len();
        let spread = Duration::from_millis(options.interval_ms().into()).min(MAX_STAGGER);
        let mut running = [false; MAX_HOPS];
        for (i, ttl) in ttls.into_iter().enumerate() {
            let phase = stagger(spread, i, workers);
            Worker { ttl, target, options, cycles, phase, shared: Arc::clone(&shared), deps: deps.clone() }
                .spawn(tx.clone());
            running[slot(ttl)] = true;
        }
        let aggregator =
            Aggregator { shared: Arc::clone(&shared), deps, options, target, cycles, tx, workers, running };
        let handle = threads::spawn("trace aggregator".into(), move || aggregator.run(&rx));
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
        Arc::unwrap_or_clone(self.snapshot())
    }

    /// A consistent view of the current table. Snapshots taken between two
    /// updates share one copy; the next update copies it (`Arc::make_mut`).
    pub fn snapshot(&self) -> Arc<HopTable> {
        Arc::clone(&self.shared.table.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Probe worker threads alive right now.
    #[cfg(test)]
    fn running_workers(&self) -> usize {
        self.shared.running_workers.load(Ordering::Relaxed)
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
    /// Delay before the first probe, staggering the hops.
    phase: Duration,
    shared: Arc<Shared>,
    deps: SessionDeps,
}

impl Worker {
    /// Runs the worker on its own thread.
    fn spawn(self, tx: mpsc::Sender<Update>) {
        self.shared.running_workers.fetch_add(1, Ordering::Relaxed);
        threads::spawn(format!("probe ttl {}", self.ttl.get()), move || {
            let end = self.run(&tx);
            self.shared.running_workers.fetch_sub(1, Ordering::Relaxed);
            let _ = tx.send(end);
        });
    }

    /// Probes until stopped, done, or (live trace) beyond the end of the path;
    /// returns the message that tells the aggregator which.
    fn run(&self, tx: &mpsc::Sender<Update>) -> Update {
        let interval = Duration::from_millis(self.options.interval_ms().into());
        let clock = &self.deps.sleeper;
        // Each probe is due one interval after the previous one was due, so
        // waits never drift; the first is offset by `phase` so hops do not
        // all send at the same instant.
        let mut due = clock.now() + self.phase;
        let mut sent = 0_u32;
        let mut router_answered = false;
        loop {
            if let Some(wait) = due.checked_duration_since(clock.now()).filter(|w| !w.is_zero()) {
                self.deps.sleeper.sleep(wait, &self.shared.stop);
            }
            if self.shared.stop.is_stopped() || self.cycles.is_some_and(|max| sent >= max) {
                break;
            }
            if usize::from(self.ttl.get()) > self.shared.visible_hops.load(Ordering::Relaxed) {
                // Beyond the target or the end of the path. A report run is
                // done here; in a live trace the thread ends, and the
                // aggregator starts it again if the path grows.
                if self.cycles.is_some() {
                    break;
                }
                return Update::WorkerParked(self.ttl);
            }
            sent += 1;
            let size = self.options.ping_size();
            // Where a router answered last time, a SYN would only expire there
            // too: Windows never reports that, and it costs the router a second
            // time-exceeded message that rate limits may take from the echo.
            let tcp_port = self.options.tcp_port().filter(|_| !router_answered);
            let outcome = match tcp_port {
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
            router_answered = matches!(outcome, ProbeOutcome::Reply { from, .. } if from != self.target);
            if tx.send(Update::Probe(self.ttl, outcome)).is_err()
                || self.cycles.is_some_and(|max| sent >= max)
            {
                break;
            }
            // A probe that overran the interval is followed at once, without
            // a burst of make-up probes.
            due = (due + interval).max(clock.now());
        }
        Update::WorkerDone
    }
}

/// Folds updates into the table and starts reverse-DNS jobs.
struct Aggregator {
    shared: Arc<Shared>,
    deps: SessionDeps,
    options: Options,
    target: IpAddr,
    /// Probes per worker in a report run; `None` for a live trace.
    cycles: Option<u32>,
    tx: mpsc::Sender<Update>,
    /// Workers running, one per probed TTL.
    workers: usize,
    /// Which TTLs have a running worker.
    running: [bool; MAX_HOPS],
}

impl Aggregator {
    fn run(mut self, rx: &mpsc::Receiver<Update>) {
        let mut dns_pending = 0_usize;
        // A live trace always keeps the worker of its last visible hop, so
        // `workers` only reaches 0 once the trace is stopped or done.
        while self.workers > 0 || dns_pending > 0 {
            let Ok(update) = rx.recv() else { break };
            match update {
                Update::Probe(ttl, outcome) => {
                    dns_pending += self.record(ttl, outcome);
                    self.resume_parked();
                }
                Update::Name(ttl, name) => {
                    dns_pending -= 1;
                    if let Some(name) = name {
                        self.edit(|t| t.set_label(ttl, name));
                    }
                }
                Update::As(ttl, info) => {
                    dns_pending -= 1;
                    if let Some(info) = info {
                        self.edit(|t| t.set_as_info(ttl, info));
                    }
                }
                Update::WorkerDone => self.workers -= 1,
                Update::WorkerParked(ttl) => {
                    self.workers -= 1;
                    self.running[slot(ttl)] = false;
                    // The path may have grown again since the worker looked.
                    self.resume_parked();
                }
            }
        }
    }

    /// Starts a worker again for every hop up to the end of the path that has
    /// none (live trace only).
    fn resume_parked(&mut self) {
        if self.cycles.is_some() || self.shared.stop.is_stopped() {
            return;
        }
        let visible = self.shared.visible_hops.load(Ordering::Relaxed);
        for ttl in Ttl::all().filter(|t| *t >= self.options.first_hop() && usize::from(t.get()) <= visible) {
            if !self.running[slot(ttl)] {
                self.running[slot(ttl)] = true;
                self.workers += 1;
                let worker = Worker {
                    ttl,
                    target: self.target,
                    options: self.options,
                    cycles: None,
                    phase: Duration::ZERO,
                    shared: Arc::clone(&self.shared),
                    deps: self.deps.clone(),
                };
                worker.spawn(self.tx.clone());
            }
        }
    }

    /// Records an outcome; returns how many lookups (reverse DNS, AS) were started.
    fn record(&self, ttl: Ttl, outcome: ProbeOutcome) -> usize {
        let discovered = self.edit(|table| {
            let had_address = table.hop(ttl).address().is_some();
            table.record(ttl, outcome);
            self.shared.visible_hops.store(table.visible_hops(), Ordering::Relaxed);
            table.hop(ttl).address().filter(|_| !had_address)
        });
        let Some(addr) = discovered else { return 0 };
        let mut started = 0;
        if self.options.resolve_names() {
            let resolver = Arc::clone(&self.deps.resolver);
            let tx = self.tx.clone();
            threads::spawn(format!("dns ttl {}", ttl.get()), move || {
                let _ = tx.send(Update::Name(ttl, resolver.reverse(addr)));
            });
            started += 1;
        }
        if self.options.as_lookup() && is_public(addr) {
            let txt = Arc::clone(&self.deps.txt);
            let tx = self.tx.clone();
            threads::spawn(format!("as ttl {}", ttl.get()), move || {
                let _ = tx.send(Update::As(ttl, lookup_as(txt.as_ref(), addr)));
            });
            started += 1;
        }
        started
    }

    /// Changes the table, copying it first only while a snapshot still holds it.
    fn edit<R>(&self, f: impl FnOnce(&mut HopTable) -> R) -> R {
        let mut table = self.shared.table.lock().unwrap_or_else(PoisonError::into_inner);
        f(Arc::make_mut(&mut table))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{
        FakeNetwork, FakeResolver, FakeTcp, FakeTxt, NoSleep, ScriptedNetwork, TimedNetwork, VirtualClock,
    };
    use std::time::Instant;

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
    fn tcp_mode_sends_no_syn_where_a_router_answers() {
        // A SYN expiring at a router costs it a second time-exceeded per
        // interval, which rate limits can take out of the echo's answer.
        let net = FakeNetwork::route(&[([10, 0, 0, 1], 1), ([10, 0, 0, 2], 5)]);
        let net = (3..=30).fold(net, |n, t| n.with(t, ProbeOutcome::NoReply));
        let tcp = Arc::new(FakeTcp::reached_at(3, 20));
        let d = SessionDeps { tcp: tcp.clone(), ..deps(net, FakeResolver::default()) };
        let options = Options::default().with_tcp_port(Some(443));
        let t = TraceSession::start_cycles(TARGET, options, Cycles::from_arg(Some(5)).unwrap(), d).wait();
        assert_eq!(t.hop(ttl(3)).address(), Some(TARGET));
        let ttls = tcp.ttls.lock().unwrap().clone();
        #[allow(clippy::naive_bytecount)] // a handful of test values
        let at = |n: u8| ttls.iter().filter(|t| **t == n).count();
        assert_eq!((at(1), at(2), at(3)), (1, 1, 5), "{ttls:?}");
    }

    #[test]
    fn worker_threads_are_named_after_their_ttl() {
        #[derive(Default)]
        struct Names(std::sync::Mutex<Vec<String>>);
        impl Prober for Names {
            fn probe(&self, _: IpAddr, _: Ttl, _: u16, _: Duration) -> ProbeOutcome {
                let name = std::thread::current().name().unwrap_or("").to_owned();
                self.0.lock().unwrap().push(name);
                ProbeOutcome::NoReply
            }
        }
        let names = Arc::new(Names::default());
        let d =
            SessionDeps { prober: names.clone(), ..deps(FakeNetwork::default(), FakeResolver::default()) };
        TraceSession::start_cycles(TARGET, Options::default(), Cycles::from_arg(Some(1)).unwrap(), d).wait();
        let mut seen = names.0.lock().unwrap().clone();
        seen.sort();
        let mut expected: Vec<String> = (1..=30).map(|t| format!("probe ttl {t}")).collect();
        expected.sort();
        assert_eq!(seen, expected);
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
    fn workers_beyond_the_target_stop_probing() {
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
    fn workers_beyond_the_target_end_their_threads_in_a_live_trace() {
        let s =
            TraceSession::start(TARGET, Options::default(), deps(three_hop_route(), FakeResolver::default()));
        wait_until("only the three hops up to the target running", || s.running_workers() == 3);
        assert!(!s.is_finished());
        s.stop();
        wait_until("finish", || s.is_finished());
        assert_eq!(s.running_workers(), 0);
    }

    #[test]
    fn hops_beyond_a_passing_path_end_resume_when_it_lifts() {
        use winmtr_domain::outcome::IcmpError;
        let router = |a: [u8; 4]| ProbeOutcome::Reply { from: IpAddr::from(a), rtt_us: 1_000 };
        let unreachable = ProbeOutcome::Error {
            err: IcmpError::DestinationNetUnreachable,
            from: Some(IpAddr::from([10, 0, 0, 2])),
        };
        // Hop 2 has no route for a while: hops 3+ are beyond the path's end.
        let net = ScriptedNetwork::default()
            .then(1, router([10, 0, 0, 1]), 1)
            .then(2, unreachable, 30)
            .then(2, router([10, 0, 0, 2]), 1)
            .then(3, ProbeOutcome::NoReply, 3)
            .then(3, ProbeOutcome::Reply { from: TARGET, rtt_us: 9_000 }, 1);
        let d =
            SessionDeps { prober: Arc::new(net), ..deps(FakeNetwork::default(), FakeResolver::default()) };
        let s = TraceSession::start(TARGET, Options::default(), d);
        wait_until("target at hop 3", || s.snapshot().hop(ttl(3)).address() == Some(TARGET));
        assert_eq!(s.snapshot().visible_hops(), 3);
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
    fn snapshots_share_one_copy_until_the_table_changes() {
        let s = TraceSession::start_cycles(
            TARGET,
            Options::default(),
            Cycles::from_arg(Some(1)).unwrap(),
            deps(three_hop_route(), FakeResolver::default()),
        );
        wait_until("finish", || s.is_finished());
        let (a, b) = (s.snapshot(), s.snapshot());
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(a.visible_hops(), 3);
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
        let net = three_hop_route().with(2, ProbeOutcome::error(IcmpError::DestinationNetUnreachable));
        let s = TraceSession::start(TARGET, Options::default(), deps(net, FakeResolver::default()));
        wait_until("label", || s.snapshot().hop(ttl(2)).display_name() == "Destination network unreachable.");
        s.stop();
        wait_until("finish", || s.is_finished());
    }

    /// Runs `cycles` probes per hop over `net` where every probe takes
    /// `takes` of virtual time; returns the network with its send log.
    fn timed_run(net: FakeNetwork, takes: Duration, interval_secs: f64, cycles: i32) -> Arc<TimedNetwork> {
        let clock = Arc::new(VirtualClock::default());
        let timed = Arc::new(TimedNetwork::new(Arc::clone(&clock), net, takes));
        let d = SessionDeps {
            prober: timed.clone(),
            sleeper: clock,
            ..deps(FakeNetwork::default(), FakeResolver::default())
        };
        let options = Options::new(interval_secs, 64, 128, false).unwrap();
        TraceSession::start_cycles(TARGET, options, Cycles::from_arg(Some(cycles)).unwrap(), d).wait();
        timed
    }

    fn gaps(sends: &[Duration]) -> Vec<Duration> {
        sends.windows(2).map(|w| w[1].saturating_sub(w[0])).collect()
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn probes_of_a_hop_start_exactly_one_interval_apart_without_drift() {
        // The reported RTT (299 ms) is a little shorter than the call (300 ms),
        // as on a real system; waiting "interval - rtt" drifted 1 ms per probe.
        let net = FakeNetwork::route(&[([10, 0, 0, 1], 299), ([8, 8, 8, 8], 299)]);
        let timed = timed_run(net, Duration::from_millis(300), 1.0, 5);
        for ttl in [1, 2] {
            let sends = timed.sends_of(ttl);
            assert_eq!(sends.len(), 5, "ttl {ttl}: {sends:?}");
            assert!(gaps(&sends).iter().all(|g| *g == SECOND), "ttl {ttl}: {sends:?}");
        }
    }

    #[test]
    fn a_probe_that_fails_at_once_still_waits_for_the_interval() {
        let net = FakeNetwork::default().with(1, ProbeOutcome::NoReply);
        let sends = timed_run(net, Duration::ZERO, 1.0, 3).sends_of(1);
        assert_eq!(gaps(&sends), [SECOND, SECOND]);
    }

    #[test]
    fn an_icmp_error_waits_for_the_rest_of_the_interval() {
        use winmtr_domain::outcome::IcmpError;
        let net = FakeNetwork::default().with(1, ProbeOutcome::error(IcmpError::PingBlocked));
        let sends = timed_run(net, Duration::from_millis(5), 1.0, 3).sends_of(1);
        assert_eq!(gaps(&sends), [SECOND, SECOND]);
    }

    #[test]
    fn a_probe_that_overruns_the_interval_is_followed_at_once_without_catching_up() {
        // Like a 5 s timeout with a 1 s interval: no burst of make-up probes.
        let sends = timed_run(FakeNetwork::default(), Duration::from_millis(1300), 1.0, 3).sends_of(1);
        assert_eq!(gaps(&sends), [Duration::from_millis(1300); 2]);
    }

    #[test]
    fn hops_start_staggered_across_the_first_interval() {
        // 30 workers spread over 1 s instead of 30 probes leaving at once.
        let timed = timed_run(FakeNetwork::default(), Duration::ZERO, 1.0, 1);
        let firsts: Vec<Duration> = (1..=30).map(|t| timed.sends_of(t)[0]).collect();
        assert_eq!(firsts[0], Duration::ZERO);
        assert!(firsts.windows(2).all(|w| w[1] > w[0]), "{firsts:?}");
        assert!(firsts[29] < SECOND, "{firsts:?}");
    }

    #[test]
    fn stagger_never_spreads_wider_than_a_second() {
        let timed = timed_run(FakeNetwork::default(), Duration::ZERO, 60.0, 1);
        assert!(timed.sends_of(30)[0] < SECOND);
    }

    #[test]
    fn hops_beyond_the_target_stop_waking_at_any_interval() {
        /// Virtual time that counts how often hop 20 sleeps.
        #[derive(Default)]
        struct Hop20Sleeps(VirtualClock, AtomicUsize);
        impl Sleeper for Hop20Sleeps {
            fn sleep(&self, duration: Duration, stop: &StopSignal) {
                if std::thread::current().name() == Some("probe ttl 20") {
                    self.1.fetch_add(1, Ordering::Relaxed);
                }
                self.0.sleep(duration, stop);
            }
            fn now(&self) -> Instant {
                self.0.now()
            }
        }
        let sleeper = Arc::new(Hop20Sleeps::default());
        let d = SessionDeps { sleeper: sleeper.clone(), ..deps(three_hop_route(), FakeResolver::default()) };
        let s = TraceSession::start(TARGET, Options::new(0.1, 64, 128, false).unwrap(), d);
        wait_until("only the hops up to the target running", || s.running_workers() == 3);
        let before = sleeper.1.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(sleeper.1.load(Ordering::Relaxed), before, "hop 20 woke after the target was found");
        s.stop();
        wait_until("finish", || s.is_finished());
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

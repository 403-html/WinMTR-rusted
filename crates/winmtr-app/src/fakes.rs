// SPDX-License-Identifier: GPL-2.0-only
//! In-memory fakes for every port.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

use crate::ports::{
    Prober, ResolveError, Resolver, Sleeper, StopSignal, TcpConnector, TcpOutcome, TxtLookup,
};

/// A network where each TTL always yields the same outcome.
#[derive(Debug, Clone, Default)]
pub struct FakeNetwork {
    by_ttl: HashMap<u8, ProbeOutcome>,
    no_ipv6: bool,
}

impl FakeNetwork {
    /// A path of routers; the last address answers every TTL beyond the path.
    pub fn route(hops: &[([u8; 4], u32)]) -> Self {
        let mut by_ttl = HashMap::new();
        for ttl in Ttl::all() {
            let i = usize::from(ttl.get() - 1).min(hops.len().saturating_sub(1));
            if let Some((addr, rtt_ms)) = hops.get(i) {
                by_ttl.insert(
                    ttl.get(),
                    ProbeOutcome::Reply { from: IpAddr::from(*addr), rtt_us: rtt_ms * 1000 },
                );
            }
        }
        Self { by_ttl, no_ipv6: false }
    }

    /// A computer without an IPv6 stack.
    #[must_use]
    pub fn without_ipv6(mut self) -> Self {
        self.no_ipv6 = true;
        self
    }

    #[must_use]
    pub fn with(mut self, ttl: u8, outcome: ProbeOutcome) -> Self {
        self.by_ttl.insert(ttl, outcome);
        self
    }
}

impl Prober for FakeNetwork {
    fn probe(&self, _target: IpAddr, ttl: Ttl, _size: u16, _timeout: Duration) -> ProbeOutcome {
        // Yield so that tight loops in tests do not starve other threads.
        std::thread::sleep(Duration::from_millis(1));
        self.by_ttl.get(&ttl.get()).copied().unwrap_or(ProbeOutcome::NoReply)
    }
    fn can_probe(&self, target: IpAddr) -> bool {
        !(self.no_ipv6 && target.is_ipv6())
    }
}

/// A target that answers TCP from a given TTL on, and records every port asked.
#[derive(Debug, Default)]
pub struct FakeTcp {
    /// The TTL the target is at; `None`: never answers.
    pub reached_at: Option<(u8, u32)>,
    pub ports: std::sync::Mutex<Vec<u16>>,
    /// The TTL of every attempt, in order.
    pub ttls: std::sync::Mutex<Vec<u8>>,
}

impl FakeTcp {
    pub fn reached_at(ttl: u8, rtt_ms: u32) -> Self {
        Self { reached_at: Some((ttl, rtt_ms)), ..Self::default() }
    }
}

impl TcpConnector for FakeTcp {
    fn connect(
        &self,
        _target: IpAddr,
        port: u16,
        ttl: Ttl,
        _timeout: Duration,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> TcpOutcome {
        self.ports.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(port);
        self.ttls.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(ttl.get());
        match self.reached_at {
            Some((at, rtt_ms)) if ttl.get() >= at => TcpOutcome::Reached { rtt_us: rtt_ms * 1000 },
            _ => TcpOutcome::NoAnswer,
        }
    }
}

/// A resolver backed by fixed tables.
#[derive(Debug, Clone, Default)]
pub struct FakeResolver {
    pub forward: HashMap<String, Vec<IpAddr>>,
    pub reverse: HashMap<IpAddr, String>,
}

impl FakeResolver {
    #[must_use]
    pub fn host(self, name: &str, addr: [u8; 4]) -> Self {
        self.host_addrs(name, &[IpAddr::from(addr)])
    }
    /// A host with several addresses, in resolver order.
    #[must_use]
    pub fn host_addrs(mut self, name: &str, addrs: &[IpAddr]) -> Self {
        self.forward.insert(name.to_owned(), addrs.to_vec());
        self
    }
    #[must_use]
    pub fn ptr(mut self, addr: [u8; 4], name: &str) -> Self {
        self.reverse.insert(IpAddr::from(addr), name.to_owned());
        self
    }
}

impl Resolver for FakeResolver {
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, ResolveError> {
        host.parse()
            .ok()
            .map(|a| vec![a])
            .or_else(|| self.forward.get(host).cloned())
            .ok_or_else(|| ResolveError { host: host.to_owned() })
    }
    fn reverse(&self, addr: IpAddr) -> Option<String> {
        self.reverse.get(&addr).cloned()
    }
}

/// TXT records from a fixed table; also records every name asked for.
#[derive(Debug, Default)]
pub struct FakeTxt {
    pub records: HashMap<String, Vec<String>>,
    pub asked: std::sync::Mutex<Vec<String>>,
}

impl FakeTxt {
    #[must_use]
    pub fn record(mut self, name: &str, txt: &str) -> Self {
        self.records.entry(name.to_owned()).or_default().push(txt.to_owned());
        self
    }
}

impl TxtLookup for FakeTxt {
    fn txt(&self, name: &str) -> Vec<String> {
        self.asked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(name.to_owned());
        self.records.get(name).cloned().unwrap_or_default()
    }
}

/// Virtual time with one timeline per thread: only that thread's sleeps and
/// [`advance`](Self::advance) calls move it. Workers run independently, so
/// this gives each worker exact, repeatable timing.
#[derive(Debug)]
pub struct VirtualClock {
    base: Instant,
    per_thread: Mutex<HashMap<std::thread::ThreadId, Duration>>,
}

impl Default for VirtualClock {
    fn default() -> Self {
        Self { base: Instant::now(), per_thread: Mutex::default() }
    }
}

impl VirtualClock {
    /// Moves the calling thread's time forward.
    pub fn advance(&self, d: Duration) {
        let mut map = self.per_thread.lock().unwrap_or_else(PoisonError::into_inner);
        *map.entry(std::thread::current().id()).or_default() += d;
    }

    /// The calling thread's virtual time since the clock was made.
    pub fn elapsed(&self) -> Duration {
        let map = self.per_thread.lock().unwrap_or_else(PoisonError::into_inner);
        map.get(&std::thread::current().id()).copied().unwrap_or_default()
    }
}

impl Sleeper for VirtualClock {
    fn sleep(&self, duration: Duration, _stop: &StopSignal) {
        self.advance(duration);
        // Real time passes a little too, so other threads get to run.
        std::thread::sleep(Duration::from_millis(1));
    }

    fn now(&self) -> Instant {
        self.base + self.elapsed()
    }
}

/// A [`FakeNetwork`] whose probes take `takes` of virtual time; records when
/// (in the sending thread's virtual time) each TTL sent.
#[derive(Debug)]
pub struct TimedNetwork {
    pub clock: Arc<VirtualClock>,
    pub net: FakeNetwork,
    pub takes: Duration,
    pub sends: Mutex<Vec<(u8, Duration)>>,
}

impl TimedNetwork {
    pub fn new(clock: Arc<VirtualClock>, net: FakeNetwork, takes: Duration) -> Self {
        Self { clock, net, takes, sends: Mutex::default() }
    }

    /// Send times of one TTL, in order.
    pub fn sends_of(&self, ttl: u8) -> Vec<Duration> {
        let sends = self.sends.lock().unwrap_or_else(PoisonError::into_inner);
        sends.iter().filter(|(t, _)| *t == ttl).map(|(_, at)| *at).collect()
    }
}

impl Prober for TimedNetwork {
    fn probe(&self, target: IpAddr, ttl: Ttl, size: u16, timeout: Duration) -> ProbeOutcome {
        self.sends.lock().unwrap_or_else(PoisonError::into_inner).push((ttl.get(), self.clock.elapsed()));
        self.clock.advance(self.takes);
        self.net.probe(target, ttl, size, timeout)
    }
}

/// A network where each TTL plays a script of outcomes, then repeats its last one.
#[derive(Debug, Default)]
pub struct ScriptedNetwork {
    scripts: Mutex<HashMap<u8, std::collections::VecDeque<ProbeOutcome>>>,
}

impl ScriptedNetwork {
    /// TTL `ttl` answers `outcome` `times` times, after what it was given before.
    #[must_use]
    pub fn then(self, ttl: u8, outcome: ProbeOutcome, times: usize) -> Self {
        let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
        scripts.entry(ttl).or_default().extend(std::iter::repeat_n(outcome, times));
        drop(scripts);
        self
    }
}

impl Prober for ScriptedNetwork {
    fn probe(&self, _target: IpAddr, ttl: Ttl, _size: u16, _timeout: Duration) -> ProbeOutcome {
        std::thread::sleep(Duration::from_millis(1));
        let mut scripts = self.scripts.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(script) = scripts.get_mut(&ttl.get()) else { return ProbeOutcome::NoReply };
        if script.len() > 1 { script.pop_front() } else { script.front().copied() }
            .unwrap_or(ProbeOutcome::NoReply)
    }
}

/// A sleeper that returns almost at once.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _duration: Duration, _stop: &StopSignal) {
        // Real time passes a little, so waiting loops do not spin.
        std::thread::sleep(Duration::from_millis(1));
    }
}

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use winmtr_domain::history::HostHistory;
use winmtr_domain::options::Options;
use winmtr_domain::properties::HostProperties;

use crate::ports::{Clipboard, FileSink, SettingsStore};
use crate::view::{MainView, MainViewModel};

/// Settings kept in memory.
#[derive(Debug, Default)]
pub struct MemorySettings {
    pub options: RefCell<Option<Options>>,
    pub history: RefCell<Option<HostHistory>>,
}

impl SettingsStore for MemorySettings {
    fn load_options(&self) -> Options {
        self.options.borrow().unwrap_or_default()
    }
    fn save_options(&self, options: &Options) -> Result<(), String> {
        *self.options.borrow_mut() = Some(*options);
        Ok(())
    }
    fn load_history(&self, max: u32) -> HostHistory {
        let stored = self.history.borrow().clone();
        stored.map_or_else(
            || HostHistory::new(max),
            |h| HostHistory::restore(max, h.last_slot(), h.slots().map(|(k, v)| (k, v.to_owned()))),
        )
    }
    fn save_history(&self, history: &HostHistory) -> Result<(), String> {
        *self.history.borrow_mut() = Some(history.clone());
        Ok(())
    }
}

/// Clipboard kept in memory.
#[derive(Debug, Default)]
pub struct MemoryClipboard(pub RefCell<Option<String>>);

impl Clipboard for MemoryClipboard {
    fn set_text(&self, text: &str) -> Result<(), String> {
        *self.0.borrow_mut() = Some(text.to_owned());
        Ok(())
    }
}

/// Files kept in memory.
#[derive(Debug, Default)]
pub struct MemoryFiles(pub RefCell<Vec<(PathBuf, String)>>);

impl FileSink for MemoryFiles {
    fn write(&self, path: &Path, contents: &str) -> std::io::Result<()> {
        self.0.borrow_mut().push((path.to_owned(), contents.to_owned()));
        Ok(())
    }
}

/// A view that records every call and answers dialogs from scripted replies.
#[derive(Debug, Default)]
pub struct RecordingView {
    pub models: RefCell<Vec<MainViewModel>>,
    pub history: RefCell<Vec<String>>,
    pub host_text: RefCell<String>,
    pub host_selections: RefCell<usize>,
    pub messages: RefCell<Vec<String>>,
    pub properties: RefCell<Vec<HostProperties>>,
    pub closed: RefCell<bool>,
}

impl RecordingView {
    /// # Panics
    /// When nothing has been rendered yet.
    pub fn last_model(&self) -> MainViewModel {
        self.models.borrow().last().cloned().expect("nothing rendered")
    }
}

impl MainView for RecordingView {
    fn render(&self, model: &MainViewModel) {
        // The real window is gone once closed: drawing on it then aborts.
        assert!(!*self.closed.borrow(), "rendered after the window was closed");
        self.models.borrow_mut().push(model.clone());
    }
    fn show_history(&self, entries: &[String]) {
        *self.history.borrow_mut() = entries.to_vec();
    }
    fn set_host_text(&self, host: &str) {
        host.clone_into(&mut self.host_text.borrow_mut());
    }
    fn select_host_text(&self) {
        *self.host_selections.borrow_mut() += 1;
    }
    fn show_message(&self, message: &str) {
        self.messages.borrow_mut().push(message.to_owned());
    }
    fn show_properties(&self, properties: &HostProperties) {
        self.properties.borrow_mut().push(properties.clone());
    }
    fn close(&self) {
        *self.closed.borrow_mut() = true;
    }
}

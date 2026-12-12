// SPDX-License-Identifier: GPL-2.0-only
//! Port traits. Each is small and role-specific (interface segregation).

use std::fmt;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

/// Upstream `ECHO_REPLY_TIMEOUT`.
pub const ECHO_TIMEOUT: Duration = Duration::from_secs(5);

/// One ICMP (or ICMPv6) echo request with a given TTL / hop limit
/// (upstream `IcmpSendEcho` call).
pub trait Prober: Send + Sync {
    /// Sends `payload_size` bytes of `0x20` with the don't-fragment flag and waits
    /// at most `timeout` for an answer.
    fn probe(&self, target: IpAddr, ttl: Ttl, payload_size: u16, timeout: Duration) -> ProbeOutcome;

    /// Whether this computer can send probes to `target` at all.
    fn can_probe(&self, _target: IpAddr) -> bool {
        true
    }
}

/// What a TCP connection attempt found out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TcpOutcome {
    /// The target accepted or refused the connection after `rtt_us`
    /// microseconds: either way it was reached.
    Reached { rtt_us: u32 },
    /// No answer before the timeout, or the attempt failed.
    NoAnswer,
}

/// A TCP connection attempt with a given TTL / hop limit, closed at once.
pub trait TcpConnector: Send + Sync {
    /// Gives up after `timeout`, or soon after `cancel` is set.
    fn connect(
        &self,
        target: IpAddr,
        port: u16,
        ttl: Ttl,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> TcpOutcome;
}

/// Name resolution, IPv4 and IPv6.
pub trait Resolver: Send + Sync {
    /// Forward lookup: every address of `host`, in resolver order. An IP
    /// literal resolves to itself. Choosing among them is
    /// [`winmtr_domain::ip_version::IpVersion::pick`]'s job.
    ///
    /// # Errors
    /// [`ResolveError`] when the name cannot be resolved.
    fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, ResolveError>;
    /// Reverse lookup; `None` when there is no PTR record.
    fn reverse(&self, addr: IpAddr) -> Option<String>;
}

/// DNS TXT queries (used for the AS lookup).
pub trait TxtLookup: Send + Sync {
    /// The TXT strings published at `name`; empty when there are none or the
    /// query failed.
    fn txt(&self, name: &str) -> Vec<String>;
}

/// Waiting between probes; abstracted so tests do not sleep.
pub trait Sleeper: Send + Sync {
    /// Waits `duration`, or less once `stop` is set.
    fn sleep(&self, duration: Duration, stop: &StopSignal);

    /// The clock probes are scheduled by.
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// A stop request that wakes every waiting worker at once.
///
/// Waiting parks the thread instead of sharing a condition variable: on
/// Windows, 30 timed waits on one `Mutex` + `Condvar` keep waking each other
/// through the lock, hundreds of times per interval.
#[derive(Debug, Default)]
pub struct StopSignal {
    /// Set while `waiters` is locked, so no waiter can miss it.
    stopped: AtomicBool,
    /// The threads waiting now.
    waiters: Mutex<Vec<Thread>>,
    /// How often a waiting worker woke up.
    #[cfg(test)]
    wakeups: std::sync::atomic::AtomicUsize,
}

impl StopSignal {
    /// Sets the signal and wakes all waiters.
    pub fn stop(&self) {
        let waiters = self.waiters();
        self.stopped.store(true, Ordering::Release);
        for waiter in waiters.iter() {
            waiter.unpark();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Waits up to `duration` for the signal; true when it is set.
    pub fn wait(&self, duration: Duration) -> bool {
        let started = Instant::now();
        let me = thread::current();
        let id = me.id();
        {
            let mut waiters = self.waiters();
            if self.is_stopped() {
                return true;
            }
            waiters.push(me);
        }
        // A park may end early for no reason, so wait out what is left.
        while !self.is_stopped() {
            let left = duration.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            thread::park_timeout(left);
            #[cfg(test)]
            self.wakeups.fetch_add(1, Ordering::Relaxed);
        }
        self.waiters().retain(|waiter| waiter.id() != id);
        self.is_stopped()
    }

    fn waiters(&self) -> MutexGuard<'_, Vec<Thread>> {
        self.waiters.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveError {
    pub host: String,
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unable to resolve hostname {}.", self.host)
    }
}

impl std::error::Error for ResolveError {}

/// The real-time sleeper.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep(&self, duration: Duration, stop: &StopSignal) {
        stop.wait(duration);
    }
}

/// Persistence of options and host history (upstream: `HKCU\Software\WinMTR`).
pub trait SettingsStore {
    /// Stored options, or defaults for anything missing or invalid.
    fn load_options(&self) -> winmtr_domain::options::Options;
    /// # Errors
    /// A message describing why the options could not be saved.
    fn save_options(&self, options: &winmtr_domain::options::Options) -> Result<(), String>;
    fn load_history(&self, max: u32) -> winmtr_domain::history::HostHistory;
    /// # Errors
    /// A message describing why the history could not be saved.
    fn save_history(&self, history: &winmtr_domain::history::HostHistory) -> Result<(), String>;
}

/// Persistence of the main window's position, size and column widths.
pub trait WindowStateStore {
    /// The stored state, or `None` to open at the defaults.
    fn load_window(&self) -> Option<winmtr_domain::window_state::WindowState>;
    /// # Errors
    /// A message describing why the state could not be saved.
    fn save_window(&self, state: &winmtr_domain::window_state::WindowState) -> Result<(), String>;
}

/// Plain-text clipboard.
pub trait Clipboard {
    /// # Errors
    /// A message describing why the clipboard could not be set.
    fn set_text(&self, text: &str) -> Result<(), String>;
}

/// Writes exported reports.
pub trait FileSink {
    /// # Errors
    /// I/O errors from the file system.
    fn write(&self, path: &std::path::Path, contents: &str) -> std::io::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirty_waiting_workers_wake_once_per_wait() {
        // One worker per hop, each waiting out its own interval, as in a
        // trace. Sharing one lock and condvar woke each of them hundreds of
        // times per interval on Windows, at up to 20 % of a core.
        const WORKERS: u32 = 30;
        const WAITS: u32 = 10;
        let signal = StopSignal::default();
        let interval = Duration::from_millis(100);
        std::thread::scope(|scope| {
            for i in 0..WORKERS {
                let signal = &signal;
                scope.spawn(move || {
                    let mut due = Instant::now() + interval * i / WORKERS;
                    for _ in 0..WAITS {
                        signal.wait(due.saturating_duration_since(Instant::now()));
                        due += interval;
                    }
                });
            }
        });
        let wakeups = signal.wakeups.load(Ordering::Relaxed);
        let waits = usize::try_from(WORKERS * WAITS).unwrap();
        assert!(wakeups <= waits * 2, "{wakeups} wakeups for {waits} waits");
    }

    #[test]
    fn a_wait_without_a_stop_lasts_its_whole_duration() {
        let signal = StopSignal::default();
        let started = Instant::now();
        assert!(!signal.wait(Duration::from_millis(50)));
        assert!(started.elapsed() >= Duration::from_millis(50), "{:?}", started.elapsed());
    }

    #[test]
    fn stop_wakes_every_waiter_and_later_waits_return_at_once() {
        let signal = StopSignal::default();
        let started = Instant::now();
        std::thread::scope(|scope| {
            let waiters: Vec<_> =
                (0..30).map(|_| scope.spawn(|| signal.wait(Duration::from_secs(60)))).collect();
            std::thread::sleep(Duration::from_millis(50));
            signal.stop();
            assert!(waiters.into_iter().all(|w| w.join().unwrap()));
        });
        assert!(signal.wait(Duration::from_secs(60)));
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    }
}

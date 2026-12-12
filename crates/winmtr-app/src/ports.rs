// SPDX-License-Identifier: GPL-2.0-only
//! Port traits. Each is small and role-specific (interface segregation).

use std::fmt;
use std::net::IpAddr;
use std::sync::{Condvar, Mutex, PoisonError};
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
        cancel: &std::sync::atomic::AtomicBool,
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
#[derive(Debug, Default)]
pub struct StopSignal {
    stopped: Mutex<bool>,
    changed: Condvar,
}

impl StopSignal {
    /// Sets the signal and wakes all waiters.
    pub fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_all();
    }

    pub fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits up to `duration` for the signal; true when it is set.
    pub fn wait(&self, duration: Duration) -> bool {
        let guard = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let (guard, _) = self
            .changed
            .wait_timeout_while(guard, duration, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *guard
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

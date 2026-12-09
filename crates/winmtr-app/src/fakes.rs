// SPDX-License-Identifier: GPL-2.0-only
//! In-memory fakes for every port.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::time::Duration;

use winmtr_domain::outcome::ProbeOutcome;
use winmtr_domain::table::Ttl;

use crate::ports::{Prober, ResolveError, Resolver, Sleeper};

/// A network where each TTL always yields the same outcome.
#[derive(Debug, Clone, Default)]
pub struct FakeNetwork {
    by_ttl: HashMap<u8, ProbeOutcome>,
}

impl FakeNetwork {
    /// A path of routers; the last address answers every TTL beyond the path.
    pub fn route(hops: &[([u8; 4], u32)]) -> Self {
        let mut by_ttl = HashMap::new();
        for ttl in Ttl::all() {
            let i = usize::from(ttl.get() - 1).min(hops.len().saturating_sub(1));
            if let Some((addr, rtt_ms)) = hops.get(i) {
                by_ttl
                    .insert(ttl.get(), ProbeOutcome::Reply { from: Ipv4Addr::from(*addr), rtt_ms: *rtt_ms });
            }
        }
        Self { by_ttl }
    }

    #[must_use]
    pub fn with(mut self, ttl: u8, outcome: ProbeOutcome) -> Self {
        self.by_ttl.insert(ttl, outcome);
        self
    }
}

impl Prober for FakeNetwork {
    fn probe(&self, _target: Ipv4Addr, ttl: Ttl, _size: u16, _timeout: Duration) -> ProbeOutcome {
        // Yield so that tight loops in tests do not starve other threads.
        std::thread::sleep(Duration::from_millis(1));
        self.by_ttl.get(&ttl.get()).copied().unwrap_or(ProbeOutcome::NoReply)
    }
}

/// A resolver backed by fixed tables.
#[derive(Debug, Clone, Default)]
pub struct FakeResolver {
    pub forward: HashMap<String, Ipv4Addr>,
    pub reverse: HashMap<Ipv4Addr, String>,
}

impl FakeResolver {
    #[must_use]
    pub fn host(mut self, name: &str, addr: [u8; 4]) -> Self {
        self.forward.insert(name.to_owned(), Ipv4Addr::from(addr));
        self
    }
    #[must_use]
    pub fn ptr(mut self, addr: [u8; 4], name: &str) -> Self {
        self.reverse.insert(Ipv4Addr::from(addr), name.to_owned());
        self
    }
}

impl Resolver for FakeResolver {
    fn resolve(&self, host: &str) -> Result<Ipv4Addr, ResolveError> {
        host.parse()
            .ok()
            .or_else(|| self.forward.get(host).copied())
            .ok_or_else(|| ResolveError { host: host.to_owned() })
    }
    fn reverse(&self, addr: Ipv4Addr) -> Option<String> {
        self.reverse.get(&addr).cloned()
    }
}

/// A sleeper that returns immediately.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSleep;

impl Sleeper for NoSleep {
    fn sleep(&self, _duration: Duration) {}
}

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use winmtr_domain::history::HostHistory;
use winmtr_domain::options::Options;
use winmtr_domain::properties::HostProperties;

use crate::ports::{Clipboard, FileSink, SettingsStore};
use crate::view::{ExportKind, MainView, MainViewModel, OptionsForm};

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
    pub messages: RefCell<Vec<String>>,
    pub properties: RefCell<Vec<HostProperties>>,
    pub options_reply: RefCell<Option<OptionsForm>>,
    pub options_shown: RefCell<Vec<OptionsForm>>,
    pub export_path: RefCell<Option<PathBuf>>,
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
        self.models.borrow_mut().push(model.clone());
    }
    fn show_history(&self, entries: &[String]) {
        *self.history.borrow_mut() = entries.to_vec();
    }
    fn set_host_text(&self, host: &str) {
        host.clone_into(&mut self.host_text.borrow_mut());
    }
    fn show_message(&self, message: &str) {
        self.messages.borrow_mut().push(message.to_owned());
    }
    fn show_properties(&self, properties: &HostProperties) {
        self.properties.borrow_mut().push(properties.clone());
    }
    fn edit_options(&self, current: &OptionsForm) -> Option<OptionsForm> {
        self.options_shown.borrow_mut().push(current.clone());
        self.options_reply.borrow_mut().take()
    }
    fn ask_export_path(&self, _kind: ExportKind) -> Option<PathBuf> {
        self.export_path.borrow().clone()
    }
    fn close(&self) {
        *self.closed.borrow_mut() = true;
    }
}

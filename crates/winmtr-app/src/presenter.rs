// SPDX-License-Identifier: GPL-2.0-only
//! Main window presenter (upstream `WinMTRDialog` logic, minus the drawing).
//!
//! The shell forwards user gestures and a 100 ms timer tick
//! (upstream `WINMTR_DIALOG_TIMER`) to the presenter.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use winmtr_domain::cmdline::CommandLine;
use winmtr_domain::cparse::{atof, atoi};
use winmtr_domain::history::{CLEAR_HISTORY, HostHistory};
use winmtr_domain::options::Options;
use winmtr_domain::properties::HostProperties;
use winmtr_domain::report::{HtmlReport, ReportRenderer, ReportRow, TextReport};
use winmtr_domain::session_state::{Effect, Event, State};
use winmtr_domain::table::HopTable;

use crate::ports::{Clipboard, FileSink, SettingsStore};
use crate::session::{SessionDeps, TraceSession};
use crate::target::resolve_target;
use crate::view::{ExportKind, MainView, MainViewModel, OptionsForm};

/// Status-bar product line (upstream `IDS_STRING_SB_NAME`, re-attributed).
pub const PRODUCT_LINE: &str =
    concat!("WinMTR-rusted v", env!("CARGO_PKG_VERSION"), " - Rust port of WinMTR v0.92");

/// Ticks between table refreshes (10 x 100 ms = 1 s, as upstream).
const REFRESH_EVERY: u32 = 10;

/// The presenter's collaborators.
#[derive(Clone)]
pub struct PresenterDeps {
    pub view: Rc<dyn MainView>,
    pub settings: Rc<dyn SettingsStore>,
    pub clipboard: Rc<dyn Clipboard>,
    pub files: Rc<dyn FileSink>,
    pub session: SessionDeps,
}

impl fmt::Debug for PresenterDeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PresenterDeps").finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct MainPresenter {
    deps: PresenterDeps,
    state: State,
    options: Options,
    history: HostHistory,
    session: Option<TraceSession>,
    /// Table of the current or most recent trace; exports read it.
    table: Arc<HopTable>,
    rows: Vec<[String; 9]>,
    ticks: u32,
    /// The window is gone: nothing may be drawn on it any more.
    closed: bool,
    /// Temporary status text (upstream "Resolving host %s...").
    status_override: Option<String>,
}

impl MainPresenter {
    /// Loads settings, applies command-line overrides and draws the window.
    /// A host on the command line starts the trace at once (upstream `m_autostart`).
    pub fn new(deps: PresenterDeps, cmd: &CommandLine) -> Self {
        let options = deps.settings.load_options().with_overrides(cmd);
        let history = deps.settings.load_history(options.max_lru());
        let mut presenter = Self {
            deps,
            state: State::Idle,
            options,
            history,
            session: None,
            table: Arc::new(HopTable::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED))),
            rows: Vec::new(),
            ticks: 0,
            closed: false,
            status_override: None,
        };
        presenter.show_history();
        presenter.render();
        if let Some(host) = &cmd.host {
            presenter.deps.view.set_host_text(host);
            presenter.start_stop(host, false);
        }
        presenter
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn options(&self) -> Options {
        self.options
    }

    /// Start/Stop button. `clear_history_selected` is true when the combo's
    /// current selection is the "Clear History" entry.
    pub fn start_stop(&mut self, host_text: &str, clear_history_selected: bool) {
        if clear_history_selected {
            self.clear_history();
            return;
        }
        if self.state != State::Idle {
            self.handle(Event::StartStop);
            return;
        }
        // Upstream trims only leading blanks.
        let host = host_text.trim_start();
        if host.is_empty() {
            self.deps.view.show_message("No host specified!");
            return;
        }
        // Upstream announces the lookup only for names, not dotted addresses
        // (nor, here, IPv6 literals).
        if !host.chars().all(|c| c.is_ascii_digit() || c == '.') && host.parse::<Ipv6Addr>().is_err() {
            self.status_override = Some(format!("Resolving host {host}..."));
            self.render();
        }
        let session = &self.deps.session;
        let resolved = resolve_target(
            session.resolver.as_ref(),
            session.prober.as_ref(),
            host,
            self.options.ip_version(),
        );
        if self.status_override.take().is_some() {
            self.render();
        }
        let target = match resolved {
            Ok(target) => target,
            Err(err) => {
                self.deps.view.show_message(&err.to_string());
                return;
            }
        };
        if self.history.remember(host) {
            self.save_history();
            self.show_history();
        }
        self.table = Arc::new(HopTable::new(target).starting_at(self.options.first_hop()));
        self.handle(Event::StartStop);
    }

    /// The combo's drop-down closed (upstream `OnCbnCloseupComboHost`).
    pub fn history_closed(&mut self, clear_history_selected: bool) {
        if clear_history_selected {
            self.clear_history();
        }
    }

    /// Ctrl+A. Edit controls in a combo box don't select all on their own.
    pub fn select_all(&self) {
        if self.state.controls().host_enabled {
            self.deps.view.select_host_text();
        }
    }

    /// 100 ms timer.
    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.session.as_ref().is_none_or(TraceSession::is_finished) {
            if let Some(session) = self.session.take() {
                self.table = session.snapshot();
            }
            self.handle(Event::TraceEnded);
        }
        if self.ticks % REFRESH_EVERY == 0 && self.state.refreshes_table() {
            self.refresh_rows();
            self.render();
        }
    }

    /// Exit button or window close.
    pub fn exit(&mut self) {
        self.handle(Event::Exit);
    }

    /// Double-click on a table row.
    pub fn row_activated(&self, index: usize) {
        if !self.state.can_show_properties() {
            return;
        }
        let table = self.current_table();
        if let Some(hop) = table.visible().get(index) {
            self.deps.view.show_properties(&HostProperties::from_hop(hop));
        }
    }

    /// The Options dialog's initial field values.
    pub fn options_form(&self) -> OptionsForm {
        OptionsForm {
            interval: self.options.interval_text(),
            ping_size: self.options.ping_size().to_string(),
            max_lru: self.options.max_lru().to_string(),
            resolve_names: self.options.resolve_names(),
            ip_version: self.options.ip_version(),
            as_lookup: self.options.as_lookup(),
            first_hop: self.options.first_hop().get().to_string(),
            tcp_port: self.options.tcp_port_text(),
        }
    }

    /// The Options dialog was confirmed (upstream `WinMTROptions::OnOK` + `OnOptions`).
    pub fn apply_options(&mut self, form: &OptionsForm) {
        let parsed = Options::new(
            atof(&form.interval),
            atoi(&form.ping_size).into(),
            atoi(&form.max_lru).into(),
            form.resolve_names,
        )
        .and_then(|o| {
            let first_hop = Options::parse_first_hop(atoi(&form.first_hop).into())?;
            let tcp_port = Options::parse_tcp_port(atoi(&form.tcp_port).into())?;
            Ok(o.with_ip_version(form.ip_version)
                .with_as_lookup(form.as_lookup)
                .with_first_hop(first_hop)
                .with_tcp_port(tcp_port))
        });
        match parsed {
            Ok(options) => {
                self.options = options;
                self.report(self.deps.settings.save_options(&options));
                self.history.set_max(options.max_lru());
                self.save_history();
                self.show_history();
            }
            Err(err) => self.deps.view.show_message(&err.to_string()),
        }
    }

    pub fn copy(&self, kind: ExportKind) {
        let report = self.report_text(kind);
        self.report(self.deps.clipboard.set_text(&report));
    }

    /// Writes the report to `path`, chosen by the shell's save dialog.
    pub fn export_to(&self, kind: ExportKind, path: &Path) {
        let report = self.report_text(kind);
        self.report(self.deps.files.write(path, &report).map_err(|e| e.to_string()));
    }

    fn handle(&mut self, event: Event) {
        let (next, effect) = self.state.on(event);
        let changed = next != self.state;
        self.state = next;
        match effect {
            Some(Effect::BeginTrace) => {
                self.rows.clear();
                self.session =
                    Some(TraceSession::start(self.table.target(), self.options, self.deps.session.clone()));
            }
            Some(Effect::StopTrace) => {
                if let Some(session) = &self.session {
                    session.stop();
                }
                self.refresh_rows();
            }
            Some(Effect::CloseWindow) => {
                self.closed = true;
                self.deps.view.close();
            }
            None => {}
        }
        if changed {
            self.render();
        }
    }

    fn current_table(&self) -> Arc<HopTable> {
        self.session.as_ref().map_or_else(|| Arc::clone(&self.table), TraceSession::snapshot)
    }

    fn refresh_rows(&mut self) {
        let table = self.current_table();
        let first = usize::from(table.first_hop().get());
        self.rows = table
            .visible()
            .iter()
            .enumerate()
            .map(|(i, hop)| {
                let r = ReportRow::from_hop(hop);
                [
                    r.host,
                    (first + i).to_string(),
                    r.loss_percent.to_string(),
                    r.sent.to_string(),
                    r.received.to_string(),
                    r.best_ms.to_string(),
                    r.avg_ms.to_string(),
                    r.worst_ms.to_string(),
                    r.last_ms.to_string(),
                ]
            })
            .collect();
    }

    fn render(&self) {
        if self.closed {
            return;
        }
        let c = self.state.controls();
        self.deps.view.render(&MainViewModel {
            start_label: c.start_label,
            start_enabled: c.start_enabled,
            host_enabled: c.host_enabled,
            options_enabled: c.options_enabled,
            status: self.status_override.clone().unwrap_or_else(|| c.status.text(PRODUCT_LINE).to_owned()),
            rows: self.rows.clone(),
        });
    }

    fn report_text(&self, kind: ExportKind) -> String {
        let rows: Vec<ReportRow> = self.current_table().visible().iter().map(ReportRow::from_hop).collect();
        match kind {
            ExportKind::Text => TextReport::new(PRODUCT_LINE).render(&rows),
            ExportKind::Html => HtmlReport.render(&rows),
        }
    }

    fn clear_history(&mut self) {
        self.history.clear();
        self.save_history();
        self.show_history();
    }

    fn save_history(&self) {
        self.report(self.deps.settings.save_history(&self.history));
    }

    fn show_history(&self) {
        let entries: Vec<String> =
            self.history.hosts().map(str::to_owned).chain([CLEAR_HISTORY.to_owned()]).collect();
        self.deps.view.show_history(&entries);
    }

    fn report(&self, result: Result<(), String>) {
        if let Err(message) = result {
            self.deps.view.show_message(&message);
        }
    }
}

#[cfg(test)]
mod tests;

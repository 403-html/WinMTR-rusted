// SPDX-License-Identifier: GPL-2.0-only
//! The passive view port and the view models it renders.
//!
//! The view holds no logic (Humble Object): it draws what the presenter
//! hands it and reports user gestures back as plain calls.

use winmtr_domain::ip_version::IpVersion;
use winmtr_domain::properties::HostProperties;

/// Column headers and default widths (upstream `MTR_COLS`, `MTR_COL_LENGTH`).
pub const COLUMNS: [(&str, i32); 9] = [
    ("Hostname", 190),
    ("Nr", 30),
    ("Loss %", 50),
    ("Sent", 40),
    ("Recv", 40),
    ("Best", 50),
    ("Avrg", 50),
    ("Worst", 50),
    ("Last", 50),
];

/// Everything the main window shows, fully formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainViewModel {
    pub start_label: &'static str,
    pub start_enabled: bool,
    pub host_enabled: bool,
    pub options_enabled: bool,
    pub status: String,
    /// One entry per visible hop, cells in [`COLUMNS`] order.
    pub rows: Vec<[String; 9]>,
}

/// The Options dialog's fields as text, as the user typed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsForm {
    pub interval: String,
    pub ping_size: String,
    pub max_lru: String,
    pub resolve_names: bool,
    pub ip_version: IpVersion,
    pub as_lookup: bool,
    /// "Start at hop" (first TTL probed).
    pub first_hop: String,
    /// TCP port to also reach the target on; empty or 0: off.
    pub tcp_port: String,
}

/// Which export the user asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    Text,
    Html,
}

/// What the presenter needs from the main window.
///
/// Dialogs that return a value (Options, save path) are not part of this port:
/// the shell shows them between presenter calls (`options_form` /
/// `apply_options`, `export_to`), so the presenter is never busy while a modal
/// dialog runs and the hop table keeps refreshing, as upstream.
/// `show_message` and `show_properties` may be shown later by the shell for
/// the same reason.
pub trait MainView {
    fn render(&self, model: &MainViewModel);
    /// Replaces the host combo list; the last entry is always "Clear History".
    fn show_history(&self, entries: &[String]);
    fn set_host_text(&self, host: &str);
    fn select_host_text(&self);
    fn show_message(&self, message: &str);
    fn show_properties(&self, properties: &HostProperties);
    fn close(&self);
}

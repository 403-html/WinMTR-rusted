// SPDX-License-Identifier: GPL-2.0-only
use std::net::{IpAddr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::fakes::{
    FakeNetwork, FakeResolver, MemoryClipboard, MemoryFiles, MemorySettings, NoSleep, RecordingView,
};
use winmtr_domain::ip_version::IpVersion;
use winmtr_domain::session_state::State;

const V6_HOST: IpAddr = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1));

struct Harness {
    view: Rc<RecordingView>,
    settings: Rc<MemorySettings>,
    clipboard: Rc<MemoryClipboard>,
    files: Rc<MemoryFiles>,
    presenter: MainPresenter,
}

fn harness_with(cmd: &str, settings: MemorySettings) -> Harness {
    let view = Rc::new(RecordingView::default());
    let settings = Rc::new(settings);
    let clipboard = Rc::new(MemoryClipboard::default());
    let files = Rc::new(MemoryFiles::default());
    let net = FakeNetwork::route(&[([10, 0, 0, 1], 1), ([10, 0, 0, 2], 5), ([8, 8, 8, 8], 9)]);
    let resolver = FakeResolver::default()
        .host("dns.google", [8, 8, 8, 8])
        .host_addrs("dual.example", &[V6_HOST, IpAddr::from([8, 8, 8, 8])])
        .host_addrs("v6only.example", &[V6_HOST]);
    let deps = PresenterDeps {
        view: view.clone(),
        settings: settings.clone(),
        clipboard: clipboard.clone(),
        files: files.clone(),
        session: SessionDeps {
            prober: Arc::new(net),
            resolver: Arc::new(resolver),
            sleeper: Arc::new(NoSleep),
            txt: Arc::new(crate::fakes::FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        },
    };
    let presenter = MainPresenter::new(deps, &CommandLine::parse(cmd));
    Harness { view, settings, clipboard, files, presenter }
}

fn harness() -> Harness {
    harness_with("", MemorySettings::default())
}

impl Harness {
    /// Ticks until `cond` holds or the deadline passes.
    fn tick_until(&mut self, what: &str, mut cond: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cond(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            self.presenter.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn trace_to_target(&mut self) {
        self.presenter.start_stop("dns.google", false);
        self.tick_until("three rows with replies", |h| {
            let m = h.view.last_model();
            m.rows.len() == 3 && m.rows.iter().all(|r| r[4] != "0")
        });
    }

    fn stop(&mut self) {
        self.presenter.start_stop("", false);
        self.tick_until("idle", |h| h.presenter.state() == State::Idle);
    }
}

#[test]
fn initial_render_is_idle_with_product_status_and_history_list() {
    let h = harness();
    let m = h.view.last_model();
    assert_eq!(
        (m.start_label, m.start_enabled, m.host_enabled, m.options_enabled),
        ("Start", true, true, true)
    );
    assert_eq!(m.status, PRODUCT_LINE);
    assert_eq!(m.rows, Vec::<[String; 9]>::new());
    assert_eq!(*h.view.history.borrow(), vec![CLEAR_HISTORY.to_owned()]);
}

#[test]
fn empty_host_is_rejected() {
    let mut h = harness();
    h.presenter.start_stop("   ", false);
    assert_eq!(*h.view.messages.borrow(), vec!["No host specified!".to_owned()]);
    assert_eq!(h.presenter.state(), State::Idle);
}

#[test]
fn status_shows_resolving_while_the_host_name_is_looked_up() {
    let mut h = harness();
    h.presenter.start_stop("dns.google", false);
    let statuses: Vec<String> = h.view.models.borrow().iter().map(|m| m.status.clone()).collect();
    assert!(statuses.contains(&"Resolving host dns.google...".to_owned()), "{statuses:?}");
    assert_eq!(h.view.last_model().status, "Double click on host name for more information.");
    h.stop();
}

#[test]
fn failed_resolution_restores_the_product_status() {
    let mut h = harness();
    h.presenter.start_stop("nowhere.invalid", false);
    assert_eq!(h.view.last_model().status, PRODUCT_LINE);
}

#[test]
fn unresolvable_host_is_rejected() {
    let mut h = harness();
    h.presenter.start_stop("nowhere.invalid", false);
    assert_eq!(*h.view.messages.borrow(), vec!["Unable to resolve hostname.".to_owned()]);
    assert_eq!(h.presenter.state(), State::Idle);
}

#[test]
fn start_traces_and_refreshes_rows_with_upstream_columns() {
    let mut h = harness();
    h.trace_to_target();
    let m = h.view.last_model();
    assert_eq!((m.start_label, m.host_enabled, m.options_enabled), ("Stop", false, false));
    assert_eq!(m.status, "Double click on host name for more information.");
    assert_eq!(m.rows[0][0], "10.0.0.1");
    assert_eq!(m.rows[0][1], "1");
    assert_eq!(m.rows[2][0], "8.8.8.8");
    assert_eq!(m.rows[2][1], "3");
    assert_eq!(m.rows[2][2], "0", "loss %");
    h.stop();
}

#[test]
fn starting_clears_the_previous_rows() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.start_stop("dns.google", false);
    assert_eq!(h.view.last_model().rows, Vec::<[String; 9]>::new());
    h.stop();
}

#[test]
fn stop_waits_for_last_packets_then_returns_to_idle() {
    let mut h = harness();
    h.trace_to_target();
    h.presenter.start_stop("", false);
    let m = h.view.last_model();
    assert_eq!(m.status, "Waiting for last packets in order to stop trace ...");
    assert!(!m.start_enabled);
    h.tick_until("idle", |h| h.presenter.state() == State::Idle);
    assert_eq!(h.view.last_model().status, PRODUCT_LINE);
}

#[test]
fn new_hosts_are_added_to_history_and_persisted() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    assert_eq!(*h.view.history.borrow(), vec!["dns.google".to_owned(), CLEAR_HISTORY.to_owned()]);
    let saved = h.settings.history.borrow().clone().unwrap();
    assert_eq!(saved.hosts().collect::<Vec<_>>(), vec!["dns.google"]);
}

#[test]
fn selecting_clear_history_and_pressing_start_clears_instead_of_tracing() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.start_stop(CLEAR_HISTORY, true);
    assert_eq!(h.presenter.state(), State::Idle);
    assert_eq!(*h.view.history.borrow(), vec![CLEAR_HISTORY.to_owned()]);
    assert_eq!(h.settings.history.borrow().clone().unwrap().hosts().count(), 0);
}

#[test]
fn closing_the_dropdown_on_clear_history_clears() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.history_closed(true);
    assert_eq!(*h.view.history.borrow(), vec![CLEAR_HISTORY.to_owned()]);
    h.presenter.history_closed(false);
}

#[test]
fn command_line_host_autostarts() {
    let mut h = harness_with("-n dns.google", MemorySettings::default());
    assert_eq!(*h.view.host_text.borrow(), "dns.google");
    assert_eq!(h.presenter.state(), State::Tracing);
    assert!(!h.presenter.options().resolve_names());
    h.stop();
}

#[test]
fn command_line_overrides_stored_options() {
    let stored = MemorySettings::default();
    *stored.options.borrow_mut() = Some(Options::new(2.0, 100, 50, true).unwrap());
    let h = harness_with("-s 32", stored);
    assert_eq!(h.presenter.options().ping_size(), 32);
    assert_eq!(h.presenter.options().interval_ms(), 2000);
}

#[test]
fn double_click_shows_properties_only_while_tracing() {
    let mut h = harness();
    h.presenter.row_activated(0);
    assert_eq!(h.view.properties.borrow().len(), 0);
    h.trace_to_target();
    h.presenter.row_activated(2);
    assert_eq!(h.view.properties.borrow()[0].ip, "8.8.8.8");
    h.presenter.row_activated(99);
    assert_eq!(h.view.properties.borrow().len(), 1);
    h.stop();
}

#[test]
fn copy_text_puts_the_upstream_report_on_the_clipboard() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.copy(ExportKind::Text);
    let text = h.clipboard.0.borrow().clone().unwrap();
    assert!(text.starts_with("|------"));
    assert!(text.contains("                                 8.8.8.8 -    0 |"));
    assert!(text.ends_with(&format!("   {PRODUCT_LINE}")));
}

#[test]
fn copy_html_puts_the_html_report_on_the_clipboard() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.copy(ExportKind::Html);
    let html = h.clipboard.0.borrow().clone().unwrap();
    assert!(html.starts_with("<html>"));
    assert!(html.contains("<tr><td>8.8.8.8</td>"));
}

#[test]
fn export_writes_the_report_to_the_chosen_file() {
    let mut h = harness();
    h.trace_to_target();
    h.stop();
    h.presenter.export_to(ExportKind::Html, &PathBuf::from("out.html"));
    let files = h.files.0.borrow();
    assert_eq!(files[0].0, PathBuf::from("out.html"));
    assert!(files[0].1.starts_with("<html>"));
}

#[test]
fn export_before_any_trace_lists_30_unanswered_hops_like_upstream() {
    let h = harness();
    h.presenter.copy(ExportKind::Text);
    let text = h.clipboard.0.borrow().clone().unwrap();
    assert_eq!(text.matches("No response from host").count(), 30);
}

#[test]
fn options_dialog_shows_current_values_and_saves_valid_changes() {
    let mut h = harness();
    assert_eq!(
        h.presenter.options_form(),
        OptionsForm {
            interval: "1.0".into(),
            ping_size: "64".into(),
            max_lru: "128".into(),
            resolve_names: true,
            ip_version: IpVersion::Auto,
            as_lookup: false,
            first_hop: "1".into(),
            tcp_port: String::new(),
        }
    );
    h.presenter.apply_options(&OptionsForm {
        interval: "2.5".into(),
        ping_size: "128".into(),
        max_lru: "10".into(),
        resolve_names: false,
        ip_version: IpVersion::Auto,
        as_lookup: false,
        first_hop: "1".into(),
        tcp_port: String::new(),
    });
    let o = h.presenter.options();
    assert_eq!((o.interval_ms(), o.ping_size(), o.max_lru(), o.resolve_names()), (2500, 128, 10, false));
    assert_eq!(*h.settings.options.borrow(), Some(o));
}

#[test]
fn tcp_port_is_shown_saved_and_validated() {
    let mut h = harness();
    let mut form = h.presenter.options_form();
    form.tcp_port = "443".into();
    h.presenter.apply_options(&form);
    assert_eq!(h.presenter.options().tcp_port(), Some(443));
    assert_eq!(h.presenter.options_form().tcp_port, "443");
    form.tcp_port = "70000".into();
    h.presenter.apply_options(&form);
    assert_eq!(h.view.messages.borrow().len(), 1, "out of range is reported");
    assert_eq!(h.presenter.options().tcp_port(), Some(443));
    form.tcp_port = String::new();
    h.presenter.apply_options(&form);
    assert_eq!(h.presenter.options().tcp_port(), None, "empty turns TCP off");
}

#[test]
fn invalid_options_are_reported_and_not_saved() {
    let mut h = harness();
    h.presenter.apply_options(&OptionsForm {
        interval: "1".into(),
        ping_size: "99999".into(),
        max_lru: "10".into(),
        resolve_names: true,
        ip_version: IpVersion::Auto,
        as_lookup: false,
        first_hop: "1".into(),
        tcp_port: String::new(),
    });
    assert_eq!(h.view.messages.borrow().len(), 1);
    assert_eq!(h.presenter.options(), Options::default());
    assert!(h.settings.options.borrow().is_none());
}

#[test]
fn shrinking_max_lru_trims_saved_history() {
    let mut h = harness();
    for host in ["1.1.1.1", "2.2.2.2", "3.3.3.3"] {
        h.presenter.start_stop(host, false);
        h.stop();
    }
    h.presenter.apply_options(&OptionsForm {
        interval: "1.0".into(),
        ping_size: "64".into(),
        max_lru: "2".into(),
        resolve_names: true,
        ip_version: IpVersion::Auto,
        as_lookup: false,
        first_hop: "1".into(),
        tcp_port: String::new(),
    });
    let saved = h.settings.history.borrow().clone().unwrap();
    assert_eq!(saved.hosts().collect::<Vec<_>>(), vec!["1.1.1.1", "2.2.2.2"]);
}

#[test]
fn exit_when_idle_closes() {
    let mut h = harness();
    h.presenter.exit();
    assert!(*h.view.closed.borrow());
}

#[test]
fn exit_while_tracing_closes_after_the_trace_ends() {
    let mut h = harness();
    h.trace_to_target();
    h.presenter.exit();
    assert!(!*h.view.closed.borrow());
    h.tick_until("closed", |h| *h.view.closed.borrow());
}

fn ip_version_harness(version: IpVersion) -> Harness {
    let mut h = harness();
    let mut form = h.presenter.options_form();
    form.ip_version = version;
    h.presenter.apply_options(&form);
    h
}

#[test]
fn automatic_ip_version_traces_a_dual_stack_host_over_ipv4() {
    let mut h = ip_version_harness(IpVersion::Auto);
    h.presenter.start_stop("dual.example", false);
    assert_eq!(h.presenter.current_table().target(), IpAddr::from([8, 8, 8, 8]));
}

#[test]
fn ipv6_option_traces_the_ipv6_address() {
    let mut h = ip_version_harness(IpVersion::V6);
    h.presenter.start_stop("dual.example", false);
    assert_eq!(h.presenter.current_table().target(), V6_HOST);
}

#[test]
fn automatic_ip_version_falls_back_to_ipv6() {
    let mut h = ip_version_harness(IpVersion::Auto);
    h.presenter.start_stop("v6only.example", false);
    assert_eq!(h.presenter.current_table().target(), V6_HOST);
}

#[test]
fn ipv4_option_rejects_an_ipv6_only_host() {
    let mut h = ip_version_harness(IpVersion::V4);
    h.presenter.start_stop("v6only.example", false);
    assert_eq!(
        h.view.messages.borrow().last().map(String::as_str),
        Some("No IPv4 address found for v6only.example.")
    );
    assert_eq!(h.presenter.state(), State::Idle);
}

#[test]
fn ip_version_is_saved_with_the_options() {
    let h = ip_version_harness(IpVersion::V6);
    assert_eq!(h.presenter.options().ip_version(), IpVersion::V6);
    assert_eq!(h.settings.options.borrow().map(|o| o.ip_version()), Some(IpVersion::V6));
}

#[test]
fn ipv6_literal_does_not_show_resolving_status() {
    let mut h = harness();
    h.presenter.start_stop("2001:db8::1", false);
    assert!(h.view.models.borrow().iter().all(|m| !m.status.starts_with("Resolving")));
}

#[test]
fn as_lookup_option_is_applied_and_saved() {
    let mut h = harness();
    let mut form = h.presenter.options_form();
    assert!(!form.as_lookup);
    form.as_lookup = true;
    h.presenter.apply_options(&form);
    assert!(h.presenter.options().as_lookup());
    assert_eq!(h.settings.options.borrow().map(|o| o.as_lookup()), Some(true));
    assert!(h.presenter.options_form().as_lookup);
}

#[test]
fn start_at_hop_numbers_rows_by_their_real_hop() {
    let mut h = harness_with("-f 2", MemorySettings::default());
    h.presenter.start_stop("dns.google", false);
    h.tick_until("two rows with replies", |h| {
        let m = h.view.last_model();
        m.rows.len() == 2 && m.rows.iter().all(|r| r[4] != "0")
    });
    let m = h.view.last_model();
    assert_eq!((m.rows[0][0].as_str(), m.rows[0][1].as_str()), ("10.0.0.2", "2"));
    assert_eq!((m.rows[1][0].as_str(), m.rows[1][1].as_str()), ("8.8.8.8", "3"));
    h.stop();
}

#[test]
fn start_at_hop_option_is_validated_and_saved() {
    let mut h = harness();
    let mut form = h.presenter.options_form();
    assert_eq!(form.first_hop, "1");
    form.first_hop = "31".into();
    h.presenter.apply_options(&form);
    assert_eq!(*h.view.messages.borrow(), vec!["Start at hop must be between 1 and 30 (got 31).".to_owned()]);
    assert!(h.settings.options.borrow().is_none());
    form.first_hop = "4".into();
    h.presenter.apply_options(&form);
    assert_eq!(h.settings.options.borrow().map(|o| o.first_hop().get()), Some(4));
    assert_eq!(h.presenter.options_form().first_hop, "4");
}

#[test]
fn single_hop_trace_keeps_updating() {
    let mut h = harness();
    h.presenter.start_stop("10.0.0.1", false);
    h.tick_until("one row with a reply", |h| {
        let m = h.view.last_model();
        m.rows.len() == 1 && m.rows[0][4] != "0"
    });
    let first = h.view.last_model().rows[0][3].parse::<u32>().unwrap();
    h.tick_until("more probes sent", |h| h.view.last_model().rows[0][3].parse::<u32>().unwrap() > first + 2);
    h.stop();
}

#[test]
fn ctrl_a_selects_the_host_text_only_while_it_can_be_edited() {
    let mut h = harness();
    h.presenter.select_all();
    assert_eq!(*h.view.host_selections.borrow(), 1);
    h.presenter.start_stop("dns.google", false);
    h.presenter.select_all();
    assert_eq!(*h.view.host_selections.borrow(), 1);
    h.stop();
}

#[test]
fn product_line_is_name_version_and_origin() {
    let expected = format!("WinMTR-rusted v{} - Rust port of WinMTR v0.92", env!("CARGO_PKG_VERSION"));
    assert_eq!(PRODUCT_LINE, expected);
}

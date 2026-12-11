// SPDX-License-Identifier: GPL-2.0-only
//! Command-line report mode: trace a fixed number of cycles and render the
//! same text report the window exports. Not in upstream WinMTR; requested in
//! WinMTR-Official#2 and White-Tiger/WinMTR#16.

use std::net::IpAddr;

use winmtr_domain::cycles::Cycles;
use winmtr_domain::options::Options;
use winmtr_domain::report::{ReportRenderer, ReportRow, TextReport};

use crate::presenter::PRODUCT_LINE;
use crate::session::{SessionDeps, TraceSession};
use crate::target::{TargetError, resolve_target};

/// One report run.
#[derive(Debug, Clone)]
pub struct ReportRequest {
    pub host: String,
    pub options: Options,
    pub cycles: Cycles,
}

/// Traces `request.host` for `request.cycles` probes per hop and returns the
/// text report. `on_start` is told the address being traced before the
/// (possibly long) trace begins.
///
/// # Errors
/// [`TargetError`] when the host cannot be traced.
pub fn run_report(
    request: &ReportRequest,
    deps: SessionDeps,
    on_start: impl FnOnce(IpAddr),
) -> Result<String, TargetError> {
    let target = resolve_target(
        deps.resolver.as_ref(),
        deps.prober.as_ref(),
        &request.host,
        request.options.ip_version(),
    )?;
    on_start(target);
    let table = TraceSession::start_cycles(target, request.options, request.cycles, deps).wait();
    let rows: Vec<ReportRow> = table.visible().iter().map(ReportRow::from_hop).collect();
    Ok(TextReport::new(PRODUCT_LINE).render(&rows))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::fakes::{FakeNetwork, FakeResolver, FakeTxt, NoSleep};
    use winmtr_domain::ip_version::IpVersion;

    fn deps() -> SessionDeps {
        SessionDeps {
            prober: Arc::new(FakeNetwork::route(&[([10, 0, 0, 1], 1), ([8, 8, 8, 8], 9)])),
            resolver: Arc::new(
                FakeResolver::default().host("dns.google", [8, 8, 8, 8]).ptr([10, 0, 0, 1], "gw.lan"),
            ),
            sleeper: Arc::new(NoSleep),
            txt: Arc::new(FakeTxt::default()),
            tcp: Arc::new(crate::fakes::FakeTcp::default()),
        }
    }

    fn request(host: &str, cycles: i32) -> ReportRequest {
        ReportRequest {
            host: host.into(),
            options: Options::default(),
            cycles: Cycles::from_arg(Some(cycles)).unwrap(),
        }
    }

    #[test]
    fn report_has_one_row_per_hop_with_the_requested_cycles() {
        let mut started = None;
        let text = run_report(&request("dns.google", 3), deps(), |a| started = Some(a)).unwrap();
        assert_eq!(started, Some(IpAddr::from([8, 8, 8, 8])));
        assert!(text.contains("WinMTR statistics"), "{text}");
        let rows: Vec<&str> = text.lines().filter(|l| l.contains(" -    ")).collect();
        assert_eq!(rows.len(), 2, "{text}");
        assert!(rows[0].contains("gw.lan") && rows[1].contains("8.8.8.8"), "{text}");
        assert!(rows.iter().all(|r| r.contains("|    3 |    3 |")), "{text}");
        assert!(text.ends_with(PRODUCT_LINE));
    }

    #[test]
    fn unresolvable_host_is_an_error_and_nothing_is_traced() {
        let mut started = false;
        let err = run_report(&request("nope.invalid", 1), deps(), |_| started = true).unwrap_err();
        assert_eq!(err, TargetError::Unresolved);
        assert!(!started);
    }

    #[test]
    fn forced_ip_version_without_address_is_an_error() {
        let mut r = request("dns.google", 1);
        r.options = r.options.with_ip_version(IpVersion::V6);
        let err = run_report(&r, deps(), |_| {}).unwrap_err();
        assert_eq!(err.to_string(), "No IPv6 address found for dns.google.");
    }
}

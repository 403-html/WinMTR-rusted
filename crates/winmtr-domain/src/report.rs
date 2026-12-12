// SPDX-License-Identifier: GPL-2.0-only
//! Text and HTML statistics reports (upstream `OnCTTC`/`OnEXPT` and `OnCHTC`/`OnEXPH`).
//!
//! Both clipboard and file exports use the same renderers.

use crate::hop::Hop;

/// Shown in place of an empty hop name.
pub const NO_RESPONSE: &str = "No response from host";

/// One formatted line of statistics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRow {
    pub host: String,
    pub loss_percent: u32,
    pub sent: u32,
    pub received: u32,
    pub best_ms: u32,
    pub avg_ms: u32,
    pub worst_ms: u32,
    pub last_ms: u32,
}

impl ReportRow {
    pub fn from_hop(hop: &Hop) -> Self {
        let name = hop.display_name();
        let s = hop.stats();
        Self {
            host: if name.is_empty() { NO_RESPONSE.to_owned() } else { name },
            loss_percent: s.loss_percent(),
            sent: s.sent(),
            received: s.received(),
            best_ms: s.best_ms(),
            avg_ms: s.avg_ms(),
            worst_ms: s.worst_ms(),
            last_ms: s.last_ms(),
        }
    }
}

/// A report format. New formats are added as new implementations (open/closed).
pub trait ReportRenderer {
    fn render(&self, rows: &[ReportRow]) -> String;
}

/// Fixed-width text table, CRLF line endings, with a trailing product line.
#[derive(Debug, Clone)]
pub struct TextReport {
    footer: String,
}

impl TextReport {
    pub fn new(footer: impl Into<String>) -> Self {
        Self { footer: footer.into() }
    }
}

impl ReportRenderer for TextReport {
    fn render(&self, rows: &[ReportRow]) -> String {
        use std::fmt::Write as _;
        let mut out = String::from(concat!(
            "|------------------------------------------------------------------------------------------|\r\n",
            "|                                      WinMTR statistics                                   |\r\n",
            "|                       Host              -   %  | Sent | Recv | Best | Avrg | Wrst | Last |\r\n",
            "|------------------------------------------------|------|------|------|------|------|------|\r\n",
        ));
        for r in rows {
            let _ = write!(
                out,
                "|{:>40} - {:>4} | {:>4} | {:>4} | {:>4} | {:>4} | {:>4} | {:>4} |\r\n",
                r.host, r.loss_percent, r.sent, r.received, r.best_ms, r.avg_ms, r.worst_ms, r.last_ms
            );
        }
        out.push_str(
            "|________________________________________________|______|______|______|______|______|______|\r\n",
        );
        out.push_str("   ");
        out.push_str(&self.footer);
        out
    }
}

/// Minimal HTML table, CRLF line endings.
#[derive(Debug, Clone, Copy, Default)]
pub struct HtmlReport;

impl ReportRenderer for HtmlReport {
    fn render(&self, rows: &[ReportRow]) -> String {
        use std::fmt::Write as _;
        let mut out = String::from(concat!(
            "<html><head><title>WinMTR Statistics</title></head><body bgcolor=\"white\">\r\n",
            "<center><h2>WinMTR statistics</h2></center>\r\n",
            "<p align=\"center\"> <table border=\"1\" align=\"center\">\r\n",
            "<tr><td>Host</td> <td>%</td> <td>Sent</td> <td>Recv</td> <td>Best</td> <td>Avrg</td> <td>Wrst</td> <td>Last</td></tr>\r\n",
        ));
        for r in rows {
            let _ = write!(
                out,
                "<tr><td>{}</td> <td>{:>4}</td> <td>{:>4}</td> <td>{:>4}</td> <td>{:>4}</td> <td>{:>4}</td> <td>{:>4}</td> <td>{:>4}</td></tr>\r\n",
                escape_html(&r.host),
                r.loss_percent,
                r.sent,
                r.received,
                r.best_ms,
                r.avg_ms,
                r.worst_ms,
                r.last_ms
            );
        }
        out.push_str("</table></body></html>\r\n");
        out
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome::ProbeOutcome;
    use crate::table::{HopTable, Ttl};
    use std::net::IpAddr;

    fn rows() -> Vec<ReportRow> {
        vec![
            ReportRow {
                host: "router.lan".into(),
                loss_percent: 0,
                sent: 12,
                received: 12,
                best_ms: 1,
                avg_ms: 2,
                worst_ms: 9,
                last_ms: 1,
            },
            ReportRow {
                host: NO_RESPONSE.into(),
                loss_percent: 100,
                sent: 3,
                received: 0,
                best_ms: 0,
                avg_ms: 0,
                worst_ms: 0,
                last_ms: 0,
            },
        ]
    }

    #[test]
    fn row_from_unanswered_hop_says_no_response() {
        let mut t = HopTable::new(IpAddr::from([1, 1, 1, 1]));
        let ttl = Ttl::new(1).unwrap();
        t.record(ttl, ProbeOutcome::NoReply);
        let row = ReportRow::from_hop(t.hop(ttl));
        assert_eq!(row.host, NO_RESPONSE);
        assert_eq!((row.sent, row.received, row.loss_percent), (1, 0, 100));
    }

    #[test]
    fn row_from_answered_hop_copies_statistics() {
        let mut t = HopTable::new(IpAddr::from([1, 1, 1, 1]));
        let ttl = Ttl::new(1).unwrap();
        let from = IpAddr::from([10, 0, 0, 1]);
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 4_000 });
        t.record(ttl, ProbeOutcome::Reply { from, rtt_us: 8_000 });
        let row = ReportRow::from_hop(t.hop(ttl));
        assert_eq!(
            row,
            ReportRow {
                host: "10.0.0.1".into(),
                loss_percent: 0,
                sent: 2,
                received: 2,
                best_ms: 4,
                avg_ms: 6,
                worst_ms: 8,
                last_ms: 8,
            }
        );
    }

    #[test]
    fn text_report_matches_upstream_layout_byte_for_byte() {
        let expected = concat!(
            "|------------------------------------------------------------------------------------------|\r\n",
            "|                                      WinMTR statistics                                   |\r\n",
            "|                       Host              -   %  | Sent | Recv | Best | Avrg | Wrst | Last |\r\n",
            "|------------------------------------------------|------|------|------|------|------|------|\r\n",
            "|                              router.lan -    0 |   12 |   12 |    1 |    2 |    9 |    1 |\r\n",
            "|                   No response from host -  100 |    3 |    0 |    0 |    0 |    0 |    0 |\r\n",
            "|________________________________________________|______|______|______|______|______|______|\r\n",
            "   FOOTER",
        );
        assert_eq!(TextReport::new("FOOTER").render(&rows()), expected);
    }

    #[test]
    fn text_report_does_not_truncate_long_host_names() {
        let mut r = rows();
        r.truncate(1);
        r[0].host = "a".repeat(45);
        let out = TextReport::new("").render(&r);
        assert!(out.contains(&format!("|{} -    0 |", "a".repeat(45))));
    }

    #[test]
    fn html_report_escapes_host_names() {
        let mut r = rows();
        r.truncate(1);
        r[0].host = r#"<script>alert("x")</script> & co"#.into();
        let out = HtmlReport.render(&r);
        assert!(
            out.contains("<tr><td>&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; co</td>"),
            "{out}"
        );
        assert!(!out.contains("<script>"));
    }

    #[test]
    fn html_report_matches_upstream_layout_byte_for_byte() {
        let expected = concat!(
            "<html><head><title>WinMTR Statistics</title></head><body bgcolor=\"white\">\r\n",
            "<center><h2>WinMTR statistics</h2></center>\r\n",
            "<p align=\"center\"> <table border=\"1\" align=\"center\">\r\n",
            "<tr><td>Host</td> <td>%</td> <td>Sent</td> <td>Recv</td> <td>Best</td> <td>Avrg</td> <td>Wrst</td> <td>Last</td></tr>\r\n",
            "<tr><td>router.lan</td> <td>   0</td> <td>  12</td> <td>  12</td> <td>   1</td> <td>   2</td> <td>   9</td> <td>   1</td></tr>\r\n",
            "<tr><td>No response from host</td> <td> 100</td> <td>   3</td> <td>   0</td> <td>   0</td> <td>   0</td> <td>   0</td> <td>   0</td></tr>\r\n",
            "</table></body></html>\r\n",
        );
        assert_eq!(HtmlReport.render(&rows()), expected);
    }
}

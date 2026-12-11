// WinMTR-rusted - a Rust port of WinMTR.
// Copyright (C) 2000-2011 the WinMTR authors (see NOTICE).
// Copyright (C) 2026 Tymoteusz Stępień (403-html).
// SPDX-License-Identifier: GPL-2.0-only

//! Composition root of the command-line report: a console program, so shells
//! wait for it, can redirect its output and read its exit code.

use std::process::ExitCode;

const USAGE: &str = concat!(
    "WinMTR-cli ",
    env!("CARGO_PKG_VERSION"),
    " - traceroute and ping report (WinMTR-rusted)\n\n",
    "Usage: WinMTR-cli [options] target_host_name\n\n",
    "Traces the host, prints the WinMTR statistics table and exits.\n\n",
    "Options:\n",
    "     --count, -c VALUE. Pings per hop (default 10).\n",
    "     --interval, -i VALUE. Set ping interval in seconds (default 1.0).\n",
    "     --size, -s VALUE. Set ping size (default 64).\n",
    "     --numeric, -n. Do not resolve names.\n",
    "     --ipv4, -4. Trace over IPv4 only.\n",
    "     --ipv6, -6. Trace over IPv6 only.\n",
    "     --aslookup, -z. Show AS numbers (asks Team Cymru's DNS service).\n",
    "     --first-ttl, -f VALUE. Start at this hop (default 1).\n",
    "     --tcp-port, -P VALUE. Also reach the host over TCP on this port, for hosts\n",
    "                           that drop pings (routers are still found with ICMP).\n",
    "     --help, -h. Print this help.\n\n",
    "Settings saved by WinMTR.exe are not used, so results do not depend on them.\n",
    "Exit codes: 0 report printed, 1 host could not be traced, 2 bad usage.\n",
);

/// Bad usage (mtr and most tools use 2).
const USAGE_ERROR: u8 = 2;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::io::Write as _;
    use std::sync::Arc;

    use winmtr_app::cli_report::{ReportRequest, run_report};
    use winmtr_app::ports::ThreadSleeper;
    use winmtr_app::session::SessionDeps;
    use winmtr_domain::cmdline::CommandLine;
    use winmtr_domain::cycles::Cycles;
    use winmtr_domain::options::Options;
    use winmtr_windows::dns::SystemTxt;
    use winmtr_windows::icmp::IcmpProber;
    use winmtr_windows::resolver::SystemResolver;
    use winmtr_windows::tcp::TcpProber;

    let raw: Vec<String> = std::env::args().skip(1).collect();
    let cmd = CommandLine::parse(&raw.join(" "));
    if cmd.help {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Some(host) = cmd.host.clone() else {
        eprint!("No host specified!\n\n{USAGE}");
        return ExitCode::from(USAGE_ERROR);
    };
    let cycles = match Cycles::from_arg(cmd.count) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(USAGE_ERROR);
        }
    };
    let options = Options::default().with_overrides(&cmd);
    let prober = match IcmpProber::open() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Unable to open the ICMP service: {e}");
            return ExitCode::FAILURE;
        }
    };
    let deps = SessionDeps {
        prober: Arc::new(prober),
        resolver: Arc::new(SystemResolver),
        sleeper: Arc::new(ThreadSleeper),
        txt: Arc::new(SystemTxt),
        tcp: Arc::new(TcpProber),
    };
    let request = ReportRequest { host: host.clone(), options, cycles };
    let report = run_report(&request, deps, |addr| {
        eprintln!("Tracing {host} ({addr}), {} pings per hop...", cycles.get());
    });
    match report {
        Ok(text) => {
            let mut out = std::io::stdout().lock();
            // The report uses CRLF already, as WinMTR's exports do.
            let _ = writeln!(out, "{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprint!("WinMTR-rusted runs on Windows only.\n\n{USAGE}");
    ExitCode::from(USAGE_ERROR)
}

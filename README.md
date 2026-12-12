<div align="center">

# WinMTR-rusted

**Traceroute and ping in one window, for Windows. Now in Rust.**

[![CI](https://github.com/403-html/WinMTR-rusted/actions/workflows/ci.yml/badge.svg)](https://github.com/403-html/WinMTR-rusted/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/403-html/WinMTR-rusted)](https://github.com/403-html/WinMTR-rusted/releases/latest)
[![License: GPL v2](https://img.shields.io/badge/license-GPL%20v2-blue)](LICENSE)

![WinMTR-rusted tracing one.one.one.one from hop 3, with AS numbers](docs/screenshot.png)

</div>

Type a host, press Start, and watch loss and latency for every hop on the way
there. That's [WinMTR](https://github.com/WinMTR/WinMTR-Official), the tool
network people have been reaching for since 2000. Its C++ code hasn't moved since
2011, so, as all good things lately, here it is in Rust.

At its core it's 1:1 with WinMTR v0.92: same window, options, exports and registry
keys, so your old host history is still there. On top of that, the things people
have asked WinMTR for over the years.

## Features

- **Everything WinMTR did.** Same columns, Copy/Export as text or HTML, Host
  properties on double-click, and the same command line.
- **IPv6.** Automatic, IPv4 or IPv6, still without administrator rights.
- **Command-line report.** `WinMTR-cli.exe` traces, prints the table and exits, for
  scripts and support tickets.
- **AS numbers per hop** (opt-in), like `mtr -z`: `AS13335 one.one.one.one`.
- **Start at hop N.** For when you've met your own router enough times already.
- **TCP mode** for hosts that drop pings: `-P 443` reaches the target over TCP,
  while the routers on the way still answer pings.
- **Jitter and StDev.** Double-click a hop for its standard deviation, jitter and
  ping times to a tenth of a millisecond.
- **Steady probing.** One probe per hop per interval on a fixed schedule, spread across
  hops, so routers' rate limits don't show up as fake loss. The trace ends where a
  router says the host is unreachable.
- **Sharp on any display.** Scales to each monitor and remembers where you left the window.
- **Bugs from 2003 fixed.** No negative ping times, no "Unable to get raw socket!",
  no busy loop when the network is gone, and Stop stops at once. Details in the
  [changelog](CHANGELOG.md).
- **One small exe**, for x64, x86 and ARM64. No installer, no runtime, no ads.

## Get it

Download the zip from the [latest release](https://github.com/403-html/WinMTR-rusted/releases/latest)
and run `WinMTR.exe` from the folder for your system (`WinMTR-64` if unsure).
The exes aren't code-signed yet, so Windows SmartScreen may ask first:
**More info → Run anyway**.

```
WinMTR github.com                    # opens the window and starts tracing
WinMTR-cli -c 10 github.com          # 10 pings per hop, then a text report
WinMTR-cli -c 10 -f 3 -z github.com  # skip two hops, show AS numbers
WinMTR-cli -P 443 example.com        # host drops pings? reach it over TCP port 443
```

| Option | What it does |
|---|---|
| `-i`, `--interval SEC` | Time between pings (default 1.0, at least 0.1) |
| `-s`, `--size BYTES` | Ping size (default 64) |
| `-m`, `--maxLRU N` | Hosts kept in history (window only) |
| `-n`, `--numeric` | Don't resolve names |
| `-4`, `-6` | IPv4 or IPv6 only |
| `-z`, `--aslookup` | Show AS numbers (asks Team Cymru's DNS service) |
| `-f`, `--first-ttl N` | Start at hop N |
| `-P`, `--tcp-port N` | Also reach the host over TCP on port N, for hosts that drop pings |
| `-c`, `--count N` | Pings per hop (`WinMTR-cli` only, default 10) |

In TCP mode a firewall or load balancer that answers the connection for the host
shows up as the target, so the path can look shorter than it is.

## Build

```
cargo run --release -p winmtr -- github.com
cargo test --workspace
```

Test-first, with the logic kept away from the Windows plumbing. The details are in
[docs/PORTING_PLAN.md](docs/PORTING_PLAN.md), [docs/PARITY.md](docs/PARITY.md)
and [docs/adr/](docs/adr/). Versions are its own, starting at 1.0.0 for full parity
([CHANGELOG.md](CHANGELOG.md)).

<!-- Restore when releases are signed (docs/CODE_SIGNING.md):
## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

Signed releases are built only by this repository's
[Release workflow](.github/workflows/release.yml) on GitHub-hosted runners, from the
tagged source, and every signing request is approved manually.

Team roles:
- Committers and reviewers: [403-html](https://github.com/403-html)
- Approvers: [403-html](https://github.com/403-html) (repository owner)
-->

## Privacy

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or operating it.
It sends ICMP echo requests and DNS lookups only for the host you ask it to trace,
and keeps its settings and host history locally in the Windows registry. If you turn
on "Show AS numbers" (`-z`), which is off by default, the public addresses of the hops
on the route are also sent as DNS queries to Team Cymru's IP-to-ASN service
([privacy policy](https://www.team-cymru.com/privacy)); private addresses never are.

## License

GPL v2, like WinMTR itself. See [LICENSE](LICENSE), and [NOTICE](NOTICE) for
credits to the original authors.

# Changelog

All notable changes to WinMTR-rusted. Versions follow [Semantic Versioning](https://semver.org/)
and are independent of upstream WinMTR's version numbers; see
[docs/adr/0005-versioning.md](docs/adr/0005-versioning.md).

## [Unreleased]

## [1.4.2] - 2026-12-12

No more crash on close, and less than half the threads while tracing.

### Changed
- Hops beyond the target no longer keep a thread waiting: their threads end, and start
  again as soon as the path grows. A trace to a 7-hop target runs 7 probe
  threads instead of 30, and a grown path is picked up at once instead of within 1 s.

### Fixed
- Closing the window during or after a trace no longer crashes WinMTR on the way out
  (the window vanished, but Windows logged a crash). It tried to redraw the table on
  the closed window.

## [1.4.1] - 2026-12-12

Tracing is light on the processor again.

### Changed
- Hops beyond the target check once a second whether the path has grown, also at
  intervals below 1 s.

### Fixed
- Tracing no longer uses up to a fifth of a processor core at a 0.1 s interval (and up
  to 4 % at 1 s); it is back to about 2-3 % and under 1 %. The 1.4.0 Stop
  signal made the waiting hops wake each other hundreds of times per interval.

## [1.4.0] - 2026-12-12

Steadier, more accurate probing: jitter and standard deviation per hop, a Stop that
stops at once, and traces that end where the path does.

### Added
- Host properties shows the standard deviation of a hop's ping times and its jitter
  (mean and largest change between consecutive answers, like mtr's Javg and Jmax), and
  times to a tenth of a millisecond.

### Changed
- Hops start probing spread over the first interval (at most 1 s) instead of all at the
  same instant.
- The probe interval must be at least 0.1 s; a smaller saved value is raised to 0.1 s.
  At 0 s probes went back to back, flooding the path and tripping routers' rate limits.

### Fixed
- Stop and closing the window no longer wait for the rest of the interval (up to an
  hour with a 3600 s interval).
- The send rate no longer drifts below the interval over long runs.
- A router answering "destination unreachable" now shows with its address and ends
  the path, instead of every hop beyond it showing the error with no address and being
  probed forever.
- A passing ICMP error no longer replaces a hop's host name for the rest of the trace.
- If the path grows again (for example after a passing "unreachable"), the new hops are
  probed again instead of staying blank.
- TCP mode no longer sends a TCP probe where a router answered, which doubled the
  routers' ICMP replies and could show as loss there. Its round-trip times no longer
  include socket setup.
- Average ping is taken over microseconds instead of truncated milliseconds.
- The AS lookup works for IPv4-mapped IPv6 hops.

## [1.3.0] - 2026-12-11

TCP mode for hosts that drop pings, a window that scales on every monitor, and one
that remembers where you left it.

### Added
- The main window reopens where it was closed: same monitor, position, size, maximized
  state and column widths (kept in `HKCU\Software\WinMTR\Window`). If that monitor is
  gone it opens at the default size.
- TCP mode, for hosts that drop pings: set a TCP port in Options (or `-P PORT` /
  `--tcp-port PORT` on WinMTR.exe and WinMTR-cli.exe). Each probe then also tries a TCP
  connection to that port with the same TTL; routers are still found with ICMP, and the
  target shows up when it accepts or refuses the connection. Saved as `TCPPort` in
  `HKCU\Software\WinMTR\Config`; empty or 0 turns it off. Asked for in
  [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2).

### Fixed
- On a monitor with a different display scaling (e.g. a 200 % laptop screen next to a
  100 % external one) the window opened squeezed: controls kept their 100 % pixel sizes
  while the title bar, list header and status bar grew, and resizing did not help. All
  windows now scale their controls and fonts to the monitor they are on, and re-scale
  when moved to another monitor.
- The command-line help window cut off its last line.

## [1.2.3] - 2026-12-11

Names the port's copyright holder.

### Changed
- The License & Credits dialog, the exe file properties and NOTICE name the port's
  copyright holder: Tymoteusz Stępień (403-html).

## [1.2.2] - 2026-12-10

Shorter window title and footer, and security hardening.

### Changed
- The window title is just "WinMTR-rusted"; the version is in the status bar.
- The status bar and report footer read "WinMTR-rusted vX.Y.Z - Rust port of WinMTR v0.92";
  the license and credits stay in About.

### Security
- Both exes load the DLLs they import from System32 only, so a DLL named
  `iphlpapi.dll` or `dnsapi.dll` placed next to them (for example in Downloads)
  is no longer run.
- Both exes are built with Control Flow Guard.
- Host names from reverse DNS and AS owners from TXT answers lose control and
  bidi characters and are cut to a sane length, so a hop's DNS can no longer
  forge report rows, send terminal escapes to the console or disguise a name.
- The AS lookup no longer sends private addresses wrapped in IPv6 (6to4, NAT64,
  IPv4-compatible), site-local IPv6 or 198.18.0.0/15 to Team Cymru.

## [1.2.1] - 2026-12-10

Ctrl+A in the host box.

### Fixed
- Ctrl+A selects all text in the host box ([White-Tiger/WinMTR](https://github.com/White-Tiger/WinMTR) to-do list).

## [1.2.0] - 2026-12-10

Fixes for bugs WinMTR always had, and starting a trace at a later hop.

### Added
- "Start at hop" ([WinMTR feature request 1](https://sourceforge.net/p/winmtr/feature-requests/1/)): Options field, saved as `FirstTTL`,
  and `-f`/`--first-ttl` as in mtr, for both programs. Hops before it are not
  probed or shown; the Nr column keeps the real hop numbers.

### Fixed
- A probe that fails at once (no network, ping blocked) no longer makes that hop
  send probes in a busy loop; every hop keeps one probe per interval.
- With an interval above 5 seconds, hops that never answer are no longer probed
  every 5 seconds.
- Round-trip times can no longer be larger than the time the request took
  ([WinMTR bug 1](https://sourceforge.net/p/winmtr/bugs/1/) and [2](https://sourceforge.net/p/winmtr/bugs/2/), negative times).
- Best no longer stays 0 when the first probe to a hop was lost.
- When Windows refuses to send pings, rows say "Ping blocked on this computer
  (access denied)." instead of showing no response ([WinMTR bug 4](https://sourceforge.net/p/winmtr/bugs/4/)). Other errors
  Windows reports for a failed ping, such as having no route, label the hop too.
- An IPv6 host on a computer without IPv6 gives a clear message instead of an
  empty trace.
- HTML export and Copy HTML escape host names, so a reverse-DNS name can no
  longer inject markup into the page.

### Changed
- Pings no longer allocate memory per request.

## [1.1.0] - 2026-12-09

First features beyond WinMTR v0.92, all requested for WinMTR over the years.

### Added
- IPv6 tracing over ICMPv6 (`Icmp6SendEcho2`), still without administrator rights.
  IPv6 addresses can be typed as the host.
- Options: "IP version" (Automatic, IPv4, IPv6), saved as `IPVersion` next to the
  upstream settings. Automatic traces over IPv4 when the host has an IPv4 address
  (as WinMTR did) and falls back to IPv6.
- Command line: `-4`/`--ipv4` and `-6`/`--ipv6`.
- A clear message when a host has no address of the chosen IP version.
- `WinMTR-cli.exe`, a command-line report: `WinMTR-cli -c 10 example.com` traces the
  host 10 times per hop and prints the same text table as Copy Text, then exits
  (exit code 0 report printed, 1 host could not be traced, 2 bad usage). Takes the
  window's options (`-i`, `-s`, `-n`, `-4`, `-6`, `-z`) but not its saved settings.
- AS numbers per hop: Options "Show AS numbers", or `-z`/`--aslookup` as in mtr. Hops
  show as `AS13335 one.one.one.one`; Host properties adds the network owner. Uses DNS
  TXT queries to Team Cymru's IP-to-ASN service through the Windows resolver, no extra
  tools. Off by default; private and special addresses are never sent.

## [1.0.0] - 2026-12-09

First release of the Rust port of WinMTR v0.92, at 1:1 feature parity with it.

### Added
- Traceroute and ping per hop over ICMP (`IcmpSendEcho`), no administrator rights needed.
- Main window like the original: host history, Start/Stop, Options, Exit, the 9-column
  hop table (Hostname, Nr, Loss %, Sent, Recv, Best, Avrg, Worst, Last), status bar.
- Copy text/HTML to the clipboard, export to `.txt` and `.html` in the original formats.
- Host properties on double-click, Options dialog, License & Credits, `--help`.
- Status bar shows "Resolving host ..." while looking up a name; focus returns to the host box after a trace.
- Same command line as the original: `--interval/-i`, `--size/-s`, `--maxLRU/-m`,
  `--numeric/-n`, `--help/-h`, and a host to start tracing right away.
- Settings and host history stored in the same registry keys as the original, so an
  existing WinMTR history carries over.
- 64-bit, 32-bit and ARM64 builds; single `.exe`, no installer, no runtime to install.

### Differences from WinMTR v0.92
- Invalid option values are rejected instead of accepted.
- "Clear History" removes every entry (upstream could leave some behind).
- Appnor ads and links are replaced by credits to the original authors.

[Unreleased]: https://github.com/403-html/WinMTR-rusted/compare/v1.4.2...HEAD
[1.4.2]: https://github.com/403-html/WinMTR-rusted/compare/v1.4.1...v1.4.2
[1.4.1]: https://github.com/403-html/WinMTR-rusted/compare/v1.4.0...v1.4.1
[1.4.0]: https://github.com/403-html/WinMTR-rusted/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/403-html/WinMTR-rusted/compare/v1.2.3...v1.3.0
[1.2.3]: https://github.com/403-html/WinMTR-rusted/compare/v1.2.2...v1.2.3
[1.2.2]: https://github.com/403-html/WinMTR-rusted/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/403-html/WinMTR-rusted/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/403-html/WinMTR-rusted/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/403-html/WinMTR-rusted/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/403-html/WinMTR-rusted/releases/tag/v1.0.0

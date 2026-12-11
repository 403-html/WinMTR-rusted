# Parity checklist: WinMTR v0.92 → WinMTR-rusted

Every user-visible behavior in the upstream source (`WinMTRDialog.cpp`, `WinMTRNet.cpp`,
`WinMTRMain.cpp`, `WinMTROptions.cpp`, `WinMTRProperties.cpp`, `WinMTR.rc`), where it
lives in the port, and how it was verified. Unit = automated test; Live = checked on
screen in the running app.

## Probing (`WinMTRNet`)

| Upstream behavior | Port | Verified |
|---|---|---|
| ICMP echo via `IcmpSendEcho`, no admin rights | `winmtr-windows::icmp` | Unit (loopback), Live |
| One worker per TTL 1..30, DF flag, payload of spaces, 5 s timeout | `winmtr-app::session`, `icmp` | Unit |
| Sleep `interval - rtt` after an answer; after no answer, sleep what is left of the interval (upstream: none, see below) | `session::Worker` | Unit |
| `IP_SUCCESS` / `IP_TTL_EXPIRED_TRANSIT` count as replies; 18 error texts | `icmp_status`, `outcome` | Unit |
| Visible hops: stop at target, else trim trailing repeats | `table::visible_hops` | Unit (incl. quirk at TTL 30) |
| Workers beyond the last visible hop stop | `session` | Unit |
| Reverse DNS per new hop address; off with "Resolve names" / `-n` | `session::Aggregator`, `resolver` | Unit, Live |
| Loss %, avg as integers; best/worst/last (`best` quirk fixed, see below) | `hop::HopStats` | Unit |
| IPv4 (IPv6 added in 1.1.0, see below) | resolver, prober | Unit + Live |

## Main window (`IDD_WINMTR_DIALOG`)

| Upstream behavior | Port | Verified |
|---|---|---|
| Host combo with history + "Clear History"; Start/Stop, Options, Exit | `gui::main_window` | Live |
| Copy Text / Copy HTML to clipboard, Export TEXT / Export HTML | presenter, `report` | Unit (byte-exact), Live |
| 9 columns with upstream widths; rows refresh every second | `view::COLUMNS`, presenter `tick` | Unit, Live |
| Unanswered hop shows "No response from host" | `report` | Unit, Live |
| Status texts: product line, double-click hint, "Waiting for last packets…", "Resolving host …" | `session_state`, presenter | Unit, Live |
| Idle/Tracing/Stopping/Exit state machine and control enabling | `session_state` | Unit, Live |
| Exit while tracing waits for last packets, then closes | `session_state`, presenter | Unit, Live |
| "No host specified!", "Unable to resolve hostname." | presenter | Unit |
| Enter starts, Esc exits; resizable, minimum 600×250 | GUI | Live |
| Focus returns to the host box when a trace ends | GUI | Live |
| Double-click a row while tracing → Host properties | presenter, `properties` | Unit, Live |
| Table keeps updating behind dialogs | GUI shell | Live |

## Dialogs

| Upstream behavior | Port | Verified |
|---|---|---|
| Options: interval (`%.1f`), ping size, max LRU, resolve names; License and Credits | `options_dialog`, presenter | Unit, Live |
| Host properties: name, IP, comment, sent/recv/loss, last/best/avg/worst `%.1f` | `properties`, `properties_dialog` | Unit, Live |
| License & Credits | `about` | Live |
| `--help` dialog | `about` | Live |

## Settings and command line

| Upstream behavior | Port | Verified |
|---|---|---|
| `HKCU\Software\WinMTR\Config` (PingSize, MaxLRU, UseDNS, Interval ms) | `registry` | Unit (temp key) |
| `HKCU\Software\WinMTR\LRU` ring (NrLRU, Host1..N); reads upstream's data | `history`, `registry` | Unit |
| Case-insensitive prefix match decides "already in history" | `history` | Unit |
| `-i/--interval`, `-s/--size`, `-m/--maxLRU`, `-n/--numeric`, `-h/--help`, host autostarts | `cmdline`, presenter | Unit, Live |
| Command line overrides stored options for the run | `options` | Unit |

## Known, deliberate differences

See also `docs/PORTING_PLAN.md` §3.
- Invalid option values are rejected (upstream accepted them; >8192-byte pings overflowed).
- Clear History / shrinking Max LRU remove exactly the right entries (upstream left some).
- Text export files have clean CRLF (upstream's text-mode write produced `\r\r\n`).
- Clipboard uses `CF_UNICODETEXT`.
- Upstream wrote default values and `Version`/`License`/`HomePage` into the registry on
  every start; the port writes settings only when they change.
- Appnor ads, links and status-bar link pane removed; decorative group boxes omitted.

## Bug fixes after 1.1.0

Upstream behaviors that were reproduced in 1.0.0 and are now fixed. Probing
cadence is unchanged: one probe per hop per interval, none skipped.
- **Busy loop when a probe fails at once.** Upstream sent the next probe right
  away after any probe without a reply, assuming it had waited the 5 s timeout.
  A request that fails immediately (no network, ping blocked) made it probe in
  a tight loop and inflate Sent. It now waits out the rest of the interval.
- **Silent hops probed faster than the interval.** With an interval above 5 s,
  hops that never answered were probed every 5 s. Same fix.
- **Implausible round-trip times** ([WinMTR bug 1](https://sourceforge.net/p/winmtr/bugs/1/),
  [2](https://sourceforge.net/p/winmtr/bugs/2/): negative times). A reported
  RTT is capped at the time the request measurably took (monotonic clock).
  Counters saturate instead of wrapping.
- **Best stuck at 0** when the first probe to a hop was lost. The first answer seeds it.
- **Ping refused by the computer** ([WinMTR bug 4](https://sourceforge.net/p/winmtr/bugs/4/),
  "Unable to get raw socket!"). The port never needed raw sockets or admin
  rights. When the system refuses an echo request (access denied) the row now says
  "Ping blocked on this computer (access denied).", and ICMP statuses returned with a
  failed call (e.g. "General failure.") label the hop, instead of empty rows.
- **HTML report did not escape host names**, so a crafted reverse-DNS name could
  inject markup into an exported page. They are escaped now.
- **IPv6 target without an IPv6 stack** showed 30 empty rows; it is now refused
  with "IPv6 is not available on this computer.".

## Beyond parity

Features added after 1.0.0; the plan is in [ROADMAP.md](ROADMAP.md).
- IPv6 tracing, "IP version" option (`IPVersion` registry value), `-4`/`-6`.
  Automatic keeps upstream's IPv4 behavior for any host that has an IPv4 address.
- `WinMTR-cli.exe`: command-line report (`-c` cycles), same text table as Copy Text.
- Start at hop N ([WinMTR feature request 1](https://sourceforge.net/p/winmtr/feature-requests/1/)):
  Options "Start at hop", `FirstTTL` registry value, `-f`/`--first-ttl`. Default 1, as upstream.
- AS lookup (`ASLookup` registry value, `-z`): off by default, so names, rows and
  exports stay exactly as upstream unless it is turned on.
- TCP mode ([WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2)):
  Options "TCP port", `TCPPort` registry value, `-P`/`--tcp-port`. Off by default.
- Per-monitor DPI scaling, and the main window's position, size and column widths
  kept in `HKCU\Software\WinMTR\Window` (upstream always opened at its default size).

# WinMTR → Rust porting plan

Upstream: <https://github.com/WinMTR/WinMTR-Official> (WinMTR v0.92, GPL v2),
surveyed at commit `06ece5f` (2025-11-26). ~4k lines of MFC/C++.

## 1. What upstream actually does (feature inventory)

### Probing engine (`WinMTRNet.cpp`)
- IPv4 only. Uses `ICMP.DLL` → `IcmpSendEcho` (no raw sockets, no admin rights).
- On Start: resolves host (`gethostbyname` unless the text is only digits/dots,
  then `inet_addr`), resets 256 hop slots, spawns **30 threads, one per TTL 1..30**.
- Each thread loops while tracing: send echo with that TTL, DF flag set, payload
  of `pingsize` bytes of `0x20`, timeout 5000 ms.
  - Always increments `xmit` for the hop.
  - On reply with status `IP_SUCCESS` or `IP_TTL_EXPIRED_TRANSIT`: `last = rtt`,
    `total += rtt`, best/worst update, `returned++`, set hop address (first time
    only, triggers a reverse-DNS thread if DNS is enabled).
  - Any other status: hop *name* is set to a fixed error string (19 mapped
    `IP_*` codes, default "General failure.").
  - After a reply, sleeps `interval*1000 - rtt` ms. When there was no reply
    (`IcmpSendEcho` returned 0) it loops immediately (it already waited the 5 s timeout).
  - Thread exits when its TTL > the current "max hop" (see below).
- **Max hop (`GetMax`)**: first hop index whose address == target → that +1;
  otherwise trims trailing hops that repeat the same non-zero address; default 30.
- Stats derived on read: `loss% = 100 - 100*returned/xmit` (integer),
  `avg = total/returned` (integer), all times in integer ms.
- Hop display name: resolved name, else dotted IPv4, else "" (shown as
  "No response from host").

### Main window (`WinMTRDialog.cpp`, `WinMTR.rc`)
- Host combo box (editable, LRU history + last item "Clear History"), Start/Stop,
  Options, Exit; "Copy Text to clipboard", "Copy HTML to clipboard", "Export TEXT",
  "Export HTML"; list view with 9 columns
  `Hostname | Nr | Loss % | Sent | Recv | Best | Avrg | Worst | Last`
  (widths 190,30,50,40,40,50,50,50,50); status bar; resizable, min 600×250.
- State machine IDLE / TRACING / STOPPING / EXIT driven by a 100 ms timer;
  the table redraws every 10th tick (1 s). Stop waits for the in-flight probes
  ("Waiting for last packets in order to stop trace ...").
- Double-click on a row while tracing → "Host properties" dialog
  (name, IP, comment "Host alive."/error text, sent/recv/loss, last/best/avg/worst as `%.1f`).
- Selecting "Clear History" (closeup or Start) wipes LRU.

### Options dialog
- Interval (sec, float, `%.1f`), Ping size (bytes), Max hosts in LRU list,
  Resolve names checkbox, "License and Credits" sub-dialog.
- Persisted to `HKCU\Software\WinMTR\Config` (`PingSize`, `MaxLRU`, `UseDNS`,
  `Interval` in ms, DWORDs). LRU in `HKCU\Software\WinMTR\LRU` (`NrLRU`, `Host1..N`,
  ring buffer). Defaults: size 64, interval 1.0, maxLRU 128, DNS on.
- Command-line values override the registry for that run.

### Command line (`WinMTRMain.cpp`)
- `WinMTR [options] target_host_name`
- `--interval/-i N`, `--size/-s N`, `--maxLRU/-m N`, `--numeric/-n`, `--help/-h`
  (help shows a dialog and exits). A host on the command line auto-starts the trace.
- Parsing is substring-based (`strstr("-i ")`) with a hand-rolled "last token is
  the host" rule; we reproduce it exactly and pin it with tests.

### Export formats
- Text (clipboard + `.txt`) — fixed-width table with `%40s` right-aligned host,
  `%4d` numbers, CRLF lines, footer line with the status-bar product string.
- HTML (clipboard + `.html`) — simple `<table border="1">`, no escaping.

## 2. Architecture

### 2.1 Style: hexagonal (ports & adapters) with a functional core

The dependency rule (Clean Architecture) points strictly inward:

```
          +-----------------------------------------------------------+
 adapters |  winmtr-win32 (GUI, registry, clipboard, file dialogs)    |
          |  winmtr-icmp  (IcmpSendEcho, getaddrinfo/getnameinfo)     |
          +-----------------------------+-----------------------------+
                                        | implements ports, depends on
          +-----------------------------v-----------------------------+
 app      |  winmtr-app: use cases + presenter (TraceSession,          |
          |  StartTrace/StopTrace, SaveOptions, Export, ClearHistory),  |
          |  view models; defines the PORTS (traits)                   |
          +-----------------------------+-----------------------------+
                                        | depends on
          +-----------------------------v-----------------------------+
 domain   |  winmtr-domain: pure values & rules, no I/O, no threads    |
          |  HopStats, HopTable, max-hop rule, ProbeOutcome,           |
          |  Options (validated), LruHistory, UiState machine,         |
          |  report renderers (text/html), command-line grammar        |
          +-----------------------------------------------------------+
```

- **domain** has zero dependencies (std only). Every rule from section 1 lives
  here as a pure function or an immutable value type.
- **app** orchestrates use cases and owns the port traits. It knows nothing
  about Win32, the registry or ICMP.DLL.
- **adapters** are thin and replaceable: an ICMP prober, a DNS resolver, a
  registry settings store, a Win32 view, and test fakes for all of them.
- The binary crate (`winmtr`) is the **composition root**: the only place that
  wires concrete adapters into the app layer.

Ports (traits owned by `winmtr-app`):

| Port | Responsibility | Production adapter | Test adapter |
|---|---|---|---|
| `Prober` | send one echo with a TTL, return `ProbeOutcome` | `IcmpProber` | scripted fake |
| `Resolver` | forward + reverse DNS (IPv4) | `SystemResolver` | table fake |
| `SettingsStore` | load/save `Options` and `LruHistory` | `RegistryStore` (HKCU\Software\WinMTR) | in-memory |
| `Clock` / `Sleeper` | time and inter-probe waits | `std` | virtual clock |
| `View` | render view models, show dialogs/messages | Win32 window | recording fake |
| `Clipboard`, `FileSink` | export targets | Win32 clipboard, `std::fs` | in-memory |

### 2.2 Design principles and the laws we hold ourselves to

**SOLID**
- *SRP*: one reason to change per module. Example: `HopStats` only aggregates
  samples; naming/formatting a hop is `HopView`; rendering a report is `TextReport`.
- *OCP*: new export formats (CSV, JSON later) are new `ReportRenderer` impls;
  new probe kinds (IPv6, UDP) are new `Prober` impls. No edits to the session.
- *LSP*: every port has a contract test suite that each adapter (real and fake)
  must pass, so fakes cannot drift from reality.
- *ISP*: small role traits (`Prober`, `Resolver`, `Clipboard`) instead of one
  "platform" god-trait.
- *DIP*: the app depends on traits it owns; adapters depend on the app, never the reverse.

**Other laws and patterns applied**
- *Law of Demeter*: the GUI talks only to the presenter's view models, never
  reaches through `session.table().hop(i).stats()`.
- *Command-Query Separation*: mutating calls (`record_reply`) return nothing;
  queries (`loss_percent`) never mutate.
- *Functional core, imperative shell*: all decisions (max hop, stats, state
  transitions, report text) are pure; threads, sockets and Win32 live at the edge.
- *Humble Object / MVP (passive view)*: the Win32 window has no logic; the
  presenter produces a fully formatted `MainViewModel` (rows, button labels and
  enabled flags, status text), which is what the tests assert on.
- *Explicit state machine*: `UiState` (Idle/Tracing/Stopping/Exit) as an enum
  with a total `transition(event) -> (state, effects)` function, replacing the
  upstream timer-polled mutex.
- *Make illegal states unrepresentable* / *parse, don't validate*: `Options` is
  constructed only through validation (`PingSize`, `Interval`, `MaxLru` newtypes);
  a `Hop` address is `Option<Ipv4Addr>`, not "0 means none".
- *Single writer, immutable snapshots*: each TTL worker sends `ProbeOutcome`
  messages over a channel to one aggregator that owns the `HopTable`; the UI
  reads cloned snapshots. No shared mutable state, no global mutex.
- *Postel's law, bounded*: the command-line parser accepts exactly what upstream
  accepts (quirks pinned by tests), nothing looser.
- *Errors as values*: `thiserror` enums per layer; no panics outside tests; the
  adapter maps Win32/ICMP status codes into domain `ProbeOutcome` variants once.
- *YAGNI / Gall's law*: parity first; IPv6, CLI-only mode, CSV export are
  listed as extensions but not built in milestone 1.

### 2.3 Testing strategy (TDD)
- Red/green/refactor per behavior; tests are named after the upstream rule they pin.
- Pyramid: domain unit tests (most), app tests with fakes (session, presenter,
  use cases), port contract tests, a few `#[ignore]` OS integration tests
  (loopback ICMP, registry round trip in a temp key), manual GUI checklist.
- Golden-file tests for text/HTML exports, byte-exact against the upstream format strings.
- Property tests (`proptest`) for invariants: `0 <= loss <= 100`,
  `best <= avg <= worst` once seeded, max-hop is always `1..=30`.
- CI: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, `cargo deny`
  (license check: all dependencies must be GPL-2.0-compatible).

### 2.4 Decisions are recorded
Architecture decisions go in `docs/adr/NNNN-title.md` (context, decision,
consequences). First ADRs: hexagonal layering, GUI toolkit, GPL-2.0-only
licensing, parity-quirk policy.

## 3. Parity policy

Milestone 1 is behavior-for-behavior. Known upstream quirks are preserved and
listed here, to be revisited after parity:
- `best` stayed 0 if the first probes to a hop were lost (it was only seeded when
  `xmit == 1`). **Fixed after 1.1.0**: the first answer seeds it.
- Integer-only averages/loss.
- HTML output was not escaped. **Fixed after 1.1.0**: host names are escaped.
- Text export written in C text mode turns `\r\n` into `\r\r\n` on disk — **we do
  not reproduce this**; files get clean CRLF.
- Option values are validated (upstream accepted anything, and a ping size
  over 8192 overflowed its buffer). Invalid values are rejected in the dialog;
  invalid command-line values are ignored.
- History: upstream "Clear History" deleted only slots `0..=NrLRU`, so wrapped
  entries came back after a restart, and shrinking Max LRU dropped one slot too
  many. We clear/trim exactly. The case-insensitive prefix match used to decide
  whether a host is already listed is kept.
- Settings live in upstream's `HKCU\Software\WinMTR` keys so options and history
  carry over; the `Version`/`License`/`HomePage` values are not overwritten.
- Clipboard gets `CF_UNICODETEXT` (Windows synthesizes upstream's `CF_TEXT`).
- GUI: decorative group boxes and the Appnor link pane in the status bar are omitted.
- Branding/ads (Appnor links) are replaced by attribution to the original
  authors; the port does not present itself as the upstream product.

## 4. Milestones
1. Workspace skeleton, ADRs, CI, `winmtr-domain` with tests (stats, max-hop,
   exports, CLI grammar, options/LRU, UI state machine).
2. `winmtr-app`: ports, TraceSession aggregator, presenter, use cases (all on fakes).
3. Adapters: ICMP prober, resolver, registry store (contract + integration tests).
4. Win32 GUI adapter at parity (main window, options, properties, license, help).
5. Release build, version resource/icon, README.

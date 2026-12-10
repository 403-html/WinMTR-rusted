# WinMTR-rusted

So, as all good things lately are being migrated to Rust, WinMTR gets the same
treatment.

[WinMTR](https://github.com/WinMTR/WinMTR-Official) is the classic Windows tool
that combines traceroute and ping in one window: type a host, press Start, and
watch loss and latency for every hop. It has served people well since 2000, and
the original C++/MFC code has barely moved since 2011. This is a rewrite of it
in Rust.

## The plan

1. **1:1 with the original first.** Same window, same columns, same options,
   same command line, same text/HTML exports, even the same registry keys, so
   your old host history shows up. Odd upstream behaviors are kept on purpose
   (and pinned by tests) until parity is reached.
2. **Then go further.** IPv6, a CLI mode, AS numbers per hop: things people
   asked WinMTR for. See [docs/ROADMAP.md](docs/ROADMAP.md).

Built test-first, with the rules kept apart from the Windows plumbing. The
details are in [docs/PORTING_PLAN.md](docs/PORTING_PLAN.md) and
[docs/adr/](docs/adr/).

## Download

Grab the zip from the [latest release](https://github.com/403-html/WinMTR-rusted/releases/latest).
Like the original, it has a `WinMTR-64` and a `WinMTR-32` folder (plus `WinMTR-ARM64`),
each with `WinMTR.exe`: no installer, nothing else to install. Not sure which
one? Use `WinMTR-64`.
The exes aren't code-signed yet, so Windows SmartScreen may ask first:
**More info → Run anyway**.

Next to it is `WinMTR-cli.exe`, for when you want the report without the window,
say for a script or to paste into a support ticket:

```
WinMTR-cli -c 10 github.com > report.txt
```

`WinMTR-cli --help` lists the options.

Or build it yourself:

```
cargo run --release -p winmtr -- github.com
cargo run --release -p winmtr-cli -- -c 5 github.com
```

Command line, same as the original:

```
WinMTR [--interval|-i SEC] [--size|-s BYTES] [--maxLRU|-m N] [--numeric|-n] [--help|-h] host
```

Added since: `-4`/`-6` (IP version), `-z` (AS numbers), `-f N` (start at hop N).

## Versions

WinMTR-rusted has its own version numbers (1.0.0 is the first, at full parity), separate from the
original's v0.92. Changes are in [CHANGELOG.md](CHANGELOG.md).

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

# WinMTR-rusted

A Rust port of [WinMTR](https://github.com/WinMTR/WinMTR-Official), the Windows
traceroute + ping network diagnostic tool.

Status: work in progress. Milestone 1 targets 1:1 feature parity with WinMTR v0.92.
See [docs/PORTING_PLAN.md](docs/PORTING_PLAN.md).

## Build and run

```
cargo build --release
target\release\WinMTR.exe github.com
```

Command line (same as upstream): `WinMTR [--interval|-i SEC] [--size|-s BYTES] [--maxLRU|-m N] [--numeric|-n] [--help|-h] host`

## Layout

| Crate | Role |
|---|---|
| `winmtr-domain` | Pure rules: hop stats, max-hop, reports, command line, options, history, window state machine |
| `winmtr-app` | Use cases, trace session, presenter, port traits, fakes |
| `winmtr-windows` | Adapters: ICMP (`IcmpSendEcho`), DNS, registry, files |
| `winmtr` | Win32 GUI (`winsafe`) and composition root |

## License

GPL-2.0-only, same as upstream WinMTR. See [LICENSE](LICENSE) and [NOTICE](NOTICE)
for the original copyright and attribution.

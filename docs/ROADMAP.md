# Roadmap

Milestone 1 (1:1 parity with WinMTR v0.92) shipped as 1.0.0. Milestone 2 takes
features people have asked WinMTR for, in this order, one pull request each:

| # | Feature | Asked for in | Status |
|---|---|---|---|
| 1 | IPv6 tracing (ICMPv6 via `Icmp6SendEcho2`, no admin rights), Automatic / IPv4 / IPv6 choice in Options, `-4` / `-6` | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#4) |
| 2 | Command-line report: `WinMTR-cli.exe` traces N cycles, prints the text report, exits. A separate console exe so shells wait for it and get its exit code | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#5) |
| 3 | AS number and network owner per hop, via DNS TXT queries to Team Cymru through the Windows resolver; off by default | [White-Tiger/WinMTR#27](https://github.com/White-Tiger/WinMTR/issues/27) | Done (#6) |
| 4 | TCP mode for hosts that drop pings: each probe also tries a TCP connection to a chosen port (Options, `-P` / `--tcp-port`); routers are still found with ICMP | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2) | Done (#22) |

Principles stay as in milestone 1: test-first, hexagonal layering, a single
portable exe per program, no third-party tools or drivers.

## Not possible

- **TCP-only trace** (mtr's `-T`, [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2)).
  Windows does not let programs send raw TCP packets, even as administrator,
  and does not tell a program about the ICMP "time exceeded" replies its TCP
  packets trigger (`TCP_FAIL_CONNECT_ON_ICMP_ERROR` was tried: it reports
  nothing for them). Tools that do it ship a packet driver such as Npcap. TCP
  mode (#4 above) covers the target instead.

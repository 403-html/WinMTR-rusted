# Roadmap

Milestone 1 (1:1 parity with WinMTR v0.92) shipped as 1.0.0. Milestone 2 takes
features people have asked WinMTR for, in this order, one pull request each:

| # | Feature | Asked for in | Status |
|---|---|---|---|
| 1 | IPv6 tracing (ICMPv6 via `Icmp6SendEcho2`, no admin rights), Automatic / IPv4 / IPv6 choice in Options, `-4` / `-6` | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#4) |
| 2 | Command-line report: `WinMTR-cli.exe` traces N cycles, prints the text report, exits. A separate console exe so shells wait for it and get its exit code | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#5) |
| 3 | AS number and network owner per hop, via DNS TXT queries to Team Cymru through the Windows resolver; off by default | [White-Tiger/WinMTR#27](https://github.com/White-Tiger/WinMTR/issues/27) | In progress |

Principles stay as in milestone 1: test-first, hexagonal layering, a single
portable exe per program, no third-party tools or drivers.

## Deferred

- **TCP probe mode** ([WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2)).
  Per-hop TCP traceroute needs raw sockets, which Windows desktop editions block
  for TCP even for administrators; tools that do it ship a packet driver such as
  Npcap. A TCP connect "ping" to the final host only would work without that, and
  can be picked up later.

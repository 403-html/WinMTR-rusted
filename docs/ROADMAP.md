# Roadmap

Milestone 1 (1:1 parity with WinMTR v0.92) shipped as 1.0.0. Milestone 2 takes
features people have asked WinMTR for, in this order, one pull request each:

| # | Feature | Asked for in | Status |
|---|---|---|---|
| 1 | IPv6 tracing (ICMPv6 via `Icmp6SendEcho2`, no admin rights), Automatic / IPv4 / IPv6 choice in Options, `-4` / `-6` | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#4) |
| 2 | Command-line report: `WinMTR-cli.exe` traces N cycles, prints the text report, exits. A separate console exe so shells wait for it and get its exit code | [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2), [White-Tiger/WinMTR#16](https://github.com/White-Tiger/WinMTR/issues/16) | Done (#5) |
| 3 | AS number and network owner per hop, via DNS TXT queries to Team Cymru through the Windows resolver; off by default | [White-Tiger/WinMTR#27](https://github.com/White-Tiger/WinMTR/issues/27) | Done (#6) |

Principles stay as in milestone 1: test-first, hexagonal layering, a single
portable exe per program, no third-party tools or drivers.

## TCP mode

Asked for in [WinMTR-Official#2](https://github.com/WinMTR/WinMTR-Official/issues/2).
A TCP port (Options dialog, `-P` / `--tcp-port`) makes every probe send an ICMP
echo and a TCP connection attempt with the same TTL. Routers still answer the
ICMP echo; the target is found when it accepts or refuses the connection, so a
host that drops pings shows up with its latency and loss.

A TCP-only trace stays out of reach without third-party drivers: Windows does
not let programs send raw TCP packets, even as administrator, and does not tell
a program about the ICMP "time exceeded" replies its TCP packets trigger
(`TCP_FAIL_CONNECT_ON_ICMP_ERROR` was tried: it reports nothing for them).

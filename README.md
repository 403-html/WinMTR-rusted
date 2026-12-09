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
2. **Then go further.** IPv6, a CLI mode, more export formats, whatever turns
   out useful.

Built test-first, with the rules kept apart from the Windows plumbing. The
details are in [docs/PORTING_PLAN.md](docs/PORTING_PLAN.md) and
[docs/adr/](docs/adr/).

## Download

Grab the zip from the [latest release](https://github.com/403-html/WinMTR-rusted/releases/latest).
Like the original, it has a `WinMTR-64` and a `WinMTR-32` folder (plus `WinMTR-ARM64`),
each with a single `WinMTR.exe`: no installer, nothing else to install. Not sure which
one? Use `WinMTR-64`.

Or build it yourself:

```
cargo run --release -p winmtr -- github.com
```

Command line, same as the original:

```
WinMTR [--interval|-i SEC] [--size|-s BYTES] [--maxLRU|-m N] [--numeric|-n] [--help|-h] host
```

## Versions

WinMTR-rusted has its own version numbers (1.0.0 is the first, at full parity), separate from the
original's v0.92. Changes are in [CHANGELOG.md](CHANGELOG.md).

## License

GPL v2, like WinMTR itself. See [LICENSE](LICENSE), and [NOTICE](NOTICE) for
credits to the original authors.

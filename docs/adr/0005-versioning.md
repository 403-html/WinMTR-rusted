# 5. Versioning and releases

Status: accepted (2026-12-09); first release is 1.0.0, as parity was signed off

## Context
Upstream's last release is WinMTR v0.92. The port is a new program with its own
history, so reusing upstream's numbers (or continuing as 0.93) would suggest it
is an upstream release, which it is not.

## Decision
- WinMTR-rusted uses its own [SemVer](https://semver.org/) line, starting at 1.0.0 (parity reached before the first release).
  The upstream base ("based on WinMTR v0.92") is stated in the About text, the
  release notes and the README, never in the version number.
- 0.x while working toward full parity; 1.0.0 is declared when milestone 1 (1:1 parity)
  is signed off. After that: MAJOR for breaking changes to command line, export
  formats or stored settings; MINOR for features; PATCH for fixes.
- The workspace version in `Cargo.toml` is the single source of truth; it is
  embedded in the window title, status bar, exports and the exe's version resource.
- A release is a tag `vX.Y.Z` on `main` matching that version. Tags with a suffix
  (`v1.0.0-rc.1`) publish as pre-releases. The release workflow refuses a tag that
  does not match `Cargo.toml` or has no `CHANGELOG.md` section.

## Release steps
1. PR: bump `[workspace.package] version`, move `Unreleased` entries in
   `CHANGELOG.md` under the new version, merge to `main`.
2. `git tag vX.Y.Z && git push origin vX.Y.Z` on the merged commit.
3. The Release workflow builds x64, x86 and ARM64, packages a zip shaped like
   upstream's (`WinMTR-64/`, `WinMTR-32/`, `WinMTR-ARM64/`), adds SHA-256 sums and
   publishes the GitHub release with the changelog section as notes.

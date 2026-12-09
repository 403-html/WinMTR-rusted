# 2. License: GPL-2.0-only

Status: accepted (2026-12-09)

## Context
The port is a derivative of WinMTR v0.92, which states "GPL v2" in its README
and license dialog and carries no "or (at your option) any later version" clause.

## Decision
License the port GPL-2.0-only. Keep upstream credits in `NOTICE`. Every source
file carries `SPDX-License-Identifier: GPL-2.0-only`. Third-party dependencies
must be GPL-2.0-compatible (MIT, BSD, Apache-2.0 is *not* compatible with
GPL-2.0-only, so Apache-2.0-only crates are excluded; dual MIT/Apache crates are
used under MIT); enforced with `cargo deny` once dependencies exist.

## Consequences
We cannot move to GPL-3.0 without upstream relicensing.

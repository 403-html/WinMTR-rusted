# 1. Hexagonal architecture with a functional core

Status: accepted (2026-12-09)

## Context
Upstream WinMTR mixes networking, threading, registry access and MFC UI code in
the same classes (`WinMTRNet` holds a pointer to the dialog and reads its
options; the dialog writes the registry directly). That makes the behavior
impossible to test without a live network and a Windows desktop.

## Decision
Split the port into rings with dependencies pointing inward only:
`winmtr-domain` (pure rules) ← `winmtr-app` (use cases, presenter, port traits)
← adapters (ICMP, DNS, registry, Win32 GUI) ← `winmtr` binary (composition root).
Ports are small, role-specific traits owned by the app layer.

## Consequences
- Every upstream rule is unit-tested in the domain crate without I/O.
- Adapters can be swapped (e.g. a CLI front end, IPv6 prober) without touching rules.
- More crates and traits than a straight transliteration; accepted for testability.

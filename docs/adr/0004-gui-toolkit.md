# 4. GUI toolkit

Status: proposed (2026-12-09), awaiting maintainer choice

## Options
- **Native Win32 via `winsafe`** (recommended): real ListView/ComboBox/dialogs,
  identical look and keyboard behavior, small executable. Windows-only.
- `egui`/`eframe`: cross-platform, simple to drive in tests, but not native-looking.
- Slint: declarative, polished, heavier runtime, not native-looking.

## Decision
Pending. The GUI is a passive-view adapter over the presenter, so the choice
does not affect the domain or application layers.

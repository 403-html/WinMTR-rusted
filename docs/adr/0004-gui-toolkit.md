# 4. GUI toolkit

Status: accepted (2026-12-09)

## Options
- **Native Win32 via `winsafe`** (recommended): real ListView/ComboBox/dialogs,
  identical look and keyboard behavior, small executable. Windows-only.
- `egui`/`eframe`: cross-platform, simple to drive in tests, but not native-looking.
- Slint: declarative, polished, heavier runtime, not native-looking.

## Decision
Native Win32 via `winsafe` (chosen by the maintainer). The `winmtr` binary crate
implements the `MainView` port as a passive view; all behavior stays in the presenter.

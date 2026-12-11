// WinMTR-rusted - a Rust port of WinMTR.
// Copyright (C) 2000-2011 the WinMTR authors (see NOTICE).
// Copyright (C) 2026 Tymoteusz Stępień (403-html).
// SPDX-License-Identifier: GPL-2.0-only

//! Pure domain model of WinMTR.
//!
//! This crate is the innermost ring of the hexagonal architecture: it contains
//! only values and rules, performs no I/O and spawns no threads. Every rule is
//! pinned by a test derived from the upstream WinMTR v0.92 source.

pub mod asn;
pub mod cmdline;
pub mod cparse;
pub mod cycles;
pub mod history;
pub mod hop;
pub mod ip_version;
pub mod options;
pub mod outcome;
pub mod properties;
pub mod report;
pub mod session_state;
pub mod table;
pub mod untrusted;
pub mod window_state;

// WinMTR-rusted - a Rust port of WinMTR.
// Copyright (C) 2000-2011 the WinMTR authors (see NOTICE).
// Copyright (C) 2026 the WinMTR-rusted contributors.
// SPDX-License-Identifier: GPL-2.0-only

//! Application layer: orchestrates domain rules through port traits.
//!
//! This crate owns the ports (traits) that adapters implement, and never
//! depends on an adapter (dependency inversion).

pub mod asn_lookup;
pub mod cli_report;
#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
pub mod ports;
pub mod presenter;
pub mod session;
pub mod target;
pub mod view;

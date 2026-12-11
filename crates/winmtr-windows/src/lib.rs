// WinMTR-rusted - a Rust port of WinMTR.
// Copyright (C) 2000-2011 the WinMTR authors (see NOTICE).
// Copyright (C) 2026 Tymoteusz Stępień (403-html).
// SPDX-License-Identifier: GPL-2.0-only

//! Windows adapters implementing the `winmtr-app` ports.
//!
//! Each adapter translates OS concepts into domain values exactly once and
//! contains no business rules.

pub mod files;
pub mod icmp_status;

#[cfg(windows)]
pub mod dns;
#[cfg(windows)]
pub mod icmp;
#[cfg(windows)]
pub mod registry;
#[cfg(windows)]
pub mod resolver;
#[cfg(windows)]
mod sockaddr;
pub mod tcp;

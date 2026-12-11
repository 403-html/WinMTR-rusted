// WinMTR-rusted - a Rust port of WinMTR.
// Copyright (C) 2000-2011 the WinMTR authors (see NOTICE).
// Copyright (C) 2026 Tymoteusz Stępień (403-html).
// SPDX-License-Identifier: GPL-2.0-only

//! Composition root: the only place that wires concrete adapters into the
//! application layer (upstream `WinMTRMain::InitInstance`).

#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(windows)]
mod gui;
#[cfg(windows)]
mod layout;

#[cfg(windows)]
fn main() {
    use winmtr_domain::cmdline::CommandLine;

    let raw: Vec<String> = std::env::args().skip(1).collect();
    let cmd = CommandLine::parse(&raw.join(" "));
    let code = if cmd.help { gui::run_help() } else { gui::run_main(&cmd) };
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {
    eprintln!("WinMTR-rusted runs on Windows only.");
    std::process::exit(1);
}

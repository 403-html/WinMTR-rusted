// SPDX-License-Identifier: GPL-2.0-only
//! Win32 front end built with `winsafe`. Humble objects only: every decision
//! is made by `winmtr_app::presenter::MainPresenter`.

mod about;
mod clipboard;
mod dpi;
mod main_window;
mod options_dialog;
mod properties_dialog;

use std::rc::Rc;
use std::sync::Arc;

use winsafe::{self as w, co, prelude::*};

use winmtr_app::ports::ThreadSleeper;
use winmtr_app::presenter::PresenterDeps;
use winmtr_app::session::SessionDeps;
use winmtr_domain::cmdline::CommandLine;
use winmtr_windows::dns::SystemTxt;
use winmtr_windows::files::FsFiles;
use winmtr_windows::icmp::IcmpProber;
use winmtr_windows::registry::{RegistryStore, UPSTREAM_ROOT};
use winmtr_windows::resolver::SystemResolver;
use winmtr_windows::tcp::TcpProber;

/// Window caption (upstream: "WinMTR v0.92 64 bit by Appnor MSP - www.winmtr.net").
pub const CAPTION: &str = "WinMTR-rusted";

fn fatal(message: &str) -> i32 {
    let _ = w::HWND::NULL.MessageBox(message, "WinMTR", co::MB::ICONERROR);
    1
}

/// Runs the main window until it closes; returns the process exit code.
pub fn run_main(cmd: &CommandLine) -> i32 {
    let _com = match w::CoInitializeEx(co::COINIT::APARTMENTTHREADED | co::COINIT::DISABLE_OLE1DDE) {
        Ok(guard) => guard,
        Err(e) => return fatal(&format!("COM initialization failed: {e}")),
    };
    let prober = match IcmpProber::open() {
        Ok(p) => p,
        Err(e) => return fatal(&format!("Error in ICMP.DLL ! ({e})")),
    };
    let session = SessionDeps {
        prober: Arc::new(prober),
        resolver: Arc::new(SystemResolver),
        sleeper: Arc::new(ThreadSleeper),
        txt: Arc::new(SystemTxt),
        tcp: Arc::new(TcpProber),
    };
    let window = main_window::MainWindow::new(Rc::new(RegistryStore::new(UPSTREAM_ROOT)));
    let deps = PresenterDeps {
        view: Rc::new(window.view()),
        settings: Rc::new(RegistryStore::new(UPSTREAM_ROOT)),
        clipboard: Rc::new(clipboard::Win32Clipboard),
        files: Rc::new(FsFiles),
        session,
    };
    match window.run(deps, cmd.clone()) {
        Ok(code) => code,
        Err(e) => fatal(&e.to_string()),
    }
}

/// Shows the command-line help dialog (upstream `WinMTRHelp`).
pub fn run_help() -> i32 {
    about::show_help_standalone()
}

#[cfg(test)]
mod tests {
    #[test]
    fn caption_is_the_name_alone() {
        assert_eq!(super::CAPTION, "WinMTR-rusted");
    }
}

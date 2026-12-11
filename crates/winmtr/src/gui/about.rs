// SPDX-License-Identifier: GPL-2.0-only
//! "License & Credits" (upstream `IDD_DIALOG_LICENSE`) and command-line help
//! (upstream `IDD_DIALOG_HELP`).

use winsafe::{self as w, co, gui, prelude::*};

use super::dpi;

const IDOK: u16 = 1;

const CREDITS: &str = "WinMTR-rusted (c) 2026 Tymoteusz Stępień (403-html),\n\
licensed under GPL V2.\n\n\
Based on WinMTR v0.92 (c) 2010-2011 Appnor MSP,\n\
started in 2000 by Vasile Laurentiu Stanimir,\n\
maintained by Dragos Manac.\n\n\
Original: https://github.com/WinMTR/WinMTR-Official";

pub const HELP: &str = "Usage: WinMTR [options] target_host_name\n\n\
Options:\n\
     --interval, -i VALUE. Set ping interval.\n\
     --size, -s VALUE. Set ping size.\n\
     --maxLRU, -m VALUE. Set max hosts in LRU list.\n\
     --numeric, -n. Do not resolve names.\n\
     --ipv4, -4. Trace over IPv4 only.\n\
     --ipv6, -6. Trace over IPv6 only.\n\
     --aslookup, -z. Show AS numbers (asks Team Cymru).\n\
     --first-ttl, -f VALUE. Start at this hop (default 1).\n\
     --tcp-port, -P VALUE. Also reach the host over TCP (for hosts that drop pings).\n\
     --help, -h. Print this help.";

fn text_with_ok<P: GuiParent + Clone + 'static>(
    wnd: &P,
    text: &str,
    size: (i32, i32),
    close: impl Fn() + 'static,
) {
    let _ = gui::Label::new(
        wnd,
        gui::LabelOpts { text, position: (16, 14), size: (size.0 - 32, size.1 - 70), ..Default::default() },
    );
    let ok = gui::Button::new(
        wnd,
        gui::ButtonOpts {
            text: "OK",
            position: ((size.0 - 75) / 2, size.1 - 42),
            width: 75,
            height: 23,
            ctrl_id: IDOK,
            control_style: co::BS::DEFPUSHBUTTON,
            ..Default::default()
        },
    );
    ok.on().bn_clicked(move || {
        close();
        Ok(())
    });
}

pub fn show_license(parent: &impl GuiParent) {
    let size = (360, 215);
    let wnd = gui::WindowModal::new(gui::WindowModalOpts {
        title: "License & Credits",
        size,
        ..Default::default()
    });
    dpi::fixed_layout(&wnd, wnd.on(), size);
    let w2 = wnd.clone();
    text_with_ok(&wnd, CREDITS, size, move || w2.close());
    let _ = wnd.show_modal(parent);
}

/// Shown for `-h`/`--help`, before any main window exists.
pub fn show_help_standalone() -> i32 {
    let size = (400, 300);
    let wnd = gui::WindowMain::new(gui::WindowMainOpts {
        title: "WinMTR",
        size,
        style: co::WS::CAPTION | co::WS::SYSMENU | co::WS::VISIBLE | co::WS::CLIPCHILDREN | co::WS::BORDER,
        process_dlg_msgs: true,
        ..Default::default()
    });
    dpi::fixed_layout(&wnd, wnd.on(), size);
    let w2 = wnd.clone();
    let text = format!("WinMTR-rusted v{} is offered under GPL V2\n\n{HELP}", env!("CARGO_PKG_VERSION"));
    text_with_ok(&wnd, &text, size, move || w2.close());
    match wnd.run_main(None) {
        Ok(_) => 0,
        Err(e) => {
            let _ = w::HWND::NULL.MessageBox(&e.to_string(), "WinMTR", co::MB::ICONERROR);
            1
        }
    }
}

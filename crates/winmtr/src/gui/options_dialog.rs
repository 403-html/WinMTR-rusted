// SPDX-License-Identifier: GPL-2.0-only
//! Options dialog (upstream `IDD_DIALOG_OPTIONS`).

use std::cell::RefCell;
use std::rc::Rc;

use winsafe::{co, gui, prelude::*};

use winmtr_app::view::OptionsForm;
use winmtr_domain::ip_version::IpVersion;

use super::{about, dpi};

const IDOK: u16 = 1;
const IDCANCEL: u16 = 2;

fn label(parent: &gui::WindowModal, text: &str, position: (i32, i32)) {
    let _ = gui::Label::new(parent, gui::LabelOpts { text, position, ..Default::default() });
}

fn edit(parent: &gui::WindowModal, text: &str, position: (i32, i32), numeric: bool) -> gui::Edit {
    let mut style = co::ES::AUTOHSCROLL;
    if numeric {
        style |= co::ES::NUMBER;
    }
    gui::Edit::new(
        parent,
        gui::EditOpts { text, position, width: 52, height: 21, control_style: style, ..Default::default() },
    )
}

/// Version lines and the License button (upstream dialog header).
fn header(parent: &gui::WindowModal) -> gui::Button {
    let _ = gui::Label::new(
        parent,
        gui::LabelOpts {
            text: concat!("WinMTR-rusted v", env!("CARGO_PKG_VERSION"), " is offered under GPL V2"),
            position: (60, 22),
            ..Default::default()
        },
    );
    let _ = gui::Label::new(
        parent,
        gui::LabelOpts {
            text: "A Rust port of WinMTR v0.92 by Appnor MSP.",
            position: (60, 50),
            ..Default::default()
        },
    );
    gui::Button::new(
        parent,
        gui::ButtonOpts {
            text: "&License and Credits",
            position: (122, 100),
            width: 140,
            height: 23,
            ..Default::default()
        },
    )
}

fn check(
    parent: &gui::WindowModal,
    text: &str,
    position: (i32, i32),
    width: i32,
    checked: bool,
) -> gui::CheckBox {
    gui::CheckBox::new(
        parent,
        gui::CheckBoxOpts {
            text,
            position,
            size: (width, 22),
            check_state: if checked { co::BST::CHECKED } else { co::BST::UNCHECKED },
            ..Default::default()
        },
    )
}

/// A drop-down list of [`IpVersion::ALL`] with `current` selected.
fn ip_version_combo(parent: &gui::WindowModal, current: IpVersion, position: (i32, i32)) -> gui::ComboBox {
    let names: Vec<String> = IpVersion::ALL.iter().map(ToString::to_string).collect();
    let items: Vec<&str> = names.iter().map(String::as_str).collect();
    let selected = IpVersion::ALL.iter().position(|v| *v == current).unwrap_or(0);
    gui::ComboBox::new(
        parent,
        gui::ComboBoxOpts {
            position,
            width: 120,
            items: &items,
            selected_item: u32::try_from(selected).ok(),
            ..Default::default()
        },
    )
}

fn selected_ip_version(combo: &gui::ComboBox) -> IpVersion {
    combo
        .items()
        .selected_index()
        .and_then(|i| IpVersion::ALL.get(usize::try_from(i).ok()?).copied())
        .unwrap_or_default()
}

/// Shows the dialog; returns the edited fields, or `None` on Cancel.
pub fn show(parent: &impl GuiParent, current: &OptionsForm) -> Option<OptionsForm> {
    let size = (376, 338);
    let wnd = gui::WindowModal::new(gui::WindowModalOpts { title: "Options", size, ..Default::default() });
    dpi::fixed_layout(&wnd, wnd.on(), size);

    let license = header(&wnd);

    label(&wnd, "Interval (sec):", (22, 155));
    let interval = edit(&wnd, &current.interval, (118, 151), false);
    label(&wnd, "Ping size (bytes):", (190, 155));
    let ping_size = edit(&wnd, &current.ping_size, (304, 151), true);
    label(&wnd, "Max. hosts in LRU list:", (22, 183));
    let max_lru = edit(&wnd, &current.max_lru, (170, 179), false);
    let resolve = check(&wnd, "Resolve names", (240, 181), 120, current.resolve_names);
    label(&wnd, "IP version:", (22, 213));
    let ip_version = ip_version_combo(&wnd, current.ip_version, (118, 209));
    label(&wnd, "Start at hop:", (240, 213));
    let first_hop = edit(&wnd, &current.first_hop, (304, 209), true);
    label(&wnd, "TCP port, for hosts that drop pings:", (22, 243));
    let tcp_port = edit(&wnd, &current.tcp_port, (304, 239), true);
    let as_lookup =
        check(&wnd, "Show AS numbers (asks Team Cymru's DNS service)", (22, 269), 330, current.as_lookup);
    let ok = gui::Button::new(
        &wnd,
        gui::ButtonOpts {
            text: "&OK",
            position: (80, 302),
            width: 75,
            height: 23,
            ctrl_id: IDOK,
            control_style: co::BS::DEFPUSHBUTTON,
            ..Default::default()
        },
    );
    let cancel = gui::Button::new(
        &wnd,
        gui::ButtonOpts {
            text: "&Cancel",
            position: (212, 302),
            width: 75,
            height: 23,
            ctrl_id: IDCANCEL,
            ..Default::default()
        },
    );

    let result = Rc::new(RefCell::new(None));

    let w2 = wnd.clone();
    license.on().bn_clicked(move || {
        about::show_license(&w2);
        Ok(())
    });

    let (w2, r2, iv) = (wnd.clone(), result.clone(), interval.clone());
    ok.on().bn_clicked(move || {
        *r2.borrow_mut() = Some(OptionsForm {
            interval: iv.text().unwrap_or_default(),
            ping_size: ping_size.text().unwrap_or_default(),
            max_lru: max_lru.text().unwrap_or_default(),
            resolve_names: resolve.is_checked(),
            ip_version: selected_ip_version(&ip_version),
            as_lookup: as_lookup.is_checked(),
            first_hop: first_hop.text().unwrap_or_default(),
            tcp_port: tcp_port.text().unwrap_or_default(),
        });
        w2.close();
        Ok(())
    });

    let w2 = wnd.clone();
    cancel.on().bn_clicked(move || {
        w2.close();
        Ok(())
    });

    // Upstream focuses the interval field.
    let w2 = wnd.clone();
    wnd.on().wm_init_dialog(move |_| {
        interval.hwnd().SetFocus();
        let _ = &w2;
        Ok(false)
    });

    let _ = wnd.show_modal(parent);
    result.take()
}

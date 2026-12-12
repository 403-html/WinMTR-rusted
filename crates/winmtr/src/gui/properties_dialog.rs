// SPDX-License-Identifier: GPL-2.0-only
//! Host properties dialog (upstream `IDD_DIALOG_PROPERTIES`).

use winsafe::{co, gui, prelude::*};

use winmtr_domain::properties::HostProperties;

use super::dpi;

const IDOK: u16 = 1;

fn field(parent: &gui::WindowModal, caption: &str, value: &str, at: (i32, i32), label_w: i32, edit_w: i32) {
    let _ = gui::Label::new(
        parent,
        gui::LabelOpts { text: caption, position: (at.0, at.1 + 3), ..Default::default() },
    );
    let _ = gui::Edit::new(
        parent,
        gui::EditOpts {
            text: value,
            position: (at.0 + label_w, at.1),
            width: edit_w,
            height: 21,
            control_style: co::ES::RIGHT | co::ES::AUTOHSCROLL | co::ES::READONLY,
            ..Default::default()
        },
    );
}

pub fn show(parent: &impl GuiParent, p: &HostProperties) {
    let size = (310, 320);
    let wnd =
        gui::WindowModal::new(gui::WindowModalOpts { title: "Host properties", size, ..Default::default() });
    dpi::fixed_layout(&wnd, wnd.on(), size);
    field(&wnd, "Name:", &p.name, (20, 20), 60, 210);
    field(&wnd, "IP Address:", &p.ip, (20, 48), 70, 200);
    let _ = gui::Edit::new(
        &wnd,
        gui::EditOpts {
            text: &p.comment,
            position: (20, 80),
            width: 270,
            height: 21,
            control_style: co::ES::AUTOHSCROLL | co::ES::READONLY,
            ..Default::default()
        },
    );
    let _ =
        gui::Label::new(&wnd, gui::LabelOpts { text: "Packets", position: (20, 118), ..Default::default() });
    field(&wnd, "Sent:", &p.sent, (20, 138), 64, 56);
    field(&wnd, "Received:", &p.received, (20, 164), 64, 56);
    field(&wnd, "Loss (%):", &p.loss, (20, 190), 64, 56);
    let _ = gui::Label::new(
        &wnd,
        gui::LabelOpts { text: "Ping time", position: (170, 118), ..Default::default() },
    );
    field(&wnd, "Last:", &p.last, (170, 138), 64, 56);
    field(&wnd, "Best:", &p.best, (170, 158), 64, 56);
    field(&wnd, "Average:", &p.average, (170, 178), 64, 56);
    field(&wnd, "Worst:", &p.worst, (170, 198), 64, 56);
    field(&wnd, "StDev:", &p.stdev, (170, 218), 64, 56);
    field(&wnd, "Jitter avg:", &p.jitter_avg, (170, 238), 64, 56);
    field(&wnd, "Jitter max:", &p.jitter_max, (170, 258), 64, 56);
    let ok = gui::Button::new(
        &wnd,
        gui::ButtonOpts {
            text: "OK",
            position: (117, 288),
            width: 75,
            height: 23,
            ctrl_id: IDOK,
            control_style: co::BS::DEFPUSHBUTTON,
            ..Default::default()
        },
    );
    let w2 = wnd.clone();
    ok.on().bn_clicked(move || {
        w2.close();
        Ok(())
    });
    let _ = wnd.show_modal(parent);
}

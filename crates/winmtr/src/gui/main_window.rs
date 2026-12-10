// SPDX-License-Identifier: GPL-2.0-only
//! Main window (upstream `IDD_WINMTR_DIALOG`): host combo, Start/Options/Exit,
//! copy/export buttons, the 9-column hop list and a status bar.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use winsafe::{self as w, co, gui, prelude::*};

use winmtr_app::presenter::{MainPresenter, PresenterDeps};
use winmtr_app::view::{COLUMNS, ExportKind, MainView, MainViewModel};
use winmtr_domain::cmdline::CommandLine;
use winmtr_domain::properties::HostProperties;

use super::{CAPTION, options_dialog, properties_dialog};

/// Upstream `WINMTR_DIALOG_TIMER`.
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 100;
/// Upstream `OnSizing` minimum.
const MIN_SIZE: (i32, i32) = (600, 250);
/// Dialog-manager ids so Enter starts and Esc exits, as in the upstream dialog.
const IDOK: u16 = 1;
const IDCANCEL: u16 = 2;
const ID_SELECT_ALL: u16 = 100;

/// A modal popup requested by the presenter, shown once the presenter call returns.
enum Popup {
    Message(String),
    Properties(Box<HostProperties>),
}

/// The window's controls. Implements the passive view; holds no logic.
#[derive(Clone)]
pub struct View {
    popups: Rc<RefCell<Vec<Popup>>>,
    wnd: gui::WindowMain,
    host: gui::ComboBox,
    start: gui::Button,
    options: gui::Button,
    exit: gui::Button,
    copy_text: gui::Button,
    copy_html: gui::Button,
    export_text: gui::Button,
    export_html: gui::Button,
    list: gui::ListView,
    status: gui::StatusBar,
}

/// The view plus the presenter that drives it.
#[derive(Clone)]
pub struct MainWindow {
    view: View,
    presenter: Rc<RefCell<Option<MainPresenter>>>,
}

fn button(
    parent: &gui::WindowMain,
    text: &str,
    pos: (i32, i32),
    width: i32,
    id: u16,
    horz: gui::Horz,
) -> gui::Button {
    gui::Button::new(
        parent,
        gui::ButtonOpts {
            text,
            position: pos,
            width,
            height: 23,
            ctrl_id: id,
            resize_behavior: (horz, gui::Vert::None),
            ..Default::default()
        },
    )
}

impl MainWindow {
    pub fn new() -> Self {
        let wnd = gui::WindowMain::new(gui::WindowMainOpts {
            title: CAPTION,
            size: (600, 330),
            style: co::WS::CAPTION
                | co::WS::SYSMENU
                | co::WS::CLIPCHILDREN
                | co::WS::BORDER
                | co::WS::VISIBLE
                | co::WS::MINIMIZEBOX
                | co::WS::MAXIMIZEBOX
                | co::WS::SIZEBOX,
            process_dlg_msgs: true,
            accel_table: w::HACCEL::CreateAcceleratorTable(&[w::ACCEL {
                fVirt: co::ACCELF::VIRTKEY | co::ACCELF::CONTROL,
                key: co::VK::CHAR_A,
                cmd: ID_SELECT_ALL,
            }])
            .ok(),
            ..Default::default()
        });
        let _ =
            gui::Label::new(&wnd, gui::LabelOpts { text: "Host:", position: (14, 22), ..Default::default() });
        let host = gui::ComboBox::new(
            &wnd,
            gui::ComboBoxOpts {
                position: (52, 18),
                width: 246,
                control_style: co::CBS::DROPDOWN | co::CBS::AUTOHSCROLL,
                ..Default::default()
            },
        );
        let start = button(&wnd, "&Start", (305, 18), 75, IDOK, gui::Horz::None);
        let options = button(&wnd, "&Options", (405, 18), 76, 0, gui::Horz::Repos);
        let exit = button(&wnd, "E&xit", (492, 18), 76, IDCANCEL, gui::Horz::Repos);
        let copy_text = button(&wnd, "&Copy Text to clipboard", (14, 56), 140, 0, gui::Horz::None);
        let copy_html = button(&wnd, "Co&py HTML to clipboard", (162, 56), 140, 0, gui::Horz::None);
        let export_text = button(&wnd, "Export &TEXT", (405, 56), 76, 0, gui::Horz::Repos);
        let export_html = button(&wnd, "Export &HTML", (492, 56), 76, 0, gui::Horz::Repos);
        let list = gui::ListView::new(
            &wnd,
            gui::ListViewOpts {
                position: (10, 90),
                size: (564, 180),
                control_style: co::LVS::REPORT
                    | co::LVS::SINGLESEL
                    | co::LVS::NOSORTHEADER
                    | co::LVS::SHOWSELALWAYS,
                columns: &COLUMNS,
                resize_behavior: (gui::Horz::Resize, gui::Vert::Resize),
                ..Default::default()
            },
        );
        let status = gui::StatusBar::new(&wnd, &[gui::SbPart::Proportional(1)]);
        let view = View {
            popups: Rc::new(RefCell::new(Vec::new())),
            wnd,
            host,
            start,
            options,
            exit,
            copy_text,
            copy_html,
            export_text,
            export_html,
            list,
            status,
        };
        Self { view, presenter: Rc::new(RefCell::new(None)) }
    }

    pub fn view(&self) -> View {
        self.view.clone()
    }

    /// Wires events, shows the window and runs the message loop.
    pub fn run(self, deps: PresenterDeps, cmd: CommandLine) -> w::AnyResult<i32> {
        self.events(deps, cmd);
        self.view.wnd.run_main(None)
    }

    /// Runs `f` on the presenter, then shows any popups it queued. While a
    /// modal dialog runs the presenter is free, so the timer keeps refreshing
    /// the table; a re-entrant call (e.g. a tick inside a popup) is skipped.
    fn call(&self, f: impl FnOnce(&mut MainPresenter)) {
        {
            let Ok(mut guard) = self.presenter.try_borrow_mut() else { return };
            let Some(presenter) = guard.as_mut() else { return };
            f(presenter);
        }
        self.view.flush_popups();
    }

    fn events(&self, deps: PresenterDeps, cmd: CommandLine) {
        let v = &self.view;

        let me = self.clone();
        v.wnd.on().wm_create(move |_| {
            me.view.wnd.hwnd().SetTimer(TIMER_ID, TIMER_MS, None)?;
            me.view.host.hwnd().SetFocus();
            *me.presenter.borrow_mut() = Some(MainPresenter::new(deps.clone(), &cmd));
            me.view.flush_popups();
            Ok(0)
        });

        let me = self.clone();
        v.wnd.on().wm_timer(TIMER_ID, move || {
            me.call(MainPresenter::tick);
            Ok(())
        });

        let me = self.clone();
        v.wnd.on().wm_command_acc_menu(ID_SELECT_ALL, move || {
            me.call(|p| p.select_all());
            Ok(())
        });

        v.wnd.on().wm_get_min_max_info(move |m| {
            m.info.ptMinTrackSize = w::POINT::with(MIN_SIZE.0, MIN_SIZE.1);
            Ok(())
        });

        let me = self.clone();
        v.wnd.on().wm_close(move || {
            me.call(MainPresenter::exit);
            Ok(())
        });

        let me = self.clone();
        v.start.on().bn_clicked(move || {
            let host = me.view.host.hwnd().GetWindowText().unwrap_or_default();
            let clear = me.view.clear_history_selected();
            me.call(|p| p.start_stop(&host, clear));
            Ok(())
        });

        let me = self.clone();
        v.host.on().cbn_close_up(move || {
            let clear = me.view.clear_history_selected();
            me.call(|p| p.history_closed(clear));
            Ok(())
        });

        let me = self.clone();
        v.options.on().bn_clicked(move || {
            let mut form = None;
            me.call(|p| form = Some(p.options_form()));
            if let Some(edited) = form.and_then(|f| options_dialog::show(&me.view.wnd, &f)) {
                me.call(|p| p.apply_options(&edited));
            }
            Ok(())
        });

        let me = self.clone();
        v.exit.on().bn_clicked(move || {
            me.call(MainPresenter::exit);
            Ok(())
        });

        for (btn, kind) in [(&v.copy_text, ExportKind::Text), (&v.copy_html, ExportKind::Html)] {
            let me = self.clone();
            btn.on().bn_clicked(move || {
                me.call(|p| p.copy(kind));
                Ok(())
            });
        }

        for (btn, kind) in [(&v.export_text, ExportKind::Text), (&v.export_html, ExportKind::Html)] {
            let me = self.clone();
            btn.on().bn_clicked(move || {
                match me.view.save_path(kind) {
                    Ok(Some(path)) => me.call(|p| p.export_to(kind, &path)),
                    Ok(None) => {}
                    Err(e) => me.view.show_message(&e.to_string()),
                }
                me.view.flush_popups();
                Ok(())
            });
        }

        let me = self.clone();
        v.list.on().nm_dbl_clk(move |item| {
            if let Ok(index) = usize::try_from(item.iItem) {
                me.call(|p| p.row_activated(index));
            }
            Ok(())
        });
    }
}

impl View {
    /// Shows queued popups; called only while the presenter is not borrowed.
    fn flush_popups(&self) {
        loop {
            let next = {
                let mut queue = self.popups.borrow_mut();
                if queue.is_empty() { None } else { Some(queue.remove(0)) }
            };
            match next {
                Some(Popup::Message(text)) => {
                    let _ = self.wnd.hwnd().MessageBox(&text, "WinMTR", co::MB::ICONEXCLAMATION);
                }
                Some(Popup::Properties(props)) => properties_dialog::show(&self.wnd, &props),
                None => break,
            }
        }
    }

    /// Upstream: "Clear History" is the last combo entry.
    fn clear_history_selected(&self) -> bool {
        let items = self.host.items();
        match (items.selected_index(), items.count()) {
            (Some(i), Ok(n)) if n > 0 => i == n - 1,
            _ => false,
        }
    }

    fn set_rows(&self, rows: &[[String; 9]]) {
        let items = self.list.items();
        self.list.set_redraw(false);
        while items.count() as usize > rows.len() {
            if let Some(last) = items.last() {
                let _ = last.delete();
            }
        }
        for (i, row) in rows.iter().enumerate() {
            if let Some(item) = items.iter().nth(i) {
                for (col, text) in (0_u32..).zip(row) {
                    if item.text(col) != *text {
                        let _ = item.set_text(col, text);
                    }
                }
            } else {
                let _ = items.add(row, None, ());
            }
        }
        self.list.set_redraw(true);
    }

    fn save_path(&self, kind: ExportKind) -> w::HrResult<Option<PathBuf>> {
        let dlg = w::CoCreateInstance::<w::IFileSaveDialog>(
            &co::CLSID::FileSaveDialog,
            None::<&w::IUnknown>,
            co::CLSCTX::INPROC_SERVER,
        )?;
        match kind {
            ExportKind::Text => {
                dlg.SetFileTypes(&[("Text Files (*.txt)", "*.txt"), ("All Files (*.*)", "*.*")])?;
                dlg.SetDefaultExtension("txt")?;
            }
            ExportKind::Html => {
                dlg.SetFileTypes(&[
                    ("HTML Files (*.htm, *.html)", "*.htm;*.html"),
                    ("All Files (*.*)", "*.*"),
                ])?;
                dlg.SetDefaultExtension("html")?;
            }
        }
        if !dlg.Show(self.wnd.hwnd())? {
            return Ok(None);
        }
        Ok(Some(PathBuf::from(dlg.GetResult()?.GetDisplayName(co::SIGDN::FILESYSPATH)?)))
    }
}

impl MainView for View {
    fn render(&self, m: &MainViewModel) {
        let _ = self.start.hwnd().SetWindowText(m.start_label);
        self.start.hwnd().EnableWindow(m.start_enabled);
        // EnableWindow returns whether the control was disabled before.
        let was_disabled = self.host.hwnd().EnableWindow(m.host_enabled);
        if m.host_enabled && was_disabled {
            // Upstream puts the focus back on the host box when a trace ends.
            self.host.hwnd().SetFocus();
        }
        self.options.hwnd().EnableWindow(m.options_enabled);
        self.exit.hwnd().EnableWindow(true);
        if let Some(part) = self.status.parts().iter().next() {
            let _ = part.set_text(&m.status);
            // Paint now: the status may announce a blocking step ("Resolving host ...").
            let _ = self.status.hwnd().UpdateWindow();
        }
        self.set_rows(&m.rows);
    }

    fn show_history(&self, entries: &[String]) {
        let text = self.host.hwnd().GetWindowText().unwrap_or_default();
        self.host.items().delete_all();
        let _ = self.host.items().add(entries);
        let _ = self.host.hwnd().SetWindowText(&text);
    }

    fn set_host_text(&self, host: &str) {
        let _ = self.host.hwnd().SetWindowText(host);
    }

    #[allow(unsafe_code)] // CB_SETEDITSEL carries no pointers.
    fn select_host_text(&self) {
        let _ = unsafe {
            self.host.hwnd().SendMessage(w::msg::CbSetEditSel { start_pos: Some(0), end_pos: None })
        };
    }

    fn show_message(&self, message: &str) {
        self.popups.borrow_mut().push(Popup::Message(message.to_owned()));
    }

    fn show_properties(&self, properties: &HostProperties) {
        self.popups.borrow_mut().push(Popup::Properties(Box::new(properties.clone())));
    }

    fn close(&self) {
        let _ = self.wnd.hwnd().DestroyWindow();
    }
}

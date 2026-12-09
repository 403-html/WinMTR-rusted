// SPDX-License-Identifier: GPL-2.0-only
//! Main window (upstream `IDD_WINMTR_DIALOG`): host combo, Start/Options/Exit,
//! copy/export buttons, the 9-column hop list and a status bar.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use winsafe::{self as w, co, gui, prelude::*};

use winmtr_app::presenter::{MainPresenter, PresenterDeps};
use winmtr_app::view::{COLUMNS, ExportKind, MainView, MainViewModel, OptionsForm};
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

/// The window's controls. Implements the passive view; holds no logic.
#[derive(Clone)]
pub struct View {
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

    fn events(&self, deps: PresenterDeps, cmd: CommandLine) {
        let v = &self.view;

        let (p, view) = (self.presenter.clone(), v.clone());
        v.wnd.on().wm_create(move |_| {
            view.wnd.hwnd().SetTimer(TIMER_ID, TIMER_MS, None)?;
            view.host.hwnd().SetFocus();
            *p.borrow_mut() = Some(MainPresenter::new(deps.clone(), &cmd));
            Ok(0)
        });

        // The timer keeps firing while a modal dialog runs; skip ticks while the presenter is busy.
        let p = self.presenter.clone();
        v.wnd.on().wm_timer(TIMER_ID, move || {
            with_presenter(&p, MainPresenter::tick);
            Ok(())
        });

        v.wnd.on().wm_get_min_max_info(move |m| {
            m.info.ptMinTrackSize = w::POINT::with(MIN_SIZE.0, MIN_SIZE.1);
            Ok(())
        });

        let p = self.presenter.clone();
        v.wnd.on().wm_close(move || {
            with_presenter(&p, MainPresenter::exit);
            Ok(())
        });

        let (p, view) = (self.presenter.clone(), v.clone());
        v.start.on().bn_clicked(move || {
            let host = view.host.hwnd().GetWindowText().unwrap_or_default();
            let clear = view.clear_history_selected();
            with_presenter(&p, |pr| pr.start_stop(&host, clear));
            Ok(())
        });

        let (p, view) = (self.presenter.clone(), v.clone());
        v.host.on().cbn_close_up(move || {
            let clear = view.clear_history_selected();
            with_presenter(&p, |pr| pr.history_closed(clear));
            Ok(())
        });

        let p = self.presenter.clone();
        v.options.on().bn_clicked(move || {
            with_presenter(&p, MainPresenter::options_clicked);
            Ok(())
        });

        let p = self.presenter.clone();
        v.exit.on().bn_clicked(move || {
            with_presenter(&p, MainPresenter::exit);
            Ok(())
        });

        for (btn, kind, export) in [
            (&v.copy_text, ExportKind::Text, false),
            (&v.copy_html, ExportKind::Html, false),
            (&v.export_text, ExportKind::Text, true),
            (&v.export_html, ExportKind::Html, true),
        ] {
            let p = self.presenter.clone();
            btn.on().bn_clicked(move || {
                with_presenter(&p, |pr| if export { pr.export(kind) } else { pr.copy(kind) });
                Ok(())
            });
        }

        let p = self.presenter.clone();
        v.list.on().nm_dbl_clk(move |item| {
            if let Ok(index) = usize::try_from(item.iItem) {
                with_presenter(&p, |pr| pr.row_activated(index));
            }
            Ok(())
        });
    }
}

/// Runs `f` unless the presenter is already handling a call further up the stack.
fn with_presenter(p: &Rc<RefCell<Option<MainPresenter>>>, f: impl FnOnce(&mut MainPresenter)) {
    if let Ok(mut guard) = p.try_borrow_mut()
        && let Some(presenter) = guard.as_mut()
    {
        f(presenter);
    }
}

impl View {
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
        self.host.hwnd().EnableWindow(m.host_enabled);
        self.options.hwnd().EnableWindow(m.options_enabled);
        self.exit.hwnd().EnableWindow(true);
        if let Some(part) = self.status.parts().iter().next() {
            let _ = part.set_text(&m.status);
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

    fn show_message(&self, message: &str) {
        let _ = self.wnd.hwnd().MessageBox(message, "WinMTR", co::MB::ICONEXCLAMATION);
    }

    fn show_properties(&self, properties: &HostProperties) {
        properties_dialog::show(&self.wnd, properties);
    }

    fn edit_options(&self, current: &OptionsForm) -> Option<OptionsForm> {
        options_dialog::show(&self.wnd, current)
    }

    fn ask_export_path(&self, kind: ExportKind) -> Option<PathBuf> {
        match self.save_path(kind) {
            Ok(path) => path,
            Err(e) => {
                self.show_message(&e.to_string());
                None
            }
        }
    }

    fn close(&self) {
        let _ = self.wnd.hwnd().DestroyWindow();
    }
}

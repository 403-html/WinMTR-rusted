// SPDX-License-Identifier: GPL-2.0-only
//! Main window (upstream `IDD_WINMTR_DIALOG`): host combo, Start/Options/Exit,
//! copy/export buttons, the 9-column hop list and a status bar.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use winsafe::{self as w, co, gui, prelude::*};

use winmtr_app::ports::WindowStateStore;
use winmtr_app::presenter::{MainPresenter, PresenterDeps};
use winmtr_app::view::{COLUMNS, ExportKind, MainView, MainViewModel};
use winmtr_domain::cmdline::CommandLine;
use winmtr_domain::properties::HostProperties;
use winmtr_domain::window_state::WindowState;

use super::dpi::{self, Fonts};
use super::{CAPTION, options_dialog, properties_dialog};
use crate::layout::{self, BASE_DPI, MAIN_CLIENT, MAIN_MIN_SIZE, MainCtrl as C, Rect};

/// Upstream `WINMTR_DIALOG_TIMER`.
const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 100;
/// Dialog-manager ids so Enter starts and Esc exits, as in the upstream dialog.
const IDOK: u16 = 1;
const IDCANCEL: u16 = 2;
const ID_SELECT_ALL: u16 = 100;

/// Left, top (physical) and client width, height (logical) of a window.
type NormalPlacement = (i32, i32, i32, i32);

/// A modal popup requested by the presenter, shown once the presenter call returns.
enum Popup {
    Message(String),
    Properties(Box<HostProperties>),
}

/// The window's controls. Implements the passive view; holds no logic.
#[derive(Clone)]
pub struct View {
    popups: Rc<RefCell<Vec<Popup>>>,
    /// DPI the controls are currently laid out for.
    dpi: Rc<Cell<u32>>,
    windows: Rc<dyn WindowStateStore>,
    /// The state stored by the last run, until the window is created.
    saved: Rc<Cell<Option<WindowState>>>,
    /// Position and logical client size the last time the window was neither
    /// maximized nor minimized: what is saved, and restored next time.
    normal: Rc<Cell<Option<NormalPlacement>>>,
    fonts: Fonts,
    wnd: gui::WindowMain,
    host_label: gui::Label,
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

/// The design rectangle of `ctrl` (96 DPI); [`View::relayout`] places it.
fn design(ctrl: C) -> Rect {
    layout::MAIN_SLOTS[ctrl as usize].rect
}

fn button(parent: &gui::WindowMain, text: &str, ctrl: C, id: u16) -> gui::Button {
    let r = design(ctrl);
    gui::Button::new(
        parent,
        gui::ButtonOpts {
            text,
            position: (r.x, r.y),
            width: r.w,
            height: r.h,
            ctrl_id: id,
            ..Default::default()
        },
    )
}

impl MainWindow {
    pub fn new(windows: Rc<dyn WindowStateStore>) -> Self {
        let wnd = gui::WindowMain::new(gui::WindowMainOpts {
            title: CAPTION,
            size: MAIN_CLIENT,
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
        let r = design(C::HostLabel);
        let host_label = gui::Label::new(
            &wnd,
            gui::LabelOpts { text: "Host:", position: (r.x, r.y), size: (r.w, r.h), ..Default::default() },
        );
        let r = design(C::Host);
        let host = gui::ComboBox::new(
            &wnd,
            gui::ComboBoxOpts {
                position: (r.x, r.y),
                width: r.w,
                control_style: co::CBS::DROPDOWN | co::CBS::AUTOHSCROLL,
                ..Default::default()
            },
        );
        let start = button(&wnd, "&Start", C::Start, IDOK);
        let options = button(&wnd, "&Options", C::Options, 0);
        let exit = button(&wnd, "E&xit", C::Exit, IDCANCEL);
        let copy_text = button(&wnd, "&Copy Text to clipboard", C::CopyText, 0);
        let copy_html = button(&wnd, "Co&py HTML to clipboard", C::CopyHtml, 0);
        let export_text = button(&wnd, "Export &TEXT", C::ExportText, 0);
        let export_html = button(&wnd, "Export &HTML", C::ExportHtml, 0);
        let r = design(C::List);
        let list = gui::ListView::new(
            &wnd,
            gui::ListViewOpts {
                position: (r.x, r.y),
                size: (r.w, r.h),
                control_style: co::LVS::REPORT
                    | co::LVS::SINGLESEL
                    | co::LVS::NOSORTHEADER
                    | co::LVS::SHOWSELALWAYS,
                columns: &COLUMNS,
                ..Default::default()
            },
        );
        let status = gui::StatusBar::new(&wnd, &[gui::SbPart::Proportional(1)]);
        let view = View {
            popups: Rc::new(RefCell::new(Vec::new())),
            dpi: Rc::new(Cell::new(BASE_DPI)),
            windows,
            saved: Rc::new(Cell::new(None)),
            normal: Rc::new(Cell::new(None)),
            fonts: Fonts::default(),
            wnd,
            host_label,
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
        let saved = self.view.windows.load_window().filter(|s| dpi::on_a_monitor(s.left, s.top));
        let show = saved.filter(|s| s.maximized).map(|_| co::SW::SHOWMAXIMIZED);
        self.view.saved.set(saved);
        self.view.wnd.run_main(show)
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

    /// Layout, DPI and minimum size, and tracking the size to save.
    fn sizing_events(&self) {
        let v = &self.view;

        let me = self.clone();
        v.wnd.on().wm_size(move |_| {
            me.view.relayout();
            me.view.track_normal();
            Ok(())
        });

        let me = self.clone();
        v.wnd.on().wm_move(move |_| {
            me.view.track_normal();
            Ok(())
        });

        // Moved to a monitor with another scaling: re-size everything for it.
        let me = self.clone();
        v.wnd.on().wm(co::WM::DPICHANGED, move |p| {
            me.view.set_dpi(dpi::new_dpi(p));
            dpi::accept_suggested_rect(me.view.wnd.hwnd(), p);
            me.view.relayout();
            Ok(0)
        });

        let me = self.clone();
        v.wnd.on().wm_get_min_max_info(move |m| {
            let dpi = dpi::window_dpi(me.view.wnd.hwnd());
            m.info.ptMinTrackSize =
                w::POINT::with(layout::scale(MAIN_MIN_SIZE.0, dpi), layout::scale(MAIN_MIN_SIZE.1, dpi));
            Ok(())
        });
    }

    fn events(&self, deps: PresenterDeps, cmd: CommandLine) {
        let v = &self.view;

        let me = self.clone();
        v.wnd.on().wm_create(move |_| {
            let dpi = dpi::window_dpi(me.view.wnd.hwnd());
            me.view.set_dpi(dpi);
            match me.view.saved.take() {
                Some(state) => me.view.restore(&state),
                None => dpi::fit_window(me.view.wnd.hwnd(), MAIN_CLIENT, dpi),
            }
            me.view.relayout();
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

        self.sizing_events();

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
    /// Switches fonts and column widths to `dpi`; the next
    /// [`relayout`](Self::relayout) places the controls for it.
    fn set_dpi(&self, dpi: u32) {
        let old = self.dpi.replace(dpi);
        self.fonts.apply(self.wnd.hwnd(), dpi);
        if old != dpi {
            for col in
                (0..COLUMNS.len()).filter_map(|i| u32::try_from(i).ok()).map(|i| self.list.cols().get(i))
            {
                if let Some(width) = col.width().ok().and_then(|w| i32::try_from(w).ok()) {
                    let _ = col.set_width(layout::rescale(width, old, dpi));
                }
            }
        }
        // The status bar takes its height from its font, on WM_SIZE.
        #[allow(unsafe_code)] // WM_SIZE carries no pointers.
        unsafe {
            self.status.hwnd().SendMessage(w::msg::WmSize {
                request: co::SIZE_R::RESTORED,
                client_area: w::SIZE::default(),
            });
        }
    }

    /// Opens where the last run closed: moves first, so a move to a monitor
    /// with another scaling re-scales everything, then sizes for its DPI.
    fn restore(&self, state: &WindowState) {
        let hwnd = self.wnd.hwnd();
        let _ = hwnd.SetWindowPos(
            w::HwndPlace::None,
            w::POINT::with(state.left, state.top),
            w::SIZE::default(),
            co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOSIZE,
        );
        let dpi = self.dpi.get();
        dpi::resize_client(hwnd, (state.width, state.height), dpi);
        for (i, width) in (0_u32..).zip(state.columns) {
            let _ = self.list.cols().get(i).set_width(layout::scale(width, dpi));
        }
    }

    /// Remembers the window's position and size while it is neither maximized
    /// nor minimized.
    fn track_normal(&self) {
        let hwnd = self.wnd.hwnd();
        if hwnd.IsZoomed() || hwnd.IsIconic() {
            return;
        }
        let (Ok(outer), Ok(client)) = (hwnd.GetWindowRect(), hwnd.GetClientRect()) else { return };
        let dpi = self.dpi.get();
        let logical = |v| layout::rescale(v, dpi, BASE_DPI);
        self.normal.set(Some((outer.left, outer.top, logical(client.right), logical(client.bottom))));
    }

    /// Saves where the window is, for the next run.
    fn save_window_state(&self) {
        let Some((left, top, width, height)) = self.normal.get() else { return };
        let dpi = self.dpi.get();
        let mut columns = [0; COLUMNS.len()];
        for (i, slot) in (0_u32..).zip(&mut columns) {
            let width = self.list.cols().get(i).width().ok().and_then(|w| i32::try_from(w).ok());
            *slot = layout::rescale(width.unwrap_or_default(), dpi, BASE_DPI);
        }
        let maximized = self.wnd.hwnd().IsZoomed();
        let _ = self.windows.save_window(&WindowState { left, top, width, height, maximized, columns });
    }

    /// Places every control for the current client area and DPI.
    fn relayout(&self) {
        let Ok(rc) = self.wnd.hwnd().GetClientRect() else { return };
        if rc.right == 0 && rc.bottom == 0 {
            return; // minimized
        }
        let rects = layout::main_layout((rc.right, rc.bottom), self.dpi.get());
        let ctrls: [&w::HWND; 10] = [
            self.host_label.hwnd(),
            self.host.hwnd(),
            self.start.hwnd(),
            self.options.hwnd(),
            self.exit.hwnd(),
            self.copy_text.hwnd(),
            self.copy_html.hwnd(),
            self.export_text.hwnd(),
            self.export_html.hwnd(),
            self.list.hwnd(),
        ];
        for (hwnd, mut rect) in ctrls.into_iter().zip(rects) {
            if rect.h == 0 {
                // The combo box's height follows its font.
                rect.h = hwnd.GetWindowRect().map_or(0, |r| r.bottom - r.top);
            }
            dpi::set_rect(hwnd, rect);
        }
    }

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
        self.save_window_state();
        let _ = self.wnd.hwnd().DestroyWindow();
    }
}

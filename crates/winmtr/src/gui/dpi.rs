// SPDX-License-Identifier: GPL-2.0-only
//! Per-monitor DPI support: the fonts and window sizes for the DPI of the
//! monitor a window is on, and `WM_DPICHANGED` when it moves to another one.
//! The geometry itself lives in [`crate::layout`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use winsafe::{self as w, co, guard::DeleteObjectGuard, msg, prelude::*};

use crate::layout::{self, BASE_DPI, Rect};

/// DPI of the monitor `hwnd` is on.
pub fn window_dpi(hwnd: &w::HWND) -> u32 {
    match hwnd.GetDpiForWindow() {
        0 => BASE_DPI,
        dpi => dpi,
    }
}

/// DPI the system metrics (and so the system UI font) are reported in.
fn system_dpi() -> u32 {
    w::HWND::NULL
        .GetDC()
        .ok()
        .and_then(|dc| u32::try_from(dc.GetDeviceCaps(co::GDC::LOGPIXELSY)).ok())
        .filter(|&dpi| dpi > 0)
        .unwrap_or(BASE_DPI)
}

/// The UI font (the one `winsafe` uses) sized for `dpi`.
fn ui_font(dpi: u32) -> Option<DeleteObjectGuard<w::HFONT>> {
    let mut ncm = w::NONCLIENTMETRICS::default();
    let size = u32::try_from(size_of::<w::NONCLIENTMETRICS>()).ok()?;
    // SAFETY: NONCLIENTMETRICS is the buffer SPI_GETNONCLIENTMETRICS fills.
    #[allow(unsafe_code)]
    unsafe { w::SystemParametersInfo(co::SPI::GETNONCLIENTMETRICS, size, &mut ncm, co::SPIF::NoValue) }
        .ok()?;
    let mut lf = ncm.lfMenuFont;
    lf.lfHeight = layout::rescale(lf.lfHeight, system_dpi(), dpi);
    w::HFONT::CreateFontIndirect(&lf).ok()
}

/// The direct children of `parent` (not the edit inside a combo box, nor the
/// header inside a list view: those follow their own parent).
fn children(parent: &w::HWND) -> Vec<w::HWND> {
    let mut all = Vec::new();
    parent.EnumChildWindows(|child| {
        if child.GetParent().is_ok_and(|p| p == *parent) {
            all.push(child);
        }
        true
    });
    all
}

/// Where `child` is, relative to its parent's client area.
fn child_rect(parent: &w::HWND, child: &w::HWND) -> Option<Rect> {
    let rc = parent.ScreenToClientRc(child.GetWindowRect().ok()?).ok()?;
    Some(Rect::new(rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top))
}

/// Moves and sizes `hwnd` to `rect` (parent client or screen coordinates).
pub fn set_rect(hwnd: &w::HWND, rect: Rect) {
    let _ = hwnd.SetWindowPos(
        w::HwndPlace::None,
        w::POINT::with(rect.x, rect.y),
        w::SIZE::with(rect.w, rect.h),
        co::SWP::NOZORDER | co::SWP::NOACTIVATE,
    );
}

/// The font a window's controls use, kept alive while they use it.
#[derive(Clone, Default)]
pub struct Fonts(Rc<RefCell<Option<DeleteObjectGuard<w::HFONT>>>>);

impl Fonts {
    /// Gives every control of `parent` the UI font sized for `dpi`.
    pub fn apply(&self, parent: &w::HWND, dpi: u32) {
        let Some(font) = ui_font(dpi) else { return };
        for child in children(parent) {
            // SAFETY: WM_SETFONT takes a font handle, which `self` keeps alive.
            #[allow(unsafe_code)]
            unsafe {
                child.SendMessage(msg::WmSetFont { hfont: font.raw_copy(), redraw: true });
            }
        }
        for child in children(parent) {
            widen_label_to_fit(&child, &font);
        }
        // Dropping the old font only now: the controls no longer use it.
        *self.0.borrow_mut() = Some(font);
    }
}

/// Widens a one-line label whose text no longer fits in the new font. Glyph
/// widths do not scale exactly with the DPI, and a static control wraps
/// whole words away when its text is a few pixels too wide.
fn widen_label_to_fit(hwnd: &w::HWND, font: &w::HFONT) {
    if !hwnd.GetClassName().is_ok_and(|c| c.eq_ignore_ascii_case("Static")) {
        return;
    }
    let Ok(text) = hwnd.GetWindowText() else { return };
    if text.is_empty() || text.contains('\n') {
        return; // multi-line text is given an explicit size
    }
    let Ok(dc) = hwnd.GetDC() else { return };
    let Ok(_font) = dc.SelectObject(font) else { return };
    let Ok(extent) = dc.GetTextExtentPoint32(&text.replace('&', "")) else { return };
    let Ok(rc) = hwnd.GetWindowRect() else { return };
    let (width, height) = (rc.right - rc.left, rc.bottom - rc.top);
    if extent.cx > width {
        let _ = hwnd.SetWindowPos(
            w::HwndPlace::None,
            w::POINT::default(),
            w::SIZE::with(extent.cx, height.max(extent.cy)),
            co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOMOVE,
        );
    }
}

/// Resizes `hwnd` to a `logical_client` area at `dpi`, keeping it centred
/// where it is.
pub fn fit_window(hwnd: &w::HWND, logical_client: (i32, i32), dpi: u32) {
    let Some((ow, oh)) = outer_size(hwnd, logical_client, dpi) else { return };
    let Ok(now) = hwnd.GetWindowRect() else { return };
    let now = Rect::new(now.left, now.top, now.right - now.left, now.bottom - now.top);
    set_rect(hwnd, now.resized_around_center(ow, oh));
}

/// Resizes `hwnd` to a `logical_client` area at `dpi`, keeping its top-left corner.
pub fn resize_client(hwnd: &w::HWND, logical_client: (i32, i32), dpi: u32) {
    let Some((ow, oh)) = outer_size(hwnd, logical_client, dpi) else { return };
    let _ = hwnd.SetWindowPos(
        w::HwndPlace::None,
        w::POINT::default(),
        w::SIZE::with(ow, oh),
        co::SWP::NOZORDER | co::SWP::NOACTIVATE | co::SWP::NOMOVE,
    );
}

/// The outer size of `hwnd` for a `logical_client` area at `dpi`.
fn outer_size(hwnd: &w::HWND, logical_client: (i32, i32), dpi: u32) -> Option<(i32, i32)> {
    let (cw, ch) = (layout::scale(logical_client.0, dpi), layout::scale(logical_client.1, dpi));
    let outer = w::AdjustWindowRectExForDpi(
        w::RECT { left: 0, top: 0, right: cw, bottom: ch },
        hwnd.style(),
        false,
        hwnd.style_ex(),
        dpi,
    )
    .ok()?;
    Some((outer.right - outer.left, outer.bottom - outer.top))
}

/// Whether the title bar of a window at `left`, `top` would be on a monitor.
pub fn on_a_monitor(left: i32, top: i32) -> bool {
    let probe = w::RECT { left, top, right: left + 120, bottom: top + 24 };
    w::HMONITOR::MonitorFromRect(probe, co::MONITOR::DEFAULTTONULL) != w::HMONITOR::NULL
}

/// The new DPI a `WM_DPICHANGED` announces.
pub fn new_dpi(p: msg::Wm) -> u32 {
    match u32::from(w::LOWORD(u32::try_from(p.wparam & 0xffff_ffff).unwrap_or_default())) {
        0 => BASE_DPI,
        dpi => dpi,
    }
}

/// Moves the window to the rectangle a `WM_DPICHANGED` suggests, which keeps
/// it under the mouse while it is dragged across monitors.
pub fn accept_suggested_rect(hwnd: &w::HWND, p: msg::Wm) {
    if p.lparam != 0 {
        // SAFETY: for WM_DPICHANGED, lParam points to a RECT.
        #[allow(unsafe_code)]
        let rc = unsafe { *(p.lparam as *const w::RECT) };
        set_rect(hwnd, Rect::new(rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top));
    }
}

/// Makes a fixed-layout window (its controls placed in logical units, its
/// client area `logical_client`) follow the DPI of its monitor: scaled when
/// created, and rescaled when moved to a monitor with another DPI.
pub fn fixed_layout(
    wnd: &(impl GuiParent + 'static),
    events: &impl GuiEventsParent,
    logical_client: (i32, i32),
) {
    let fonts = Fonts::default();
    let current = Rc::new(Cell::new(BASE_DPI));

    let (w2, f2, c2) = (wnd.clone(), fonts.clone(), current.clone());
    events.wm_create(move |_| {
        let hwnd = w2.hwnd();
        let dpi = window_dpi(hwnd);
        rescale_children(hwnd, BASE_DPI, dpi);
        f2.apply(hwnd, dpi);
        fit_window(hwnd, logical_client, dpi);
        c2.set(dpi);
        Ok(0)
    });

    let w2 = wnd.clone();
    events.wm(co::WM::DPICHANGED, move |p| {
        let hwnd = w2.hwnd();
        let dpi = new_dpi(p);
        rescale_children(hwnd, current.replace(dpi), dpi);
        fonts.apply(hwnd, dpi);
        accept_suggested_rect(hwnd, p);
        Ok(0)
    });
}

fn rescale_children(parent: &w::HWND, from_dpi: u32, to_dpi: u32) {
    if from_dpi == to_dpi {
        return;
    }
    for child in children(parent) {
        if let Some(rect) = child_rect(parent, &child) {
            set_rect(&child, rect.rescale(from_dpi, to_dpi));
        }
    }
}

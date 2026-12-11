// SPDX-License-Identifier: GPL-2.0-only
//! DPI-aware geometry, free of any Win32 call so it can be unit tested.
//!
//! Every size in the GUI is designed in logical units (96 DPI, 100 % scaling)
//! and converted here to physical pixels for the DPI of the monitor the
//! window is on. The process is per-monitor DPI aware (see `app.manifest`),
//! so Windows does not stretch the window's contents: without this the
//! controls keep their 100 % pixel sizes on a 200 % monitor while the title
//! bar, list header and status bar grow, squeezing the window.

/// DPI at 100 % scaling: the unit all layout constants are written in.
pub const BASE_DPI: u32 = 96;

/// Converts `value` from one DPI to another, rounding to the nearest pixel.
pub fn rescale(value: i32, from_dpi: u32, to_dpi: u32) -> i32 {
    if from_dpi == 0 || from_dpi == to_dpi {
        return value;
    }
    let (num, den) = (i64::from(value) * i64::from(to_dpi), i64::from(from_dpi));
    let half = den / 2;
    let rounded = if num >= 0 { (num + half) / den } else { (num - half) / den };
    i32::try_from(rounded).unwrap_or(if num >= 0 { i32::MAX } else { i32::MIN })
}

/// Converts a logical (96 DPI) value to physical pixels at `dpi`.
pub fn scale(value: i32, dpi: u32) -> i32 {
    rescale(value, BASE_DPI, dpi)
}

/// A rectangle: position relative to the parent's client area, plus size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// The same rectangle at another DPI.
    pub fn rescale(self, from_dpi: u32, to_dpi: u32) -> Self {
        let r = |v| rescale(v, from_dpi, to_dpi);
        Self::new(r(self.x), r(self.y), r(self.w), r(self.h))
    }

    /// A `w` x `h` rectangle sharing this one's centre.
    pub fn resized_around_center(self, w: i32, h: i32) -> Self {
        Self::new(self.x + (self.w - w) / 2, self.y + (self.h - h) / 2, w, h)
    }
}

/// How a control follows the right edge of a growing window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Horz {
    /// Keeps its distance from the left edge.
    Left,
    /// Keeps its distance from the right edge.
    Right,
    /// Keeps both distances, so its width follows the window.
    Stretch,
}

/// How a control follows the bottom edge of a growing window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vert {
    /// Keeps its distance from the top edge.
    Top,
    /// Keeps both distances, so its height follows the window.
    Stretch,
}

/// One control of the main window: its logical design rectangle and anchors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub rect: Rect,
    pub horz: Horz,
    pub vert: Vert,
}

const fn slot(x: i32, y: i32, w: i32, h: i32, horz: Horz, vert: Vert) -> Slot {
    Slot { rect: Rect::new(x, y, w, h), horz, vert }
}

/// Logical client area of the main window the design below was drawn for.
pub const MAIN_CLIENT: (i32, i32) = (600, 330);
/// Smallest main window (outer size, logical; upstream `OnSizing`).
pub const MAIN_MIN_SIZE: (i32, i32) = (600, 250);

/// The main window's controls, in [`MAIN_SLOTS`] order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainCtrl {
    HostLabel,
    Host,
    Start,
    Options,
    Exit,
    CopyText,
    CopyHtml,
    ExportText,
    ExportHtml,
    List,
}

/// The main window design (upstream `IDD_WINMTR_DIALOG`), at 96 DPI.
/// The host combo has no height: the control sizes itself to its font.
pub const MAIN_SLOTS: [Slot; 10] = [
    slot(14, 22, 36, 16, Horz::Left, Vert::Top),          // "Host:"
    slot(52, 18, 246, 0, Horz::Left, Vert::Top),          // host combo
    slot(305, 18, 75, 23, Horz::Left, Vert::Top),         // Start
    slot(405, 18, 76, 23, Horz::Right, Vert::Top),        // Options
    slot(492, 18, 76, 23, Horz::Right, Vert::Top),        // Exit
    slot(14, 56, 140, 23, Horz::Left, Vert::Top),         // Copy Text
    slot(162, 56, 140, 23, Horz::Left, Vert::Top),        // Copy HTML
    slot(405, 56, 76, 23, Horz::Right, Vert::Top),        // Export TEXT
    slot(492, 56, 76, 23, Horz::Right, Vert::Top),        // Export HTML
    slot(10, 90, 564, 180, Horz::Stretch, Vert::Stretch), // hop list
];

/// Where `slot` goes in a client area of `client` physical pixels at `dpi`.
pub fn place(slot: Slot, design_client: (i32, i32), client: (i32, i32), dpi: u32) -> Rect {
    let px = |logical| scale(logical, dpi);
    let design = slot.rect;
    let right_gap = px(design_client.0 - design.x - design.w);
    let bottom_gap = px(design_client.1 - design.y - design.h);
    let (left, width) = match slot.horz {
        Horz::Left => (px(design.x), px(design.w)),
        Horz::Right => (client.0 - right_gap - px(design.w), px(design.w)),
        Horz::Stretch => (px(design.x), (client.0 - right_gap - px(design.x)).max(0)),
    };
    let (top, height) = match slot.vert {
        Vert::Top => (px(design.y), px(design.h)),
        Vert::Stretch => (px(design.y), (client.1 - bottom_gap - px(design.y)).max(0)),
    };
    Rect::new(left, top, width, height)
}

/// Every main window control placed for a `client` area at `dpi`.
pub fn main_layout(client: (i32, i32), dpi: u32) -> [Rect; 10] {
    MAIN_SLOTS.map(|slot| place(slot, MAIN_CLIENT, client, dpi))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn idx(c: MainCtrl) -> usize {
        c as usize
    }

    #[test]
    fn rescale_rounds_to_nearest_pixel() {
        assert_eq!(scale(23, 96), 23);
        assert_eq!(scale(23, 120), 29); // 28.75
        assert_eq!(scale(23, 144), 35); // 34.5
        assert_eq!(scale(23, 192), 46);
        assert_eq!(rescale(46, 192, 96), 23);
        assert_eq!(rescale(-15, 96, 144), -23); // -22.5
        assert_eq!(rescale(7, 0, 144), 7);
    }

    #[test]
    fn design_size_at_100_percent_is_the_design() {
        let rects = main_layout(MAIN_CLIENT, 96);
        for (slot, rect) in MAIN_SLOTS.iter().zip(rects) {
            assert_eq!(rect, slot.rect);
        }
    }

    #[test]
    fn everything_doubles_at_200_percent() {
        // The squeezed-window bug: at 200 % the controls must be twice as big.
        let rects = main_layout((MAIN_CLIENT.0 * 2, MAIN_CLIENT.1 * 2), 192);
        for (slot, rect) in MAIN_SLOTS.iter().zip(rects) {
            assert_eq!(rect, slot.rect.rescale(96, 192));
        }
    }

    #[test]
    fn right_anchored_buttons_follow_the_right_edge() {
        let wide = main_layout((MAIN_CLIENT.0 + 200, MAIN_CLIENT.1), 96);
        assert_eq!(wide[idx(MainCtrl::Exit)].x, 492 + 200);
        assert_eq!(wide[idx(MainCtrl::ExportHtml)].x, 492 + 200);
        assert_eq!(wide[idx(MainCtrl::Start)].x, 305);
        assert_eq!(wide[idx(MainCtrl::Exit)].w, 76);
    }

    #[test]
    fn right_margin_scales_with_dpi() {
        let client = (1500, 800);
        let exit = main_layout(client, 144)[idx(MainCtrl::Exit)];
        assert_eq!(client.0 - (exit.x + exit.w), scale(600 - 568, 144));
        assert_eq!(exit.h, scale(23, 144));
    }

    #[test]
    fn list_fills_the_window_and_never_goes_negative() {
        let list = main_layout((1000, 700), 96)[idx(MainCtrl::List)];
        assert_eq!(list, Rect::new(10, 90, 1000 - 26 - 10, 700 - 60 - 90));
        let tiny = main_layout((5, 5), 192)[idx(MainCtrl::List)];
        assert_eq!((tiny.w, tiny.h), (0, 0));
    }

    #[test]
    fn rect_rescale_and_recentre() {
        assert_eq!(Rect::new(10, 20, 30, 40).rescale(96, 144), Rect::new(15, 30, 45, 60));
        assert_eq!(Rect::new(100, 100, 200, 100).resized_around_center(400, 200), Rect::new(0, 50, 400, 200));
    }
}

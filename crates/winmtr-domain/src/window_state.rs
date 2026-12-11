// SPDX-License-Identifier: GPL-2.0-only
//! Where the main window was and how it was sized, so the next run opens the
//! same way (not upstream: WinMTR always opens at its default size).
//!
//! Sizes are logical (96 DPI) so they mean the same on monitors with different
//! scaling; the position is in physical screen pixels, which is what tells the
//! monitor apart.

/// Number of hop list columns whose widths are kept.
pub const COLUMN_COUNT: usize = 9;

/// Smallest and largest client size accepted, logical pixels.
const MIN_CLIENT: (i32, i32) = (200, 100);
const MAX_CLIENT: i32 = 16_384;
/// Largest column width accepted, logical pixels (0 hides a column).
const MAX_COLUMN: i32 = 4_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowState {
    /// Top-left corner of the window, physical screen pixels.
    pub left: i32,
    pub top: i32,
    /// Client area, logical pixels.
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
    /// Hop list column widths, logical pixels.
    pub columns: [i32; COLUMN_COUNT],
}

impl WindowState {
    /// Validates stored values; `None` (open at the defaults) when any of
    /// them is missing or out of range, e.g. after manual registry edits.
    pub fn from_stored(
        left: Option<i32>,
        top: Option<i32>,
        width: Option<i32>,
        height: Option<i32>,
        maximized: Option<bool>,
        columns: Option<&str>,
    ) -> Option<Self> {
        let (width, height) = (width?, height?);
        if !(MIN_CLIENT.0..=MAX_CLIENT).contains(&width) || !(MIN_CLIENT.1..=MAX_CLIENT).contains(&height) {
            return None;
        }
        Some(Self {
            left: left?,
            top: top?,
            width,
            height,
            maximized: maximized.unwrap_or(false),
            columns: parse_columns(columns?)?,
        })
    }

    /// Column widths as stored: comma-separated.
    pub fn columns_text(&self) -> String {
        self.columns.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
    }
}

fn parse_columns(text: &str) -> Option<[i32; COLUMN_COUNT]> {
    let mut columns = [0; COLUMN_COUNT];
    let mut parts = text.split(',');
    for slot in &mut columns {
        let width: i32 = parts.next()?.trim().parse().ok()?;
        if !(0..=MAX_COLUMN).contains(&width) {
            return None;
        }
        *slot = width;
    }
    parts.next().is_none().then_some(columns)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLS: &str = "190,30,50,40,40,50,50,50,50";

    fn stored(width: i32, columns: &str) -> Option<WindowState> {
        WindowState::from_stored(Some(-2700), Some(100), Some(width), Some(330), Some(true), Some(columns))
    }

    #[test]
    fn round_trips_through_stored_values() {
        let state = stored(600, COLS).unwrap();
        assert_eq!(state.left, -2700); // left of the primary monitor
        assert!(state.maximized);
        assert_eq!(state.columns, [190, 30, 50, 40, 40, 50, 50, 50, 50]);
        assert_eq!(state.columns_text(), COLS);
    }

    #[test]
    fn anything_missing_means_defaults() {
        assert_eq!(WindowState::from_stored(None, Some(0), Some(600), Some(330), None, Some(COLS)), None);
        assert_eq!(WindowState::from_stored(Some(0), Some(0), Some(600), Some(330), None, None), None);
        let not_maximized =
            WindowState::from_stored(Some(0), Some(0), Some(600), Some(330), None, Some(COLS));
        assert!(!not_maximized.unwrap().maximized);
    }

    #[test]
    fn out_of_range_sizes_are_rejected() {
        assert_eq!(stored(10, COLS), None);
        assert_eq!(stored(100_000, COLS), None);
    }

    #[test]
    fn malformed_columns_are_rejected() {
        assert_eq!(stored(600, "190,30"), None);
        assert_eq!(stored(600, "190,30,50,40,40,50,50,50,50,50"), None);
        assert_eq!(stored(600, "190,x,50,40,40,50,50,50,50"), None);
        assert_eq!(stored(600, "190,-1,50,40,40,50,50,50,50"), None);
        assert!(stored(600, "190, 0,50,40,40,50,50,50,50").is_some()); // hidden column, spaces
    }
}

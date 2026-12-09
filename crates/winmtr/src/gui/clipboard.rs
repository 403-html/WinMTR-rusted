// SPDX-License-Identifier: GPL-2.0-only
//! Clipboard adapter. Upstream put ANSI `CF_TEXT`; we put `CF_UNICODETEXT`,
//! from which Windows synthesizes `CF_TEXT` for older readers.

use winsafe::{self as w, co, prelude::*};

use winmtr_app::ports::Clipboard;

#[derive(Debug, Clone, Copy, Default)]
pub struct Win32Clipboard;

impl Clipboard for Win32Clipboard {
    fn set_text(&self, text: &str) -> Result<(), String> {
        let bytes: Vec<u8> =
            text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
        let clip = w::HWND::NULL.OpenClipboard().map_err(|e| e.to_string())?;
        clip.EmptyClipboard().map_err(|e| e.to_string())?;
        clip.SetClipboardData(co::CF::UNICODETEXT, &bytes).map_err(|e| e.to_string())
    }
}

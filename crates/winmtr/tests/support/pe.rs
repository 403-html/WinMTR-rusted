// SPDX-License-Identifier: GPL-2.0-only
//! Reads the loader hardening fields of a built exe (PE32 or PE32+).
#![allow(dead_code)] // each test reads part of it

use std::path::Path;

/// `IMAGE_DLLCHARACTERISTICS_GUARD_CF`: Control Flow Guard is on.
pub const GUARD_CF: u16 = 0x4000;
/// `LOAD_LIBRARY_SEARCH_SYSTEM32`.
pub const SEARCH_SYSTEM32: u16 = 0x0800;

#[derive(Debug)]
pub struct Hardening {
    pub dll_characteristics: u16,
    /// `IMAGE_LOAD_CONFIG_DIRECTORY::DependentLoadFlags`: where imported DLLs are searched for.
    pub dependent_load_flags: u16,
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

fn u32_at(d: &[u8], at: usize) -> usize {
    u32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]) as usize
}

pub fn read(path: &Path) -> Hardening {
    let d = std::fs::read(path).unwrap();
    let pe = u32_at(&d, 0x3c);
    assert_eq!(&d[pe..pe + 4], b"PE\0\0");
    let sections = usize::from(u16_at(&d, pe + 6));
    let optional = pe + 24;
    let optional_size = usize::from(u16_at(&d, pe + 20));
    let pe32_plus = u16_at(&d, optional) == 0x20b;
    let directories = optional + if pe32_plus { 112 } else { 96 };
    let load_config_rva = u32_at(&d, directories + 10 * 8);
    let file_offset = (0..sections)
        .map(|i| optional + optional_size + i * 40)
        .find_map(|s| {
            let (size, rva, raw) = (u32_at(&d, s + 8), u32_at(&d, s + 12), u32_at(&d, s + 20));
            (rva..rva + size).contains(&load_config_rva).then(|| raw + load_config_rva - rva)
        })
        .expect("load config directory");
    Hardening {
        dll_characteristics: u16_at(&d, optional + 70),
        dependent_load_flags: u16_at(&d, file_offset + if pe32_plus { 78 } else { 54 }),
    }
}

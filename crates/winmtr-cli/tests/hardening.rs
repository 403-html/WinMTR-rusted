// SPDX-License-Identifier: GPL-2.0-only
//! Loader hardening of the built exe.
#![cfg(all(windows, target_env = "msvc"))]

#[path = "../../winmtr/tests/support/pe.rs"]
mod pe;

/// A DLL named like one the exe imports (iphlpapi.dll, dnsapi.dll) and placed
/// next to it, e.g. in Downloads, must not be loaded.
#[test]
fn imported_dlls_are_loaded_from_system32_only() {
    let exe = pe::read(env!("CARGO_BIN_EXE_WinMTR-cli").as_ref());
    assert_eq!(exe.dependent_load_flags, pe::SEARCH_SYSTEM32, "{exe:?}");
}

#[test]
fn control_flow_guard_is_on() {
    let exe = pe::read(env!("CARGO_BIN_EXE_WinMTR-cli").as_ref());
    assert_eq!(exe.dll_characteristics & pe::GUARD_CF, pe::GUARD_CF, "{exe:?}");
}

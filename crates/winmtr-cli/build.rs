// SPDX-License-Identifier: GPL-2.0-only
//! Embeds the icon (from upstream WinMTR) and version information.

fn main() {
    println!("cargo:rerun-if-changed=../winmtr/WinMTR.ico");
    // Load imported DLLs (iphlpapi, dnsapi, ...) from System32 only, never
    // from the exe's folder, where anyone can drop a DLL of the same name.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    #[cfg(windows)]
    {
        let version = env!("CARGO_PKG_VERSION");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../winmtr/WinMTR.ico")
            .set("ProductName", "WinMTR-rusted")
            .set("FileDescription", "WinMTR-rusted command-line report (Rust port of WinMTR)")
            .set("OriginalFilename", "WinMTR-cli.exe")
            .set("InternalName", "WinMTR-cli")
            .set("LegalCopyright", "Copyright (C) 2026 Tymoteusz Stępień (403-html). GPL-2.0-only. Based on WinMTR (c) 2010-2011 Appnor MSP and contributors")
            .set("FileVersion", version)
            .set("ProductVersion", version);
        if let Err(e) = res.compile() {
            panic!("embedding Windows resources failed: {e}");
        }
    }
}

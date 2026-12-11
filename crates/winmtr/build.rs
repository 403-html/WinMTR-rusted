// SPDX-License-Identifier: GPL-2.0-only
//! Embeds the icon (from upstream WinMTR), version information and the
//! application manifest (common controls v6, DPI awareness, asInvoker).

fn main() {
    println!("cargo:rerun-if-changed=WinMTR.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    // Load imported DLLs (iphlpapi, dnsapi, ...) from System32 only, never
    // from the exe's folder, where anyone can drop a DLL of the same name.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    #[cfg(windows)]
    {
        let version = env!("CARGO_PKG_VERSION");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("WinMTR.ico")
            .set_manifest_file("app.manifest")
            .set("ProductName", "WinMTR-rusted")
            .set("FileDescription", "WinMTR-rusted - traceroute and ping (Rust port of WinMTR)")
            .set("OriginalFilename", "WinMTR.exe")
            .set("InternalName", "WinMTR")
            .set("LegalCopyright", "Copyright (C) 2026 Tymoteusz Stępień (403-html). GPL-2.0-only. Based on WinMTR (c) 2010-2011 Appnor MSP and contributors")
            .set("FileVersion", version)
            .set("ProductVersion", version);
        if let Err(e) = res.compile() {
            panic!("embedding Windows resources failed: {e}");
        }
    }
}

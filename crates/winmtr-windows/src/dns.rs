// SPDX-License-Identifier: GPL-2.0-only
//! DNS TXT queries through the Windows resolver (`DnsQuery_W`, dnsapi.dll):
//! no extra libraries, and the system's DNS settings apply.
#![allow(unsafe_code)] // FFI boundary; every block documents its invariants.

use windows::Win32::NetworkManagement::Dns::{
    DNS_QUERY_STANDARD, DNS_RECORDA, DNS_RECORDW, DNS_TYPE_TEXT, DnsFree, DnsFreeRecordList, DnsQuery_W,
};
use windows::core::HSTRING;

use winmtr_app::ports::TxtLookup;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemTxt;

impl TxtLookup for SystemTxt {
    fn txt(&self, name: &str) -> Vec<String> {
        let mut results: *mut DNS_RECORDA = std::ptr::null_mut();
        // SAFETY: `name` is a valid wide string for the call; `results` is an out-pointer.
        let rc = unsafe {
            DnsQuery_W(&HSTRING::from(name), DNS_TYPE_TEXT, DNS_QUERY_STANDARD, None, &raw mut results, None)
        };
        if rc.0 != 0 || results.is_null() {
            return Vec::new();
        }
        let mut texts = Vec::new();
        // DnsQuery_W fills the list with wide-string (W) records.
        let mut record = results.cast::<DNS_RECORDW>();
        while !record.is_null() {
            // SAFETY: `record` walks the list DnsQuery_W returned, which stays
            // valid until DnsFree below.
            let r = unsafe { &*record };
            if r.wType == DNS_TYPE_TEXT.0 {
                // SAFETY: for TXT records the Data union holds DNS_TXT_DATAW.
                let data = unsafe { &r.Data.TXT };
                let count = usize::try_from(data.dwStringCount).unwrap_or(0);
                // SAFETY: pStringArray is a variable-length array of `count` strings.
                let strings = unsafe { std::slice::from_raw_parts(data.pStringArray.as_ptr(), count) };
                // Long TXT records arrive as several strings that form one value.
                let mut text = String::new();
                for s in strings {
                    // SAFETY: each entry is a NUL-terminated wide string owned by the list.
                    if let Ok(part) = unsafe { s.to_string() } {
                        text.push_str(&part);
                    }
                }
                texts.push(text);
            }
            record = r.pNext;
        }
        // SAFETY: frees the list returned above exactly once.
        unsafe { DnsFree(Some(results.cast_const().cast()), DnsFreeRecordList) };
        texts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_name_has_no_txt() {
        assert_eq!(SystemTxt.txt("no-such-name.invalid"), Vec::<String>::new());
    }

    /// Needs internet access: `cargo test -p winmtr-windows -- --ignored`.
    #[test]
    #[ignore = "queries Team Cymru over the internet"]
    fn live_as_lookup_of_cloudflare_dns() {
        use std::net::IpAddr;
        let v4 = winmtr_app::asn_lookup::lookup_as(&SystemTxt, IpAddr::from([1, 1, 1, 1])).unwrap();
        assert_eq!(v4.number, 13335);
        assert!(v4.owner.as_deref().is_some_and(|o| o.contains("CLOUDFLARE")), "{v4:?}");
        let v6 =
            winmtr_app::asn_lookup::lookup_as(&SystemTxt, "2606:4700:4700::1111".parse().unwrap()).unwrap();
        assert_eq!(v6.number, 13335);
    }
}

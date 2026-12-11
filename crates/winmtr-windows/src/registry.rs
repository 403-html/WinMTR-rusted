// SPDX-License-Identifier: GPL-2.0-only
//! Settings in the registry, using upstream's layout so history and options
//! carry over from WinMTR:
//!
//! ```text
//! HKCU\Software\<root>\Config   PingSize, MaxLRU, UseDNS (DWORD), Interval (DWORD, ms)
//!                               IPVersion, ASLookup, FirstTTL, TCPPort (DWORD, not upstream)
//! HKCU\Software\<root>\LRU      NrLRU (DWORD), Host1..HostN (REG_SZ)
//! HKCU\Software\<root>\Window   Left, Top (DWORD, signed), Width, Height, Maximized (DWORD),
//!                               Columns (REG_SZ, comma-separated); not upstream
//! ```

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

use winmtr_app::ports::{SettingsStore, WindowStateStore};
use winmtr_domain::history::HostHistory;
use winmtr_domain::ip_version::IpVersion;
use winmtr_domain::options::Options;
use winmtr_domain::window_state::WindowState;

/// Upstream's key name.
pub const UPSTREAM_ROOT: &str = r"Software\WinMTR";

#[derive(Debug, Clone)]
pub struct RegistryStore {
    root: String,
}

impl RegistryStore {
    /// `root` is relative to `HKEY_CURRENT_USER`, e.g. [`UPSTREAM_ROOT`].
    pub fn new(root: impl Into<String>) -> Self {
        Self { root: root.into() }
    }

    fn open(&self, sub: &str) -> Option<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(format!(r"{}\{sub}", self.root), KEY_READ)
            .ok()
    }

    fn create(&self, sub: &str) -> Result<RegKey, String> {
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey_with_flags(format!(r"{}\{sub}", self.root), KEY_READ | KEY_WRITE)
            .map(|(key, _)| key)
            .map_err(|e| format!("Unable to write settings: {e}"))
    }
}

impl SettingsStore for RegistryStore {
    fn load_options(&self) -> Options {
        let d = Options::default();
        let Some(key) = self.open("Config") else { return d };
        let dword = |name: &str| key.get_value::<u32, _>(name).ok();
        let interval_ms = dword("Interval").unwrap_or(d.interval_ms());
        let ping_size = dword("PingSize").map_or(i64::from(d.ping_size()), i64::from);
        let max_lru = dword("MaxLRU").map_or(i64::from(d.max_lru()), i64::from);
        let use_dns = dword("UseDNS").map_or(d.resolve_names(), |v| v != 0);
        // Not an upstream value; absent or unknown means automatic.
        let ip_version = dword("IPVersion").and_then(IpVersion::from_stored).unwrap_or_default();
        let as_lookup = dword("ASLookup").is_some_and(|v| v != 0);
        let first_hop =
            dword("FirstTTL").and_then(|v| Options::parse_first_hop(v.into()).ok()).unwrap_or(d.first_hop());
        let tcp_port = dword("TCPPort").and_then(|v| Options::parse_tcp_port(v.into()).ok()).flatten();
        // Each field falls back to its default on its own when out of range.
        let pick = |o: Result<Options, _>| o.ok();
        let options = Options::from_stored(interval_ms, ping_size, max_lru, use_dns).unwrap_or_else(|_| {
            let interval = pick(Options::from_stored(interval_ms, 64, 128, true)).unwrap_or(d).interval_ms();
            let size = pick(Options::from_stored(1000, ping_size, 128, true)).unwrap_or(d).ping_size();
            let lru = pick(Options::from_stored(1000, 64, max_lru, true)).unwrap_or(d).max_lru();
            Options::from_stored(interval, size.into(), lru.into(), use_dns).unwrap_or(d)
        });
        options
            .with_ip_version(ip_version)
            .with_as_lookup(as_lookup)
            .with_first_hop(first_hop)
            .with_tcp_port(tcp_port)
    }

    fn save_options(&self, options: &Options) -> Result<(), String> {
        let key = self.create("Config")?;
        let set = |name: &str, v: u32| key.set_value(name, &v).map_err(|e| e.to_string());
        set("PingSize", options.ping_size().into())?;
        set("MaxLRU", options.max_lru())?;
        set("UseDNS", u32::from(options.resolve_names()))?;
        set("IPVersion", options.ip_version().stored())?;
        set("ASLookup", u32::from(options.as_lookup()))?;
        set("FirstTTL", options.first_hop().get().into())?;
        set("TCPPort", options.tcp_port().unwrap_or(0).into())?;
        set("Interval", options.interval_ms())
    }

    fn load_history(&self, max: u32) -> HostHistory {
        let Some(key) = self.open("LRU") else { return HostHistory::new(max) };
        let last = key.get_value::<u32, _>("NrLRU").unwrap_or(0);
        let slots =
            (1..=max).filter_map(|i| key.get_value::<String, _>(format!("Host{i}")).ok().map(|h| (i, h)));
        HostHistory::restore(max, last, slots)
    }

    fn save_history(&self, history: &HostHistory) -> Result<(), String> {
        let key = self.create("LRU")?;
        let stale: Vec<String> = key
            .enum_values()
            .filter_map(Result::ok)
            .map(|(name, _)| name)
            .filter(|name| {
                name.strip_prefix("Host")
                    .and_then(|n| n.parse::<u32>().ok())
                    .is_some_and(|n| !history.slots().any(|(slot, _)| slot == n))
            })
            .collect();
        for name in stale {
            key.delete_value(&name).map_err(|e| e.to_string())?;
        }
        for (slot, host) in history.slots() {
            key.set_value(format!("Host{slot}"), &host).map_err(|e| e.to_string())?;
        }
        key.set_value("NrLRU", &history.last_slot()).map_err(|e| e.to_string())
    }
}

impl WindowStateStore for RegistryStore {
    fn load_window(&self) -> Option<WindowState> {
        let key = self.open("Window")?;
        // DWORDs hold the signed values bit for bit: a window left of the
        // primary monitor has a negative position.
        let int =
            |name: &str| key.get_value::<u32, _>(name).ok().map(|v| i32::from_ne_bytes(v.to_ne_bytes()));
        WindowState::from_stored(
            int("Left"),
            int("Top"),
            int("Width"),
            int("Height"),
            int("Maximized").map(|v| v != 0),
            key.get_value::<String, _>("Columns").ok().as_deref(),
        )
    }

    fn save_window(&self, state: &WindowState) -> Result<(), String> {
        let key = self.create("Window")?;
        let set = |name: &str, v: i32| {
            key.set_value(name, &u32::from_ne_bytes(v.to_ne_bytes())).map_err(|e| e.to_string())
        };
        set("Left", state.left)?;
        set("Top", state.top)?;
        set("Width", state.width)?;
        set("Height", state.height)?;
        set("Maximized", i32::from(state.maximized))?;
        key.set_value("Columns", &state.columns_text()).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throw-away key under HKCU, removed on drop.
    struct TempRoot(String);

    impl TempRoot {
        fn new(name: &str) -> Self {
            Self(format!(r"Software\WinMTR-rusted-test-{}-{name}", std::process::id()))
        }
        fn store(&self) -> RegistryStore {
            RegistryStore::new(self.0.clone())
        }
        fn key(&self, sub: &str) -> RegKey {
            RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"{}\{sub}", self.0)).unwrap().0
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
        }
    }

    #[test]
    fn tcp_port_round_trips_and_0_or_out_of_range_means_off() {
        let root = TempRoot::new("tcp");
        let o = Options::default().with_tcp_port(Some(443));
        root.store().save_options(&o).unwrap();
        assert_eq!(root.store().load_options().tcp_port(), Some(443));
        assert_eq!(root.key("Config").get_value::<u32, _>("TCPPort").unwrap(), 443);
        root.key("Config").set_value("TCPPort", &70_000_u32).unwrap();
        assert_eq!(root.store().load_options().tcp_port(), None);
        root.store().save_options(&Options::default()).unwrap();
        assert_eq!(root.key("Config").get_value::<u32, _>("TCPPort").unwrap(), 0);
    }

    #[test]
    fn missing_keys_give_defaults() {
        let root = TempRoot::new("missing");
        assert_eq!(root.store().load_options(), Options::default());
        assert_eq!(root.store().load_history(5).hosts().count(), 0);
        assert_eq!(root.store().load_window(), None);
    }

    #[test]
    fn window_state_round_trips_with_negative_positions() {
        let root = TempRoot::new("window");
        let state = WindowState {
            left: -2700,
            top: -40,
            width: 800,
            height: 500,
            maximized: true,
            columns: [200, 30, 55, 40, 40, 50, 50, 50, 0],
        };
        root.store().save_window(&state).unwrap();
        assert_eq!(root.store().load_window(), Some(state));
        let key = root.key("Window");
        assert_eq!(key.get_value::<String, _>("Columns").unwrap(), "200,30,55,40,40,50,50,50,0");
    }

    #[test]
    fn corrupt_window_state_means_defaults() {
        let root = TempRoot::new("window-bad");
        let key = root.key("Window");
        for name in ["Left", "Top", "Width", "Height"] {
            key.set_value(name, &5_u32).unwrap();
        }
        key.set_value("Columns", &"1,2,3").unwrap();
        assert_eq!(root.store().load_window(), None);
    }

    #[test]
    fn options_round_trip_in_upstream_value_names() {
        let root = TempRoot::new("options");
        let o = Options::new(2.5, 100, 7, false).unwrap();
        root.store().save_options(&o).unwrap();
        assert_eq!(root.store().load_options(), o);
        let key = root.key("Config");
        assert_eq!(key.get_value::<u32, _>("Interval").unwrap(), 2500);
        assert_eq!(key.get_value::<u32, _>("PingSize").unwrap(), 100);
        assert_eq!(key.get_value::<u32, _>("MaxLRU").unwrap(), 7);
        assert_eq!(key.get_value::<u32, _>("UseDNS").unwrap(), 0);
    }

    #[test]
    fn ip_version_round_trips_and_unknown_values_mean_automatic() {
        let root = TempRoot::new("ipversion");
        let o = Options::default().with_ip_version(IpVersion::V6).with_as_lookup(true);
        root.store().save_options(&o).unwrap();
        assert_eq!(root.store().load_options(), o);
        assert_eq!(root.key("Config").get_value::<u32, _>("ASLookup").unwrap(), 1);
        let key = root.key("Config");
        assert_eq!(key.get_value::<u32, _>("IPVersion").unwrap(), 6);
        key.set_value("IPVersion", &5_u32).unwrap();
        assert_eq!(root.store().load_options().ip_version(), IpVersion::Auto);
    }

    #[test]
    fn first_hop_round_trips_and_out_of_range_means_1() {
        use winmtr_domain::table::Ttl;
        let root = TempRoot::new("firstttl");
        let o = Options::default().with_first_hop(Ttl::new(3).unwrap());
        root.store().save_options(&o).unwrap();
        assert_eq!(root.store().load_options(), o);
        let key = root.key("Config");
        assert_eq!(key.get_value::<u32, _>("FirstTTL").unwrap(), 3);
        key.set_value("FirstTTL", &31_u32).unwrap();
        assert_eq!(root.store().load_options().first_hop(), Ttl::FIRST);
    }

    #[test]
    fn out_of_range_stored_value_falls_back_per_field() {
        let root = TempRoot::new("range");
        let key = root.key("Config");
        key.set_value("PingSize", &99_999_u32).unwrap();
        key.set_value("Interval", &3000_u32).unwrap();
        let o = root.store().load_options();
        assert_eq!((o.ping_size(), o.interval_ms()), (64, 3000));
    }

    #[test]
    fn history_round_trip_and_stale_slots_are_removed() {
        let root = TempRoot::new("history");
        let mut h = HostHistory::new(3);
        for host in ["a", "b", "c"] {
            h.remember(host);
        }
        root.store().save_history(&h).unwrap();
        assert_eq!(root.store().load_history(3), h);
        h.clear();
        h.remember("z");
        root.store().save_history(&h).unwrap();
        let key = root.key("LRU");
        assert!(key.get_value::<String, _>("Host2").is_err());
        assert_eq!(key.get_value::<u32, _>("NrLRU").unwrap(), 1);
        assert_eq!(root.store().load_history(3).hosts().collect::<Vec<_>>(), vec!["z"]);
    }

    #[test]
    fn reads_history_written_by_upstream() {
        let root = TempRoot::new("upstream");
        let key = root.key("LRU");
        key.set_value("NrLRU", &2_u32).unwrap();
        key.set_value("Host1", &"github.com").unwrap();
        key.set_value("Host2", &"8.8.8.8").unwrap();
        let h = root.store().load_history(128);
        assert_eq!(h.hosts().collect::<Vec<_>>(), vec!["github.com", "8.8.8.8"]);
        assert_eq!(h.last_slot(), 2);
    }
}

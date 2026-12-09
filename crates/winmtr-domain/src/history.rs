// SPDX-License-Identifier: GPL-2.0-only
//! Host history (upstream LRU list in `HKCU\Software\WinMTR\LRU`).
//!
//! Upstream stores hosts in a ring of slots `Host1..HostN` (N = max LRU) and
//! remembers the last written slot in `NrLRU`.

use std::collections::BTreeMap;

/// Label of the pseudo-entry that clears the history.
pub const CLEAR_HISTORY: &str = "Clear History";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostHistory {
    max: u32,
    last_slot: u32,
    slots: BTreeMap<u32, String>,
}

impl HostHistory {
    pub fn new(max: u32) -> Self {
        Self {
            max,
            last_slot: 0,
            slots: BTreeMap::new(),
        }
    }

    /// Restores persisted state; slots outside `1..=max` are ignored as upstream does.
    pub fn restore(
        max: u32,
        last_slot: u32,
        slots: impl IntoIterator<Item = (u32, String)>,
    ) -> Self {
        let slots = slots
            .into_iter()
            .filter(|(k, _)| (1..=max).contains(k))
            .collect();
        Self {
            max,
            last_slot: last_slot.min(max),
            slots,
        }
    }

    pub fn last_slot(&self) -> u32 {
        self.last_slot
    }

    /// Persisted slots, ascending.
    pub fn slots(&self) -> impl Iterator<Item = (u32, &str)> {
        self.slots.iter().map(|(k, v)| (*k, v.as_str()))
    }

    /// Hosts in display order (slot order).
    pub fn hosts(&self) -> impl Iterator<Item = &str> {
        self.slots.values().map(String::as_str)
    }

    /// Whether the combo box already lists `host` (Win32 `CB_FINDSTRING`:
    /// case-insensitive *prefix* match).
    pub fn contains(&self, host: &str) -> bool {
        let needle = host.to_lowercase();
        self.hosts().any(|h| h.to_lowercase().starts_with(&needle))
    }

    /// Records a traced host. Returns `false` when it was already listed.
    pub fn remember(&mut self, host: &str) -> bool {
        if self.contains(host) {
            return false;
        }
        if self.last_slot >= self.max {
            self.last_slot = 0;
        }
        self.last_slot += 1;
        self.slots.insert(self.last_slot, host.to_owned());
        true
    }

    /// Changes the maximum. Shrinking drops slots above the new maximum.
    pub fn set_max(&mut self, max: u32) {
        self.max = max;
        self.slots.retain(|k, _| *k <= max);
        self.last_slot = self.last_slot.min(max);
    }

    /// Forgets every host.
    pub fn clear(&mut self) {
        self.slots.clear();
        self.last_slot = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(h: &HostHistory) -> Vec<&str> {
        h.hosts().collect()
    }

    #[test]
    fn remembers_new_hosts_in_successive_slots() {
        let mut h = HostHistory::new(3);
        assert!(h.remember("a.com"));
        assert!(h.remember("b.com"));
        assert_eq!(
            h.slots().collect::<Vec<_>>(),
            vec![(1, "a.com"), (2, "b.com")]
        );
        assert_eq!(h.last_slot(), 2);
    }

    #[test]
    fn ring_wraps_and_overwrites_oldest_slot() {
        let mut h = HostHistory::new(2);
        for host in ["a", "b", "c"] {
            h.remember(host);
        }
        assert_eq!(h.slots().collect::<Vec<_>>(), vec![(1, "c"), (2, "b")]);
        assert_eq!(h.last_slot(), 1);
    }

    #[test]
    fn known_hosts_are_not_added_again_using_case_insensitive_prefix_match() {
        let mut h = HostHistory::new(5);
        h.remember("Google.com");
        assert!(!h.remember("google.com"));
        assert!(!h.remember("goo"), "CB_FINDSTRING is a prefix search");
        assert!(h.remember("google.co.uk"));
        assert_eq!(hosts(&h), vec!["Google.com", "google.co.uk"]);
    }

    #[test]
    fn restore_ignores_slots_beyond_max() {
        let h = HostHistory::restore(2, 2, [(1, "a".into()), (2, "b".into()), (3, "c".into())]);
        assert_eq!(hosts(&h), vec!["a", "b"]);
    }

    #[test]
    fn restore_clamps_last_slot() {
        let mut h = HostHistory::restore(2, 9, [(1, "a".into())]);
        h.remember("z");
        assert_eq!(h.slots().collect::<Vec<_>>(), vec![(1, "z")]);
    }

    #[test]
    fn shrinking_drops_slots_above_new_max() {
        let mut h = HostHistory::new(4);
        for host in ["a", "b", "c", "d"] {
            h.remember(host);
        }
        h.set_max(2);
        assert_eq!(hosts(&h), vec!["a", "b"]);
        assert_eq!(h.last_slot(), 2);
        h.remember("e");
        assert_eq!(hosts(&h), vec!["e", "b"]);
    }

    #[test]
    fn clear_forgets_everything() {
        let mut h = HostHistory::new(2);
        for host in ["a", "b", "c"] {
            h.remember(host);
        }
        h.clear();
        assert_eq!(hosts(&h), Vec::<&str>::new());
        assert_eq!(h.last_slot(), 0);
    }
}

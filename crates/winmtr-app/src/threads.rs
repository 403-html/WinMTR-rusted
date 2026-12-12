// SPDX-License-Identifier: GPL-2.0-only
//! Named threads with a small stack for the trace's workers and lookups.

use std::thread::{Builder, JoinHandle};

/// Enough for an ICMP reply buffer and the system resolver; std's default
/// is 2 MiB per thread, and a TCP-mode trace runs dozens of threads.
const STACK_SIZE: usize = 512 * 1024;

/// Spawns `f` on a thread called `name` (shown in panic messages and debuggers).
///
/// # Panics
/// When the system cannot create a thread, as [`std::thread::spawn`] does.
pub fn spawn<T: Send + 'static>(name: String, f: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    Builder::new().name(name).stack_size(STACK_SIZE).spawn(f).expect("failed to spawn thread")
}

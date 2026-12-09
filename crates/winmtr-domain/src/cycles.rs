// SPDX-License-Identifier: GPL-2.0-only
//! How many probes per hop a command-line report sends (`-c`/`--count`).
//! Not in upstream WinMTR; like mtr's `--report-cycles`.

use std::fmt;
use std::num::NonZeroU32;

/// Probes per hop when `-c` is not given (mtr's default too).
pub const DEFAULT_CYCLES: u32 = 10;
/// Upper bound, so a typo cannot start a days-long run.
pub const MAX_CYCLES: u32 = 100_000;

/// A validated cycle count in `1..=MAX_CYCLES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cycles(NonZeroU32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CyclesError(pub i64);

impl fmt::Display for CyclesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Count must be between 1 and {MAX_CYCLES} (got {}).", self.0)
    }
}

impl std::error::Error for CyclesError {}

impl Default for Cycles {
    fn default() -> Self {
        Self(NonZeroU32::new(DEFAULT_CYCLES).unwrap_or(NonZeroU32::MIN))
    }
}

impl Cycles {
    /// The command-line value, or the default when absent.
    ///
    /// # Errors
    /// [`CyclesError`] outside `1..=MAX_CYCLES`.
    pub fn from_arg(raw: Option<i32>) -> Result<Self, CyclesError> {
        let Some(raw) = raw else { return Ok(Self::default()) };
        u32::try_from(raw)
            .ok()
            .filter(|n| *n <= MAX_CYCLES)
            .and_then(NonZeroU32::new)
            .map(Self)
            .ok_or(CyclesError(raw.into()))
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_count_is_ten() {
        assert_eq!(Cycles::from_arg(None).map(Cycles::get), Ok(10));
    }

    #[test]
    fn accepts_one_through_max() {
        assert_eq!(Cycles::from_arg(Some(1)).map(Cycles::get), Ok(1));
        assert_eq!(Cycles::from_arg(Some(100_000)).map(Cycles::get), Ok(100_000));
    }

    #[test]
    fn rejects_zero_negative_and_too_many() {
        for n in [0, -5, 100_001] {
            assert_eq!(Cycles::from_arg(Some(n)), Err(CyclesError(n.into())));
        }
    }
}

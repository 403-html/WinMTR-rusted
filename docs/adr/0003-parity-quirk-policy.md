# 3. Parity policy for upstream quirks

Status: accepted (2026-12-09)

## Context
Milestone 1 is 1:1 parity. Upstream has observable quirks, some harmless
(integer averages, `best` stuck at 0 after early loss), some data bugs
(Clear History leaving wrapped entries), some unsafe (unchecked ping size).

## Decision
Reproduce observable behavior by default and pin it with tests named
`upstream_quirk_*`. Deviate only for memory-safety or persisted-data bugs, and
list every deviation in `docs/PORTING_PLAN.md` section 3.

## Consequences
Users get familiar output; fixes to quirks become explicit, reviewable changes later.

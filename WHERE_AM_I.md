# Where Am I — `herdr-utilities`

**Last updated:** 2026-12-19

## Current State

- Initial repository created with AgentFlow layout and MIT license.
- **`herdr-recover` v0.1.0** migrated into this repository and building cleanly offline (`cargo test --offline`: 2 unit + 14 regression tests passing; stripped LTO release binary ~760 KB, ~0.17 s runtime, ~6.5 MB peak RSS).
- Three rounds of independent cross-family code review completed prior to publication; all blocking findings closed (`R3-1` fixed and regression-tested).

## What Was Done

- Migrated `Cargo.toml`, `Cargo.lock`, `src/`, and `tests/` from the initial standalone crate.
- Added AgentFlow documentation (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `WHERE_AM_I.md`, `sprint-plan.md`, `BACKLOG.md`, `result-review.md`, `architecture.md`, `product-definition.md`, `lees-process.md`).
- Added public repository documentation (`README.md`, `CONTRIBUTING.md`, `LICENSE`, `docs/safety-and-design.md`).
- Published public GitHub repository `leebase/herdr-utilities`.

## What's Next

See `BACKLOG.md` for non-blocking hardening follow-ups (`R3-2`..`R3-5`) and future Herdr utilities.

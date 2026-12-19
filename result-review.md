# Result Review — `herdr-utilities`

## 2026-12-19 — `herdr-recover` v0.1.0 Initial Release

### Verification Summary

- `cargo test --offline`: **16 passed, 0 failed** (2 unit, 14 regression).
- `cargo build --release --offline`: stripped LTO binary **~760 KB**.
- Live benchmark on WSL2 Linux x86_64: **0.17 s** wall time, **~6.5 MB** peak RSS, zero LLM inference.
- Public repository secret/PII audit: clean (no credentials, private hostnames, emails, or personal session IDs in tracked files).

### Independent Cross-Family Review History

1. **Round 1**: Identified 4 blocking issues (previous-snapshot fallback backing check, conflicting identity clearing `resume_command`, leading-hyphen ID rejection, symlink-safe exclusive temp snapshot writes). All 4 fixed with regression tests.
2. **Round 2**: Identified 12 findings (missing backing checks in tight-window/snapshot+log/live paths, Claude metadata-only `backing_exists`, CLI-keyed session lookup, prior ambiguous snapshot refusal, newline sanitization in `commands`, UTF-8 safe truncation, fd-based `set_permissions` + dir fsync). All closed with regression tests.
3. **Round 3**: Confirmed 7 of 8 items closed; identified 1 remaining blocking bypass (`R3-1`: P3/P5 snapshot fallbacks not rejecting CLI mismatch against `w.live_agent`). Fixed and regression-tested prior to consolidation into `herdr-utilities`. Non-blocking items `R3-2`..`R3-6` tracked in `BACKLOG.md`.

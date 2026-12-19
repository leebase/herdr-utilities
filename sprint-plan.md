# Sprint Plan — `herdr-utilities`

## Sprint 1: `herdr-recover` v0.1.0 & Public Launch

- [x] Inspect real session storage formats for Codex, Claude Code, OpenCode, Antigravity (`agy`), and OMP.
- [x] Implement deterministic Rust CLI (`list`, `list --json`, `inspect`, `commands`, `resume`, `snapshot`, `--offline`).
- [x] Add regression suite covering reused IDs/labels, conflicting identities, missing backing files, ambiguous multi-session windows, closed desks/stale claims, corrupt metadata, post-reboot snapshot fallback, symlink-safe atomic writes, and option-injection rejection.
- [x] Run independent cross-family reviews and close all blocking findings.
- [x] Consolidate into `herdr-utilities` with AgentFlow layout and quality public docs.
- [x] Publish public GitHub repository and push initial release.

## Next Sprint Candidates

- [ ] `R3-2`: Ignore Herdr snapshot entries older than a workspace's latest `workspace.create`.
- [ ] `R3-3`: Add explicit `--force` guard before `resume` launches a second client on a `live`/`waiting` session.
- [ ] `R3-4`: Direct `<sessionId>.jsonl` lookup for Claude transcripts older than the 80 newest scanned.
- [ ] `R3-5`: Sanitize control characters in `list`, `inspect`, and `resume` stderr messages (already done in `commands`).

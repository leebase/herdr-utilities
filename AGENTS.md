# AGENTS.md — `herdr-utilities`

Guidance for AI coding agents working in this repository.

## Project Purpose

`herdr-utilities` hosts small, deterministic, zero-LLM Rust command-line utilities for working with [Herdr](https://github.com/herdrdev/herdr) terminal workspaces. The first shipped utility is **`herdr-recover`**: read-only session inventory, reconciliation, and fail-closed recovery across Codex, Claude Code, OpenCode, Antigravity (`agy`), and OMP.

## Guardrails

1. **Read-only by default**: Discovery commands (`list`, `inspect`, `commands`, `snapshot`) must never restart agents, modify claims/desks, or mutate CLI session stores.
2. **Fail closed on ambiguity**: Refuse to emit or execute resume commands when identity is ambiguous, unrecoverable, conflicting across workspaces, CLI-mismatched, or missing verified backing storage.
3. **Zero LLM inference**: Normal runtime must stay purely deterministic and fast (local SQLite/JSON/log reads only).
4. **No credential access**: Never open auth/token/key files (`auth.json`, `.credentials.json`, `antigravity-oauth-token`, `*.key`, etc.).
5. **No conversation body ingestion**: Inspect metadata only (session ID, title, model, cwd, timestamps, status).
6. **Minimal dependencies**: Keep the crate small and offline-buildable (currently `serde` + `serde_json`, static read-only queries via `sqlite3 -readonly -json`).
7. **No shell interpolation**: `resume` validates IDs (`is_safe_session_id`, alphanumeric start) and calls `exec` with separate argv elements.
8. **Strict ID separation**: Never conflate `workspace_id`, `pane_id`, `native_session_id`, desk `instance_id`, and claim `thread`.

## Session Lifecycle

Follow `lees-process.md`:
- Start by reading `WHERE_AM_I.md`, `sprint-plan.md`, and `BACKLOG.md`.
- Run `cargo test --offline` after changes.
- Update `WHERE_AM_I.md`, `sprint-plan.md`, and `result-review.md` when completing milestones.

## Build & Verify

```bash
cargo test --offline
cargo build --release --offline
```

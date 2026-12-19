# Architecture — `herdr-utilities`

## Design Goals

- **Small, deterministic, zero-LLM CLIs** that work even after a host/WSL restart when Herdr is stopped.
- **Offline-first Rust build**: minimal dependency surface (`serde`, `serde_json`), zero C build dependencies (`sqlite3 -readonly -json` for read-only SQLite access).
- **Fail-closed safety**: ambiguous, conflicting, CLI-mismatched, or unbacked sessions never produce or execute resume commands.

## Module Layout (`herdr-recover`)

- `src/model.rs`: Core types (`Inventory`, `WorkspaceRecord`, `SessionState`, `AgentCli`, `Conflict`), strict ID validation (`is_safe_session_id`), POSIX quoting (`shell_quote`), and CLI resume command builder (`build_resume_command`).
- `src/time_util.rs`: Zero-dependency UTC ISO-8601 parser and formatter (civil calendar conversion).
- `src/herdr.rs`: Read-only Herdr discovery — live `herdr` CLI list commands (when `HERDR_ENV=1` and not `--offline`), persisted `session.json`, historical `session-snapshots/*.json`, and bounded `herdr-server.log` event parsing.
- `src/adapters.rs`: Metadata-only session adapters for Codex (`state_5.sqlite`, `session_index.jsonl`), Claude Code (`sessions/*.json`, `projects/*/*.jsonl`), OpenCode (`opencode.db` `session_v2`/`session`), Antigravity (`conversation_summaries.db`, `conversations/*.db`), and OMP (`agent/sessions/*/*.jsonl`).
- `src/correlate.rs`: Optional read-only correlation with desk instances, claims, and Today records (detects closed desks and stale heartbeats).
- `src/reconcile.rs`: Pure, deterministic reconciliation engine with strict precedence:
  1. Live Herdr `agent_session`
  2. Persisted `session.json` `agent_session` (CLI-checked)
  3. Herdr `session-snapshots/*.json` (CLI-checked, disambiguated via log)
  4. `herdr-server.log` creation/agent-start window match (flags multi-session ambiguity)
  5. Prior `herdr-recover` atomic snapshot fallback (post-reboot recovery; respects prior ambiguity, CLI compatibility, and verified backing storage)
- `src/snapshot.rs`: Atomic snapshot writer (`OpenOptions::create_new(true)` with mode `0600`, fd-based `set_permissions`, `sync_all`, atomic `rename`, best-effort parent dir fsync).
- `src/format.rs`: Human-readable table (`list`), detailed view (`inspect`), and control-char-sanitized copyable `commands` formatter.
- `src/main.rs`: CLI entry point supporting `list`, `inspect`, `commands`, `resume` (direct `exec`, no shell), and `snapshot`.

# herdr-utilities

Small, deterministic, zero-LLM Rust utilities for working with [Herdr](https://github.com/herdrdev/herdr) terminal workspaces.

The first utility included is **`herdr-recover`**: read-only agent session inventory, reconciliation, and fail-closed recovery after host or WSL restarts.

## Features (`herdr-recover`)

- **Works live or after a reboot**: Queries Herdr read-only when running, and falls back to `~/.config/herdr/session.json`, `session-snapshots/*.json`, `herdr-server.log`, and its own atomic snapshot when Herdr is stopped.
- **Multi-CLI session adapters (metadata only)**:
  - **Codex**: `~/.codex/state_5.sqlite` + `~/.codex/session_index.jsonl` -> `codex resume <id>`
  - **Claude Code**: `~/.claude/sessions/*.json` + `~/.claude/projects/*/*.jsonl` (requires verified transcript file) -> `claude --resume <id>`
  - **OpenCode**: `~/.local/share/opencode/opencode.db` (`session_v2` / `session`) -> `opencode --session <id>`
  - **Antigravity (`agy`)**: `~/.gemini/antigravity-cli/conversation_summaries.db` + `conversations/*.db` -> `agy --conversation <id>`
  - **OMP**: `~/.omp/agent/sessions/*/*.jsonl` -> `omp --resume <id>`
- **Fail-closed safety**: Refuses to emit or execute a resume command when identity is `ambiguous`, `unrecoverable`, conflicting across workspaces, CLI-mismatched, or missing verified backing storage.
- **Conflict & reuse detection**: Flags reused workspace IDs, duplicate sidebar labels, conflicting native session identities, and stale claims.
- **Atomic recovery snapshot**: Writes `~/.local/state/herdr-recover/snapshot.json` with mode `0600` using exclusive temp-file creation (`create_new(true)`), fd-based `set_permissions`, `sync_all`, atomic `rename`, and best-effort parent directory fsync.
- **Lightweight & offline-friendly**: ~760 KB stripped release binary (`serde` + `serde_json` only), ~0.17 s runtime, ~6.5 MB peak RSS, zero LLM calls, no daemon.

## Requirements

- Rust toolchain (`cargo` / `rustc`, edition 2021)
- `sqlite3` CLI on `PATH` (used strictly with `-readonly -json`)
- Linux / WSL2 (other Unix-like systems should work)

## Build & Install

```bash
git clone https://github.com/leebase/herdr-utilities.git
cd herdr-utilities
cargo test --offline
cargo build --release --offline
install -m 0755 target/release/herdr-recover ~/.local/bin/herdr-recover
```

## Quick Start

```bash
# Table of all workspaces, states, CLIs, native session IDs, and conflicts
herdr-recover list

# Deterministic JSON inventory
herdr-recover list --json

# Copy-paste resume commands for every recoverable workspace
herdr-recover commands

# Inspect one workspace by ID or sidebar label
herdr-recover inspect w5w
herdr-recover inspect SkyFly

# Resume a workspace directly by ID or sidebar label (no shell interpolation)
herdr-recover resume w5w --dry-run
herdr-recover resume w5w

# Persist an atomic snapshot for post-reboot recovery
herdr-recover snapshot

# Skip live Herdr CLI queries and use persisted state/snapshots only
herdr-recover list --offline
```

## Options

| Flag | Description |
|---|---|
| `--offline` | Skip live `herdr` CLI queries; use persisted state and snapshots only |
| `--dry-run` | With `resume`, print the command without launching the CLI |
| `--json` | Emit deterministic JSON |
| `--home <PATH>` | Override `HOME` directory |
| `--herdr-config <PATH>` | Override Herdr config directory (`~/.config/herdr`) |
| `--state-dir <PATH>` | Override snapshot directory (`~/.local/state/herdr-recover`) |
| `--chief-root <PATH>` | Override optional desk/claim/Today root directory |

## Safety & Design

- **Read-only by default**: `list`, `inspect`, `commands`, and `snapshot` never restart agents or mutate claims/session stores.
- **No credential access**: Never reads auth/token/key files.
- **No conversation body ingestion**: Extracts metadata fields only (ID, title, model, cwd, timestamps, status).
- **Direct `exec` on resume**: Validates session IDs (`[A-Za-z0-9][A-Za-z0-9_-]{7,127}`), refuses option injection (e.g. `--version`), and launches the CLI directly with separate argv elements.
- **Strict identity separation**: Keeps `workspace_id`, `pane_id`, `native_session_id`, desk `instance_id`, and claim `thread` separate.

See the [User Guide](docs/user-guide.md), [Safety & Design Notes](docs/safety-and-design.md), and [Architecture](architecture.md) for details.

## Development

This repository follows the AgentFlow layout:
- [AGENTS.md](AGENTS.md) — guardrails for AI coding agents
- [WHERE_AM_I.md](WHERE_AM_I.md) — current status and handoff
- [sprint-plan.md](sprint-plan.md) — active sprint checklist
- [BACKLOG.md](BACKLOG.md) — upcoming improvements
- [result-review.md](result-review.md) — test, benchmark, and review log
- [CONTRIBUTING.md](CONTRIBUTING.md) — contribution guidelines

## License

MIT — see [LICENSE](LICENSE).

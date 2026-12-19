# Safety & Design Notes (`herdr-recover`)

## Reconciliation Precedence

1. **Live Herdr `agent_session`** (`herdr workspace/pane/agent list` when `HERDR_ENV=1` and `--offline` is not set).
2. **Persisted `session.json`** (`~/.config/herdr/session.json`). Live/persisted merging refuses mismatched CLIs.
3. **Historical Herdr snapshots** (`~/.config/herdr/session-snapshots/*.json`). Entries must match the workspace label and be CLI-compatible with any live agent. Multiple distinct candidates are disambiguated only when log timestamps uniquely match; otherwise the workspace is marked `ambiguous`.
4. **Server log time-window matching** (`~/.config/herdr/herdr-server.log`). Matches `workspace.create` and `agent changed` events against native CLI session creation timestamps in the same working directory. Multiple ambiguous matches refuse a resume command.
5. **Prior `herdr-recover` atomic snapshot** (`~/.local/state/herdr-recover/snapshot.json`). Refuses to promote records that were `ambiguous`, `unrecoverable`, `conflicting_identity`, CLI-mismatched, or missing verified backing storage.

## Session States

| State | Meaning | Resume Command Allowed? |
|---|---|---|
| `live` | Live agent detected with verified backing storage | Yes |
| `waiting` | Live agent blocked on input with verified backing storage | Yes |
| `interrupted` | No live agent, unique session recovered with verified backing storage | Yes |
| `completed` | Session completed cleanly (`idle_outcome=succeeded`) with backing storage | Yes |
| `ambiguous` | Multiple candidates or conflicting identity across workspaces | **No (refused)** |
| `unrecoverable` | Missing ID, missing backing file, or CLI mismatch | **No (refused)** |

## Security Boundaries

- Static SQL queries only, executed via `sqlite3 -readonly -json`.
- Strict session ID validation (`^[A-Za-z0-9][A-Za-z0-9_-]{7,127}$`).
- `commands` strips control characters and newlines from comment lines.
- `resume` never invokes a shell; it `chdir`s to the workspace directory and calls `exec` directly with validated argv.
- `snapshot` creates a unique same-directory temp file with `O_CREAT | O_EXCL` (`create_new(true)`) and mode `0600`, applies fd-based `file.set_permissions`, calls `sync_all`, atomically renames into place, and fsyncs the parent directory.

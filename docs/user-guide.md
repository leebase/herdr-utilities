# User Guide — `herdr-recover`

`herdr-recover` helps you find, inspect, and safely resume AI coding-agent sessions across your [Herdr](https://github.com/herdrdev/herdr) workspaces — both during normal work and after a host or WSL restart.

## 1. Everyday Commands

### See all workspaces at a glance
```bash
herdr-recover list
```
Shows each workspace ID (`w5W`), sidebar label (`SkyFly`), state (`live`, `waiting`, `interrupted`, `completed`, `ambiguous`, `unrecoverable`), CLI (`codex`, `claude`, `opencode`, `agy`, `omp`), native session ID, last activity time (UTC), and any conflicts (e.g. `reused_workspace_id`, `reused_workspace_label`, `stale_claim`).

For scripts or automation:
```bash
herdr-recover list --json
```

### Print copy-paste resume commands
```bash
herdr-recover commands
```
Outputs one comment header and one ready-to-paste `cd ... && <cli> ...` line per recoverable workspace. If a workspace is `ambiguous`, `unrecoverable`, or missing verified backing storage, it prints `# REFUSED: <reason>` instead of guessing.

### Inspect one workspace in detail
You can use either the workspace ID **or** the sidebar label (case-insensitive):
```bash
herdr-recover inspect w5w
herdr-recover inspect SkyFly
herdr-recover inspect "RFP Employee"
```
Shows:
- Workspace ID, pane ID, label, host, working directory
- CLI, model, native session ID, session title, last activity
- Match source & confidence (`exact`, `high`, `snapshot`, `ambiguous`, `none`)
- Backing file path and whether it exists on disk
- Evidence trail, conflicts, prior sessions replaced in the same pane, and ambiguous candidates
- Any correlated desks, claims, and Today records (when present)

### Resume a workspace directly
Instead of copying and pasting commands manually, run:
```bash
herdr-recover resume w5w
herdr-recover resume SkyFly
```
To preview what would run without launching anything:
```bash
herdr-recover resume w5w --dry-run
```
`resume` checks safety invariants first — it refuses to launch if the label matches multiple workspaces, the session is ambiguous/unrecoverable/conflicting, or the backing file is missing. When safe, it changes into the workspace directory and directly `exec`s the CLI (no shell interpolation).

## 2. Recovering After a Reboot or WSL Restart

### Before restarting (recommended)
Save an atomic snapshot (`0600` permissions) to `~/.local/state/herdr-recover/snapshot.json`:
```bash
herdr-recover snapshot
```

### After restarting
Even before Herdr is restarted (or if live bindings are missing), run:
```bash
herdr-recover list --offline
herdr-recover commands --offline
```
`herdr-recover` reads:
1. `~/.config/herdr/session.json`
2. `~/.config/herdr/session-snapshots/*.json`
3. `~/.config/herdr/herdr-server.log`
4. `~/.local/state/herdr-recover/snapshot.json` (your prior atomic snapshot)
5. Each CLI's local metadata store (read-only)

Then resume the workspaces you need:
```bash
herdr-recover resume w5w
```

## 3. Understanding Warnings & Refusals

| Flag / Message | What it means | What to do |
|---|---|---|
| `reused_workspace_id` | The same Herdr workspace ID (e.g. `w69`) was closed and later recreated for a different task. | Check `herdr-recover inspect <id>` to confirm the current session and view prior history. |
| `reused_workspace_label` | Two workspaces share the same sidebar label. | Target by workspace ID (`w6A`) instead of label. |
| `conflicting_identity` | Two workspaces claim the same native session ID. | Resume is refused on both until resolved. |
| `ambiguous` | Multiple candidate sessions matched the same directory/time window or snapshot history. | Run `herdr-recover inspect <id>` to review the candidate list and pick the right ID manually. |
| `unrecoverable` | No native session ID was found, the CLI mismatched, or backing storage is missing on disk. | Verify the CLI's local session store; `herdr-recover` refuses to invent or start a blank session. |
| `stale_claim` | A correlated active claim heartbeat is older than 30 minutes. | Check whether the owning desk is still active before continuing work. |

## 4. Supported CLIs & Storage Locations

| CLI | Local Metadata Checked (Read-Only) | Resume Syntax |
|---|---|---|
| `codex` | `~/.codex/state_5.sqlite`, `~/.codex/session_index.jsonl` | `codex resume <id>` |
| `claude` | `~/.claude/sessions/*.json`, `~/.claude/projects/*/*.jsonl` | `claude --resume <id>` |
| `opencode` | `~/.local/share/opencode/opencode.db` (`session_v2`, `session`) | `opencode --session <id>` |
| `agy` | `~/.gemini/antigravity-cli/conversation_summaries.db`, `conversations/*.db` | `agy --conversation <id>` |
| `omp` | `~/.omp/agent/sessions/*/*.jsonl` | `omp --resume <id>` |

## 5. Custom Paths (Testing / Multi-Profile)

All discovery paths can be overridden:
```bash
herdr-recover list --offline \
  --home /path/to/home \
  --herdr-config /path/to/herdr \
  --state-dir /path/to/state \
  --chief-root /path/to/chief-of-staff
```

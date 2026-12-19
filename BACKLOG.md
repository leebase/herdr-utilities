# Backlog — `herdr-utilities`

## Near-Term Hardening (`herdr-recover`)

- **R3-2** (medium): Check Herdr snapshot mtime against the latest `workspace.create` timestamp in `herdr-server.log` so a recreated workspace with the same label does not inherit a closed workspace's session.
- **R3-3** (medium): Refuse `herdr-recover resume` when a workspace state is `live` or `waiting` unless `--force` is explicitly passed.
- **R3-4** (medium): Look up `~/.claude/projects/*/<sessionId>.jsonl` directly for referenced IDs beyond the 80 newest transcripts scanned.
- **R3-5** (low): Sanitize control characters and newlines in `list`, `inspect`, and `resume` stderr label output (already applied to `commands`).
- **R3-6** (low): Add end-to-end CLI tests covering `resume`, Claude metadata-only rejection, and `herdr::discover_herdr` live/persisted merge.
- **Multi-pane tabs**: Inspect all tabs and panes in a workspace rather than only the first pane.

## Future Utility Ideas

- Additional small, read-only, zero-LLM Herdr CLI utilities following the same offline Rust design principles.

# Contributing

Thanks for contributing to `herdr-utilities`!

## Ground Rules

- Keep utilities small, deterministic, zero-LLM, and read-only by default.
- Avoid unnecessary dependencies so offline builds stay fast and auditable.
- Never read credential files or ingest conversation message bodies.
- Preserve fail-closed behavior for any ambiguous, conflicting, CLI-mismatched, or unbacked session.
- Do not commit private hostnames, session IDs, logs, or snapshots.

## Workflow

1. Run the test suite:
   ```bash
   cargo test --offline
   ```
2. Build the release binary:
   ```bash
   cargo build --release --offline
   ```
3. Add regression tests in `tests/regression.rs` for any bug fix or new safety invariant.
4. Keep documentation (`README.md`, `architecture.md`, `WHERE_AM_I.md`) up to date.

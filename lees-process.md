# Lee's Process — Working with AI Agents

> **Human-AI collaboration protocol for `herdr-utilities`** (adapted from the AgentFlow template)

## Session Lifecycle

### 1. Start of Session

- Review `WHERE_AM_I.md`, `sprint-plan.md`, and `BACKLOG.md`.
- Read `AGENTS.md` for repository guardrails.
- Confirm the task scope and Definition of Done.

### 2. During Session

1. Understand the task and constraints.
2. Plan the minimal change.
3. Implement incrementally.
4. Run `cargo test --offline` as you go.
5. Update documentation when behavior changes.

### 3. End of Session

Update:
- `WHERE_AM_I.md` — current state, what was done, what's next.
- `sprint-plan.md` — mark completed tasks.
- `result-review.md` — record test, benchmark, and review outcomes for meaningful milestones.

## Definition of Done

1. Code compiles cleanly and `cargo test --offline` passes.
2. Safety guardrails in `AGENTS.md` are preserved (read-only default, fail-closed resume, zero LLM, no credentials).
3. Docs and `WHERE_AM_I.md` reflect the current state.
4. Changes are committed cleanly without private host data or secrets.

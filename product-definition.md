# Product Definition — `herdr-utilities`

## Problem

When a host, WSL instance, or terminal multiplexer restarts, developers running multiple AI coding agents inside Herdr workspaces lose track of which workspace belonged to which CLI tool, working directory, and native session ID. Manually digging through multiple SQLite databases, JSONL transcripts, and log files is slow and error-prone — and guessing the wrong session wastes context or overwrites work.

## Solution

`herdr-utilities` provides small, deterministic, zero-LLM Rust utilities for Herdr. Its flagship tool, **`herdr-recover`**, inventories workspaces and native CLI session stores read-only, reconciles identities with explicit confidence and conflict reporting, preserves an atomic `0600` snapshot on disk, prints copyable resume commands, and lets users directly resume verified sessions by workspace ID or sidebar label.

## Target Users

Engineers running multiple coding-agent CLIs (Codex, Claude Code, OpenCode, Antigravity, OMP) across Herdr workspaces on Linux or WSL.

## Non-Goals

- Not a background daemon or resident service.
- Never restarts agents automatically during discovery.
- Never reads credentials or ingests full conversation contents.

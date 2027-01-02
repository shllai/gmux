---
type: memory
description: "Atomic plain-JSON terminal manifest persistence and honest restart recovery in crates/gmux-daemon/src/manifest.rs: schema v1 descriptors, env secret/ephemeral/self-identity filtering, restorable state on boot, and explicit respawn."
---
# Manifest and Recovery

**Domain**: gmux

## Overview

`crates/gmux-daemon/src/manifest.rs` persists terminal restoration descriptors as plain JSON (`manifest.json`, `MANIFEST_SCHEMA_VERSION = 1`). Persistence is deliberately minimal and honest: it records only process/terminal restoration metadata (never UI layouts, panes, tabs, or live PTY buffers), enforces same-user permissions (`0600`), scrubs secrets and ephemeral variables, and reloads entries after a daemon restart as `restorable` without ever auto-launching commands on boot.

## Requirements

### Requirement: Plain-JSON Schema and Atomic Durability
- `Manifest` stores `schema_version` (`1`), `next_terminal_id` (starts at `INITIAL_TERMINAL_ID = 1001`, advancing strictly past the maximum loaded `terminal_id`), and `terminals: Vec<TerminalDescriptor>` sorted by `terminal_id`.
- Each `TerminalDescriptor` contains `terminal_id`, `incarnation` (must be `>= 1`), `cwd`, `argv`, sanitized `env`, `cols`, `rows` (validated via `validate_grid_dims`), `labels: BTreeMap<String, String>`, and `created_at_ms`.
- `Manifest::save_atomic` creates missing parent directories with mode `0700`, writes pretty-printed JSON + trailing newline to a sibling `create_new` temp file (`.<filename>.tmp.<pid>.<seq>`) with mode `0600`, calls `sync_all()` on the file, atomically renames over the target path, and calls `sync_all()` on the parent directory. Failed writes unlink the temporary file.
- `Manifest::load` returns an empty default manifest when the file is absent and fails fast (`InvalidData`) on corrupt JSON, unsupported `schema_version`, invalid grid dimensions, or `incarnation == 0`.
- Passing `--no-manifest` disables disk persistence for ephemeral daemon runs.

### Requirement: PTY Self-Identity Injection and Env Secret/Ephemeral Hygiene
- `split_spawn_env` (`crates/gmux-daemon/src/manifest.rs`) partitions wire `env` into `child_env`, `persisted_env`, and `labels`:
  - `GMUX_LABEL_<key>=<value>` (`LABEL_ENV_PREFIX`) entries are extracted into `labels` and stripped from both child and persisted env.
  - `GMUX_EPHEMERAL_ENV` (`EPHEMERAL_ENV_KEY`, comma-separated keys or `*` for all) marks keys as child-only (excluded from `persisted_env`) and is itself stripped from both child and manifest env.
  - Self-identity variables (`GMUX_TERMINAL_ID`, `GMUX_INCARNATION`, `GMUX_SOCKET`) supplied by callers are stripped; `gmuxd` authoritatively injects live values into every spawned and respawned PTY and never writes them to `manifest.json`.
  - Built-in secret/credential keys (`is_secret_env_key`: exact matches `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, `API_KEY`, `PRIVATE_KEY`, `AUTHORIZATION`, `COOKIE`, `AUTH`, `CREDENTIALS` and case-insensitive suffixes `_SECRET`, `_TOKEN`, `_API_KEY`, `_ACCESS_KEY`, `_PRIVATE_KEY`, `_PASSWORD`, `_PASSWD`, `_CREDENTIAL`, `_CREDENTIALS`, `_AUTH`, `_AUTH_HEADER`, `_COOKIE`) are delivered to the child PTY but excluded from `persisted_env`.
  - Additional daemon-level exclusions (`--manifest-exclude-env <NAME|PREFIX*>`, repeatable) match exact names, trailing `*` prefixes, or `*` and keep those keys child-only.

### Requirement: Honest `restorable` Boot State and Explicit `respawn`
- On daemon startup with an existing `manifest.json`, `gmuxd` loads every persisted descriptor into a live `TerminalHandle` with `TerminalState::Restorable` (preserving `terminal_id`, `incarnation`, `cols`, `rows`, `cwd`, `argv`, sanitized `env`, `labels`, and `created_at_ms`) **without spawning any child process or PTY**.
- Clients that negotiated `CAP_RESTORABLE_STATE` observe `TerminalState::Restorable` (`"restorable"` in CLI/JSON); older clients without `CAP_RESTORABLE_STATE` receive a clean downgrade to `TerminalState::Exited { exit_code: None, signal: None }`.
- Launching a fresh process requires an explicit `TERMINAL_RESPAWN` (`gmux respawn <id> [--incarnation N] [--cwd ...] [--env ...] [--label ...] [cmd...]`). Respawn preserves `terminal_id`, increments `incarnation` (`incarnation + 1`), reuses manifest `argv`/`cwd`/`env`/`labels` unless overridden, emits `LifecycleEvent::Respawned`, and atomically updates `manifest.json`.
- `TERMINAL_SET_LABELS` updates labels on live or restorable terminals and atomically persists `manifest.json`.
- `TERMINAL_CLOSE` terminates the child process (`SIGHUP` + 200 ms grace → `SIGKILL`, or immediate `SIGKILL` with `--force`), removes the terminal from memory and `manifest.json` atomically, and emits `LifecycleEvent::Closed`.
- On graceful daemon shutdown, `gmuxd` checkpoints each running terminal's live `cwd` and grid dimensions into `manifest.json` before terminating and reaping children and unlinking the Unix socket.

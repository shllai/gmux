# Changelog

All notable changes to `gmux` are documented in this file.

## [Unreleased]

### Breaking Changes

#### Standardized Toolkit `--json` Envelope Across All Verbs

Every `--json`-capable subcommand (`create`, `list`, `capture`, `wait`, `respawn`, plus newly added `--json` support on `ping`, `detach`, `signal`, `send`, and `close`) now wraps its output in the toolkit JSON envelope:

- **Success (exit `0`):** `{"ok": true, "result": <payload>}`
- **Failure (exit `1`, `2`, or `124`):** `{"ok": false, "error": {"code": "<usage|operational|timeout>", "message": "<details>"}}` (verdict-bearing `wait` timeouts and pre-match exits also include `"result": <verdict>` alongside `"error"`).

##### Before / After Examples

**`gmux list --json`**

Before:
```json
[
  {
    "terminal_id": 1001,
    "incarnation": 1,
    "cols": 80,
    "rows": 24,
    "state": "running",
    "exit_code": null,
    "signal": null,
    "title": "",
    "created_at_ms": 1735780000000
  }
]
```

After:
```json
{
  "ok": true,
  "result": [
    {
      "terminal_id": 1001,
      "incarnation": 1,
      "cols": 80,
      "rows": 24,
      "state": "running",
      "exit_code": null,
      "signal": null,
      "title": "",
      "created_at_ms": 1735780000000
    }
  ]
}
```

**`gmux capture 1001 --json`**

Before:
```json
{
  "terminal_id": 1001,
  "incarnation": 1,
  "cols": 100,
  "rows": 30,
  "screen": "normal",
  "text": "ready"
}
```

After:
```json
{
  "ok": true,
  "result": {
    "terminal_id": 1001,
    "incarnation": 1,
    "cols": 100,
    "rows": 30,
    "screen": "normal",
    "text": "ready"
  }
}
```

**`gmux wait 1001 --timeout-ms 100 --json` (timeout, exit `124`)**

Before:
```json
{
  "terminal_id": 1001,
  "incarnation": 1,
  "status": "timed_out",
  "exit_code": null,
  "signal": null
}
```

After:
```json
{
  "ok": false,
  "result": {
    "terminal_id": 1001,
    "incarnation": 1,
    "status": "timed_out",
    "exit_code": null,
    "signal": null
  },
  "error": {
    "code": "timeout",
    "message": "timed out waiting for terminal 1001"
  }
}
```

**JSON error example (`gmux capture 1001 --ansi --json`, exit `2`)**

```json
{
  "ok": false,
  "error": {
    "code": "usage",
    "message": "--ansi cannot be combined with --json"
  }
}
```

##### Migration Guidance for Existing Consumers

- **`jq`:** unwrap `.result` (for example, replace `jq -r '.terminal_id'` with `jq -r '.result.terminal_id'`, and `jq 'length'` on `list --json` with `jq '.result | length'`). Check `.ok == true` before reading `.result`, or inspect `.error.code` / `.error.message` when `.ok == false`.
- **Python:** replace `data["cols"]` with `assert doc["ok"]; data = doc["result"]; data["cols"]`.
- **Rust (`serde_json`):** read `doc["ok"].as_bool() == Some(true)` and unwrap `doc["result"]` instead of indexing fields at the top level.

#### Other CLI Behavior Updates

- **Explicit `--` separator on `create` and `respawn`:** child command arguments now use clap `last = true` and MUST follow `--` (e.g. `gmux create -- /bin/sh -i`), preventing ambiguity between `gmux` flags and child command flags.
- **Empty `gmux list` output:** human `gmux list` now emits empty stdout (0 bytes) when zero terminals exist instead of `(no terminals)`.
- **Conflicting `capture` flags:** `gmux capture --ansi --json` is now rejected with exit code `2` (usage error) instead of silently ignoring `--ansi`.
- **Exit code classification:** validation and usage errors (malformed `--env`/`--label`, unknown signals/keys, invalid `--raw-hex`, empty `send`, invalid `--detach-key`, conflicting flags, unknown `skill` topic) now exit `2` (`CliError::Usage`), while daemon/protocol/I/O failures exit `1` (`CliError::Operational`), and `wait` timeouts exit `124`.

### Added

- **Shared `DaemonArgs` parity (`gmux daemon` ↔ `gmuxd`):** `gmuxd` now uses `clap` sharing one `DaemonArgs` struct with `gmux daemon`, closing the 7-flag drift (`--max-scrollback-lines`, `--max-scrollback-bytes`, `--metrics-path`, `--per-client-staging-bytes`, `--total-staging-bytes`, `--stalled-timeout-ms`, `--manifest-exclude-env`), supporting `--flag=value`, and printing `gmuxd --help` to stdout.
- **Global `-q` / `--quiet` flag:** suppresses non-essential status/chatter output while preserving data and errors.
- **Command aliases:** `new` (`create`), `ls` (`list`), and `rm` (`close`).
- **`--json` on all verbs:** added `--json` envelope output to `ping`, `detach`, `signal`, `send`, and `close`.
- **`gmux skill [topic]` & `gmux skill topics`:** embeds canonical `docs/site/skill.md` (≤200 lines) verbatim; `gmux skill topics` prints empty stdout and exits `0`; unknown topics exit `2`.
- **Hidden `gmux help-dump`:** walks `Cli::command()` recursively to emit schema v1 command tree JSON (`{tool, version, schema_version: 1, root}`, omitting `captured_at` and hidden/`help`/`completion` nodes).
- **`gmux update`:** delegates standalone `shll`-managed installations to `shll update gmux` (prompt-free, `--skip-brew-update` no-op, clean dev-build degradation) while leaving Grid-managed `gmux` + `gmuxd` pairs, pins, and checksums completely untouched.
- **CI drift & conformance tests (`crates/gmux/tests/skill_and_help_drift.rs`, `crates/gmux/tests/cli_conformance.rs`):** pins canonical skill byte-identity & line budget, skill command/flag resolution against `Cli::command()`, `help-dump` schema conformance, zero stale branding, `gmux daemon` ↔ `gmuxd` flag parity, JSON envelopes, exit codes, and standalone vs Grid-managed vs mixed `gmux update` isolation.

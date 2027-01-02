---
type: memory
description: "Standalone gmux CLI and reusable GmuxClient library in crates/gmux: clap command surface with shared DaemonArgs parity, global -q/--quiet, CliError exit codes, standardized --json envelope across all verbs, embedded skill/help-dump/standalone update subcommands, owner/observer attach, and CI drift tests."
---
# CLI and Attach (`gmux`)

**Domain**: gmux

## Overview

`crates/gmux` provides both the reusable synchronous Wire Protocol v1 client library (`src/lib.rs`, `GmuxClient`, `CapturedGrid`, `ScrollbackPageData`, `parse_key_spec`, `parse_hex_bytes`) and the standalone `gmux` CLI binary (`src/main.rs`, `src/cli.rs`, `src/attach.rs`, `src/skill.rs`, `src/help_dump.rs`, `src/update.rs`), built with `clap` (`derive`, `env`) and `rustix` (`process`, `termios`).

## Requirements

### Requirement: Command Surface, Shared Daemon Parity, and Version Contract
- Global flags: `--socket <PATH>` (env `GMUX_SOCKET`; defaults to `${XDG_RUNTIME_DIR:-/tmp}/gmux-<uid>/gmux.sock`) and `-q`/`--quiet` (suppresses non-essential status/chatter while preserving data and errors).
- `--version` / `-V` prints `gmux version v<CARGO_PKG_VERSION>` on stdout and exits `0` locally without contacting any daemon (`crates/gmux/tests/version_cli.rs`); `gmuxd --version` prints `gmuxd version v<CARGO_PKG_VERSION>` (`crates/gmux-daemon/tests/version_cli.rs`), satisfying `shll standards version`.
- `gmux daemon` and `gmuxd` share one `clap` `DaemonArgs` struct (`crates/gmux-daemon/src/cli.rs`), guaranteeing 100% flag parity across all 13 daemon options (`--manifest`, `--no-manifest`, `--state-dir`, `--max-frame-payload`, `--default-fps`, `--shards`, `--max-scrollback-lines`, `--max-scrollback-bytes`, `--metrics-path`, `--per-client-staging-bytes`, `--total-staging-bytes`, `--stalled-timeout-ms`, `--manifest-exclude-env`) plus `--socket`, `--flag=value` parsing, and stdout `--help`.
- Shipped subcommands in `crates/gmux/src/cli.rs`:
  - `daemon` — runs `gmuxd` in the foreground using shared `DaemonArgs`.
  - `create` (alias `new`) — spawns a terminal (`--cols` default `80`, `--rows` default `24`, `--cwd`, repeatable `--env KEY=VALUE`, repeatable `--label KEY=VALUE` encoded via `GMUX_LABEL_`, `--json`, trailing command after `--` via `last = true` defaulting to `$SHELL` or `/bin/sh`).
  - `list` (alias `ls`) — lists running, exited, and restorable terminals (`--json`); emits empty stdout (0 bytes) when no terminals exist in human mode, and omits the table header under `-q`/`--quiet`.
  - `attach <terminal_id>` — attaches to a live terminal stream (`--incarnation`, `--detach-key` default `ctrl-]`, `--read-only`, `--no-resize`, `--fps` default `60`, `--max-frames`).
  - `detach <terminal_id>` — signals local `gmux attach` processes via `SIGUSR1` using PID files under `<socket-dir>/attached/<terminal_id>.<pid>` (`0700` dir, `0600` file) to cleanly unsubscribe and exit without disturbing the running terminal (`--json`).
  - `signal <terminal_id> <signal>` — delivers a POSIX signal (`INT`, `TERM`, `KILL`, `HUP`, `QUIT`, `STOP`, `CONT`, `USR1`, `USR2`, or raw numeric signal; optional `--incarnation`, `--json`).
  - `send <terminal_id>` — delivers programmatic input to a detached terminal (`[text]`, `--stdin`, repeatable `--key <SPEC>`, `--paste <TEXT>`, `--paste-file <PATH|->`, `--raw-hex <HEX>`, `--enter`, `--incarnation`, `--json`).
  - `capture <terminal_id>` — captures the current visible viewport strictly as a read-only observer (`--incarnation`, `--ansi`, `--json`; `--ansi --json` fails with exit `2`).
  - `wait <terminal_id>` — waits for terminal process exit (`--timeout-ms`, default indefinite, `0` = immediate poll) OR for visible screen text (`--text <SUBSTRING>` as a read-only observer); returns exit `124` on timeout (documented in `--help`), `1` if the terminal exits before `--text` matches (`--incarnation`, `--json`).
  - `respawn <terminal_id>` — explicitly spawns a fresh incarnation (`incarnation + 1`) of a restorable, exited, or running terminal (`--incarnation`, `--cwd`, `--env`, `--label`, `--json`, optional override command after `--` via `last = true`).
  - `close <terminal_id>` (alias `rm`) — closes a terminal, terminates its child (`SIGHUP` + grace or immediate `SIGKILL` with `-f`/`--force`), and removes it from `manifest.json` (`--incarnation`, `--json`).
  - `ping` — executes a `PING`/`PONG` round-trip and reports latency (`--json`).
  - `skill [topic]` — prints the static embedded `docs/site/skill.md` byte-for-byte (`gmux skill topics` prints empty stdout and exits `0`; unknown topics exit `2`).
  - `help-dump` (hidden) — walks `Cli::command()` recursively to emit schema v1 JSON `{tool: "gmux", version, schema_version: 1, root}` without `captured_at` or hidden/`help`/`completion` nodes.
  - `update` — upgrades standalone `shll`-managed installations by delegating prompt-free to `shll update gmux` (accepts `--skip-brew-update` compatibility flag). Grid-managed installs (`GRID_GMUX_CACHE_DIR`, `grid/gmux`, `Grid.app`, or sibling/ancestor `.grid-managed` / `pinned-version.env`) and dev/uncertain-ownership copies are never overwritten or delegated; `gmux update` prints clear guidance and exits `0`.

### Requirement: Standardized `--json` Envelope & Exit Codes
- `CliError::Usage` exits `2` (validation errors: malformed `--env`/`--label`, unknown signals/keys, invalid `--raw-hex`/`--detach-key`, empty `send`, conflicting `capture --ansi --json`, missing `--` separator, unknown `skill` topic, clap parse errors).
- `CliError::Operational` exits `1` (daemon unreachable, protocol/server errors, terminal not found, `ReadOnly`, `IncarnationMismatch`, I/O errors, `wait --text` pre-match exit).
- `wait` timeout exits `124`.
- All 10 `--json` verbs (`create`, `list`, `capture`, `wait`, `respawn`, `ping`, `detach`, `signal`, `send`, `close`) emit:
  - `{"ok": true, "result": <payload>}` on success (exit `0`).
  - `{"ok": false, "error": {"code": "usage"|"operational"|"timeout", "message": "..."}}` on failure (plus `"result": <verdict>` for `wait` timeout/exit verdicts).

### Requirement: Interactive Owner vs Read-Only Observer Attach (`src/attach.rs`)
- `gmux attach` enters raw TTY mode via `RawModeGuard` (`rustix::termios`, alternate screen `\x1b[?1049h`, bracketed paste `\x1b[?2004h`, hidden cursor) and always restores terminal attributes and screen modes on clean detach, `SIGUSR1`, `SIGTERM`, terminal exit, or error.
- Interactive attach subscribes with `SubscriptionPriority::High` (without `READ_ONLY`); if another client already holds interactive ownership, `gmuxd` admits the caller as a read-only observer (reflected in `SUBSCRIBE_RESPONSE`) without stealing ownership.
- `--read-only` subscribes with `SubscribeFlags::READ_ONLY` (`Normal` priority), never forwards stdin, and never sends `RESIZE`.
- Interactive owners automatically send `RESIZE` on attach and on local `SIGWINCH` unless `--no-resize` is set.
- `parse_detach_key` supports `ctrl-]` / `^]` (`0x1d`, default), `ctrl-<a-z>` / `^<a-z>`, and `none` / `off`. Pressing the detach byte cleanly unsubscribes and exits `0` while keeping the terminal running in `gmuxd`.
- Each attached client registers an `AttachPidGuard` file `<socket-dir>/attached/<terminal_id>.<pid>` removed on drop; `gmux detach <id>` sends `SIGUSR1` to matching PIDs and prunes stale PID files.

### Requirement: Programmatic Control (`send`, `capture`, `wait`) & CI Drift Guard
- `gmux send` translates positional text / `--stdin` into `INPUT_TEXT`, `--key` specs (`parse_key_spec`: named keys like `Enter`, `Escape`, `Tab`, `Up`, `F1..F12`, and modifiers `ctrl-`, `alt-`, `shift-`) into `INPUT_KEY`, `--paste` / `--paste-file` into bounded `INPUT_PASTE`, `--raw-hex` into `INPUT_RAW`, and `--enter` into a trailing `KeyCode::Enter` press. When an interactive owner is attached to the target terminal, `gmuxd` rejects unsubscribed `send` with `ErrorCode::ReadOnly`.
- `gmux capture` subscribes strictly with `SubscribeFlags::READ_ONLY | REQUEST_INITIAL_SNAPSHOT`, reads the initial `GRID_SNAPSHOT`, unsubscribes immediately, and outputs trimmed plain text, `--ansi` SGR text, or `--json` envelope (dimensions, cursor, screen, modes, title, lines, text).
- `gmux wait --text` subscribes strictly as a read-only observer, evaluates each `GRID_SNAPSHOT` / `GRID_UPDATE` against the substring, and exits `0` on match, `1` if the terminal exits before matching, or `124` on timeout.
- `crates/gmux/tests/skill_and_help_drift.rs` and `crates/gmux/tests/cli_conformance.rs` pin canonical `docs/site/skill.md` byte-identity and ≤200-line budget, `gmux skill topics`, fenced + inline-backtick `gmux <cmd> [--flag]` resolution against `Cli::command()`, `help-dump` schema conformance, zero stale branding across help/skill/README, `gmux daemon` ↔ `gmuxd` flag parity, JSON success/error envelopes, exit codes, and standalone vs Grid-managed vs mixed `gmux update` isolation.
- `scripts/demo-cli.sh` and `docs/cli-demo.md` provide a standalone runnable end-to-end walkthrough of daemon startup, interactive shell + editor, UTF-8, special keys, bracketed paste, owner-only resize, flooding sibling isolation, and detach/reattach.

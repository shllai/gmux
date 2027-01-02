# gmux — Agent Usage Skill

`gmux` is a standalone Rust terminal multiplexer (`gmux` CLI + `gmuxd` daemon) backed by `libghostty-vt` over Wire Protocol v1 (`HMXP`). It owns PTYs directly, enforces single-owner interactive focus plus unlimited read-only observers, and persists an honest restorable manifest.

## When to Use

- Use `gmux` when you need direct, scriptable PTY lifecycle and grid control over a private or standalone `gmuxd` Unix domain socket (`--socket` / `GMUX_SOCKET`).
- Use `gmux` for headless terminal automation: spawning shells or TUIs, injecting UTF-8/keys/bracketed paste into detached terminals, waiting for screen text or process exit, and capturing structured viewport JSON.
- Do **not** use `gmux` to manage workspaces, pages, tabs, or host supervision — use `grid` for workspace orchestration and higher-level surfaces.

## Capabilities Map

| Command | Purpose |
| --- | --- |
| `gmux daemon` | Run `gmuxd` in the foreground (shares full flag parity with `gmuxd`). |
| `gmux create` (alias `gmux new`) | Spawn a terminal with optional dimensions, env, labels, and `-- <command...>`. |
| `gmux list` (alias `gmux ls`) | List running, exited, and restorable terminals (empty stdout when none). |
| `gmux attach` | Attach interactively (default, `Ctrl-]` detaches) or as an observer (`--read-only`). |
| `gmux detach` | Detach local `gmux attach` clients via `SIGUSR1` without killing the terminal. |
| `gmux send` | Deliver UTF-8 text, `--stdin`, `--key`, `--paste`, `--paste-file`, `--raw-hex`, or `--enter` to a detached terminal. |
| `gmux capture` | Capture the visible viewport as a read-only observer (plain text, `--ansi`, or `--json`). |
| `gmux wait` | Wait for process exit or visible viewport text (`--text`), with `--timeout-ms`. |
| `gmux signal` | Send a POSIX signal (`INT`, `TERM`, `KILL`, `HUP`, etc., or signal number). |
| `gmux respawn` | Explicitly launch a fresh incarnation (`incarnation + 1`) of a restorable, exited, or running terminal. |
| `gmux close` (alias `gmux rm`) | Terminate a terminal (`SIGHUP` or `--force` `SIGKILL`) and remove it from the manifest. |
| `gmux ping` | Check daemon liveness and round-trip latency. |
| `gmux skill` | Print this embedded static usage bundle (`gmux skill topics` prints empty stdout). |
| `gmux update` | Upgrade a standalone `shll`-managed `gmux` installation via `shll update gmux`. |

Run `gmux <command> --help` for full option details.

## Composition Patterns

### Isolated Daemon & Automated Terminal Loop

```bash
gmux daemon --state-dir /tmp/gmux-run --default-fps 60 &
export GMUX_SOCKET=/tmp/gmux-run/gmux.sock

gmux ping --json
gmux create --cols 100 --rows 30 --label role=worker -- /bin/sh -i
gmux send 1001 "printf 'READY\\n'" --enter --json
gmux wait 1001 --text "READY" --timeout-ms 5000 --json
gmux capture 1001 --json
gmux close 1001 --force --json
```

### Observer Capture While Another Client Owns Input

```bash
gmux attach --read-only 1001
gmux capture 1001 --ansi
gmux list --json
```

### Explicit Restart Recovery (`restorable` -> live)

After `gmuxd` restarts, persisted descriptors reload as `restorable` without silently relaunching commands:

```bash
gmux list --json
gmux respawn 1001 --json
gmux respawn 1001 --json -- /bin/sh -c "echo fresh"
```

### Standalone vs Grid-Managed Updates

- Standalone `shll`-managed copies delegate to `shll update gmux` via `gmux update` (prompt-free).
- Grid owns its own pinned `gmux` + `gmuxd` pair; running `gmux update` on a Grid-managed copy leaves Grid's binaries, pins, and checksums untouched and prints instructions to upgrade through Grid (`grid update` / `shll update gridd`).

## Output & Exit-Code Contracts

- **Streams**: stdout carries requested data (or JSON envelopes); stderr carries diagnostics and errors.
- **Quiet mode**: global `-q` / `--quiet` suppresses non-essential status chatter while keeping data and errors intact.
- **JSON envelope (`--json`)**: supported on `create`, `list`, `capture`, `wait`, `respawn`, `ping`, `detach`, `signal`, `send`, and `close`.
  - Success (exit `0`): `{"ok": true, "result": ...}`
  - Failure (exit `1`, `2`, or `124`): `{"ok": false, "error": {"code": "operational"|"usage"|"timeout", "message": "..."}}` (with `"result"` included on `wait` timeout/exit verdicts).
- **Exit codes**:
  - `0` — success (`gmux list` with zero terminals prints empty stdout and exits `0`).
  - `1` — operational failure (daemon unreachable, terminal not found, `ReadOnly`, `IncarnationMismatch`, I/O error, or `wait --text` exited before match).
  - `2` — usage or validation error (bad flags, invalid `--env`/`--label`, unknown signal/key, empty `gmux send`, `gmux capture --ansi --json`, missing `--` before command args, unknown `gmux skill` topic).
  - `124` — timeout on `gmux wait` (both exit wait and `--text` wait).

## Gotchas

- **Child command separator**: `gmux create` and `gmux respawn` require `--` before child command arguments (`gmux create -- /bin/sh -i`).
- **Single interactive owner**: while an interactive `gmux attach` holds ownership, a second interactive `gmux attach` and any programmatic `gmux send` fail with `ReadOnly`. Read-only `gmux capture`, `gmux wait --text`, and `gmux attach --read-only` always succeed.
- **Incarnation fencing**: terminals are addressed by `(terminal_id, incarnation)`. Pass `--incarnation` on `send`, `signal`, `wait`, `capture`, `respawn`, or `close` to fail closed if the terminal was respawned.
- **Mutually exclusive capture formats**: `gmux capture --ansi --json` is rejected with exit `2`.
- **Empty list output**: human `gmux list` emits zero bytes on stdout when no terminals exist; prefer `gmux list --json` in scripts (`result` is `[]`).
- **No implicit relaunch or replay**: daemon restart never auto-starts saved commands, and reconnect/reattach never replays buffered input.

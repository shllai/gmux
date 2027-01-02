# gmux Constitution

## Core Principles

### I. Safe Rust Workspace (`unsafe_code = "forbid"`)
Every crate in the `gmux` workspace MUST inherit `[workspace.lints.rust] unsafe_code = "forbid"` and `[workspace.lints.clippy]` (`all = "warn"`, `unwrap_used = "warn"`). Zero `unsafe` blocks are permitted anywhere in `crates/*`. All native C/Zig FFI — specifically `libghostty-vt` terminal emulation — SHALL remain strictly confined behind the external `ghostty-vt` crate boundary, and OS interactions (sockets, signals, termios, peer credentials, `/proc` inspection) MUST use safe Rust wrappers (`std`, `rustix`, `pty-process`).

### II. Frozen Wire Protocol v1 (`HMXP`) & Golden Fixture Immutability
Wire Protocol v1 (`HMXP`, specified in `docs/protocol-v1.md` and implemented in zero-dependency `crates/gmux-proto`) is a frozen binary contract. All changes to `crates/gmux-proto` and `gmuxd` wire handlers MUST preserve strict backward compatibility with existing v1 clients and servers:
- Unknown protocol versions MUST be rejected explicitly with `ErrorCode::UnsupportedVersion`.
- New protocol behaviors MUST be strictly additive and gated behind negotiated capability bits (`HELLO` / `WELCOME`); unnegotiated opcodes MUST fail with `ErrorCode::CapabilityNotNegotiated`, and unnegotiated features MUST downgrade cleanly (for example `TerminalState::Restorable` → `Exited { None, None }`, zeroed `hyperlink_id`, masked `KITTY_KEYBOARD_ACTIVE`).
- Decoders MUST reject unknown enum tags, non-zero reserved bits/fields, out-of-bounds lengths, malformed UTF-8, and trailing unread payload bytes.
- Existing golden binary wire fixtures in `fixtures/v1/*.hmx` and their manifest entries (`fixtures/v1/manifest.txt`) are **immutable** for v1 compatibility: changes SHALL NOT alter existing v1 fixture bytes incompatibly; new capability-gated coverage adds new fixtures rather than mutating existing golden streams.

### III. Single Interactive Owner, Read-Only Observers & `(terminal_id, incarnation)` Fencing
Every terminal in `gmux` is identified solely by an opaque `terminal_id: u64` paired with a monotonically increasing `incarnation: u64` (`TerminalRef`). There are no sessions, windows, panes, tabs, splits, or layout trees anywhere in Protocol v1 or `gmuxd`.
- Each terminal permits at most **one active interactive owner** and unlimited **read-only observers**.
- Only the active interactive owner MAY send interactive `INPUT_*` while an owner is attached, and ONLY the active interactive owner MAY `RESIZE` the PTY/VT grid (propagating an atomic `GRID_SNAPSHOT` to all viewers). Read-only observers and non-owners MUST be rejected with `ErrorCode::ReadOnly`.
- Ownership transfer MUST be explicit (`SubscribeFlags::TAKE_OWNERSHIP` with `CAP_OWNERSHIP_TAKEOVER`, `priority = High`, `!READ_ONLY`), demoting any previous owner to read-only and notifying viewers via `TerminalEvent::OwnershipChanged`.
- Every input, signal, resize, respawn, and close dispatch MUST recheck `(terminal_id, incarnation, state, ownership)` at execution time so stale references fail with `ErrorCode::IncarnationMismatch` and never deliver bytes or signals to the wrong terminal or incarnation.
- Reconnect and `RESYNC` MUST NEVER replay buffered input or prior one-shot terminal events (`Bell`, `ClipboardSet`, `Progress`, etc.).

### IV. Honest Restorable Manifest (Never Silently Relaunch)
Daemon persistence (`manifest.json`) SHALL be an atomic plain-JSON file (`0600`, temp file + `fsync` + atomic `rename` + parent-dir `fsync`) containing only minimal process restoration descriptors (`terminal_id`, `incarnation`, `cwd`, `argv`, sanitized `env`, `cols`, `rows`, `labels`, `created_at_ms`).
- On daemon boot or restart, persisted descriptors MUST be loaded honestly as `TerminalState::Restorable` (downgraded to `Exited { None, None }` for clients without `CAP_RESTORABLE_STATE`). `gmuxd` SHALL NEVER silently relaunch commands on boot; launching a fresh incarnation requires an explicit `TERMINAL_RESPAWN` (`gmux respawn <id>`).
- Daemon self-identity variables (`GMUX_TERMINAL_ID`, `GMUX_INCARNATION`, `GMUX_SOCKET`) are authoritatively injected into spawned PTYs and MUST NEVER be persisted in `manifest.json`.
- Ephemeral variables (`GMUX_EPHEMERAL_ENV`), built-in secret/credential key patterns (`is_secret_env_key`), and `--manifest-exclude-env` patterns MUST be delivered to the child PTY but excluded from `manifest.json`.

### V. Zero HexoKit, tmux, or Browser Dependency
`gmux` (`gmuxd`, `gmux`, `gmux-proto`, `gmux-oracle`, `gmux-mock`, `gmux-viewer`, `gmux-bench-workload`) SHALL remain a completely standalone Rust terminal multiplexer with zero runtime or build dependency on HexoKit, `grid`, `tmux`, or any browser/WebView engine. All verification suites (`scripts/verify-headless.sh`, `gmux-oracle`, `gmux-viewer`, `scripts/demo-cli.sh`, `bench/`) MUST run standalone against private temporary sockets without touching any user daemon, Grid instance, or tmux server.

### VI. Version-Locked `gmux` + `gmuxd` Pair & Grid Pinning Ownership
`gmux` releases ALWAYS ship `gmux` and `gmuxd` together as a version-locked pair inside 4-platform tarballs (`gmux-<ver>-{darwin,linux}-{arm64,amd64}.tar.gz`) verified fail-closed via `checksums.txt` and `--version` (`gmux version v<ver>` / `gmuxd version v<ver>`).
- **Grid owns its pinned `gmux` and `gmuxd` pair.** Downstream consumers — specifically `shllai/grid` (`configs/gmux/pinned-version.env` and its cached bin directory) — pin, verify, and upgrade their own `gmux` + `gmuxd` binary pair independently on their own release cadence.
- **Standalone updates MUST preserve Grid's pinned pair.** Any standalone update mechanism (`gmux update` or `shll update gmux`) MUST target only the standalone/shll-managed installation and SHALL NEVER overwrite, mutate, unlink, or destabilize Grid's pinned `gmux`/`gmuxd` cache or running Grid workspace `gmuxd` daemons.

### VII. Thin Justfile
Justfile recipes MUST stay one-liners delegating to `scripts/`. Logic, loops, and conditionals belong in shell scripts under `scripts/` — `justfile` is a discoverable index, not an implementation.

## Additional Constraints

### Toolkit Standards
This tool is part of the `shll` toolkit and MUST conform to the toolkit's published standards (`shll standards` lists all active standards; read each with `shll standards <name>`). Before changing the CLI surface, help output, `--version`, `--json`, `update`, `README.md`, `docs/site/`, or release packaging, the change MUST be checked against the standards governing that surface (`principles`, `help-dump`, `readme-extraction`, `skill`, `update`, `version`, `pr-evidence`). If `shll` is unavailable, the canonical sources live in `shllai/shll-cli`'s `docs/site/standards/` tree (rendered on `https://shll.ai`). Standards added or revised there bind this repo without further amendment to this constitution.

### CLI, Help, and Skill Sync
- **Use `clap` for the command inventory and skills for workflows.** The live `clap` command tree (surfaced through `-h`/`--help` and the hidden `gmux help-dump` JSON emitter) is the single authoritative inventory of commands, subcommands, positional arguments, flags, defaults, and option text. The embedded skill bundle (`docs/site/skill.md`, served verbatim by `gmux skill` per `shll standards skill`) is a static, ≤200-line agent usage briefing covering when to use `gmux`, the capabilities map, composition patterns, output/exit-code contracts, and gotchas — NEVER a duplicated hand-maintained flag table or README clone. `gmux skill topics` MUST return empty stdout and exit `0` when no topic pages are shipped.
- **Co-migrate callers, examples, tests, and release guidance in every command PR.** Every PR that adds, renames, changes, or removes a `gmux` or `gmuxd` CLI command, flag, `--json` envelope, or exit code MUST update all affected in-repo callers, examples (`README.md`, `docs/cli-demo.md`, `docs/site/skill.md`, `scripts/demo-cli.sh`), tests, and release/pinning guidance in the same PR. Stale subcommand names, outdated flag tables, or legacy brand references (`hexomux`, `xk`, `HexoKit`, `tmux` workflow assumptions) SHALL NOT survive a CLI change.
- **Shared daemon flag parity.** `gmux daemon` and `gmuxd` MUST stay flag-aligned via shared `clap` argument definitions so help, `help-dump`, and runtime daemon configuration never drift between the two entrypoints.
- **Enforced by CI drift tests, not review checklists.** Conformance to the `skill` contract (byte-identical embedded `docs/site/skill.md`, ≤200-line core budget, `skill topics` contract), `help-dump` contract (valid schema-1 JSON, no `captured_at`, hidden/auto commands excluded, live binary version), and absence of retired/drifted command or legacy-brand references MUST be pinned by automated tests that fail CI on divergence.

### Test Integrity
Tests MUST conform to the implementation spec — never the other way around. When tests fail, the fix SHALL either (a) update the tests to match the spec, or (b) update the implementation to match the spec. Modifying implementation code solely to accommodate test fixtures or test infrastructure is prohibited. Specs (`docs/protocol-v1.md`, `fab/project/constitution.md`, and `docs/memory/`) are the source of truth; tests verify conformance to specs.

### Fast Feedback
Every ordinary test, oracle check, and benchmark shard MUST target completion within five minutes and enforce a six-minute hard wall-clock limit (`--wall-timeout-secs 360`) including setup, execution, and zero-leak cleanup. Larger matrices (such as `N = 64, 100, 256` benchmarks) MUST be split into independently runnable, independently reported shards (`steady`, `stress`). A timeout MUST fail the unit, preserve diagnostics, and release all child processes, PTYs, and temporary sockets. Extending deadlines or dropping coverage to pass is prohibited.

### PR Evidence
These rules tighten the shared toolkit contract governed by `shll standards pr-evidence`.
- Any PR that changes observable CLI output, stderr, exit codes, help output, `--json` output, wire behavior, or headless viewer rendering MUST carry labeled **Before** (merge base) and **After** (PR build) evidence run on an isolated throwaway rig (temporary socket/state dir, zero live daemons or user files, zero secrets).
- CLI output, exit code, and help changes MUST use fenced text transcripts showing each command, stdout, stderr, and exit code.
- Visual renderer changes in `crates/gmux-viewer` MUST include headless PNG output (`gmux-viewer --headless`) uploaded as GitHub PR attachments (never committed to Git).
- Changes with no observable runtime effect (documentation, `fab-kit` bootstrap, pure refactors, or test-only changes) MUST state `No evidence: <reason>` and list the exact validation commands run.

## Governance

**Version**: 1.0.0 | **Ratified**: 2026-01-02 | **Last Amended**: 2026-01-02

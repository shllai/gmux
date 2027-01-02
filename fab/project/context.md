# Project Context

## Overview

`gmux` (`shllai/gmux`) is a standalone Rust terminal multiplexer with native grid streaming powered by `libghostty-vt` (`ghostty-vt` 0.9.0 / `libghostty-vt` 1.0.1) over a frozen binary wire protocol (`HMXP` v1). It has zero HexoKit, Grid, tmux, or browser runtime dependencies.

`shllai/grid` consumes version-locked `gmux` + `gmuxd` release pairs pinned in Grid's `configs/gmux/pinned-version.env` (verified fail-closed via `checksums.txt` and `--version`); standalone `gmux` installs and updates must preserve Grid's pinned pair.

## Workspace Layout (7 Crates)

```
Cargo.toml                  # Rust 2021 workspace (MSRV 1.96), unsafe_code = "forbid", clippy all + unwrap_used
docs/
  protocol-v1.md            # Frozen Wire Protocol v1 (HMXP) specification
  cli-demo.md               # Walkthrough for scripts/demo-cli.sh
  memory/                   # Post-implementation domain memory (indexed by fab docs-index)
fixtures/v1/                # 8 immutable golden .hmx wire fixtures + manifest.txt
crates/
  gmux-proto/               # Zero-dependency Wire Protocol v1 (HMXP) types, framing, fragmentation, UDS transport
  gmux-daemon/              # Standalone `gmuxd` daemon: !Send libghostty-vt LocalSet shards, scheduler, manifest
  gmux/                     # Standalone `gmux` CLI (clap) + GmuxClient library + interactive/read-only attach
  gmux-oracle/              # Independent headless differential verification suite (24 checks, zero daemon crate dep)
  gmux-mock/                # Golden fixture builder/verifier (`gen-fixtures`), `gmux-mock-server`, `gmux-smoke-client`
  gmux-viewer/              # Standalone software visual viewer (winit + softbuffer + headless PNG, zero browser)
  gmux-bench-workload/      # Pure-std deterministic workload generator (~1.5 MiB RSS/terminal) for bench/
bench/                      # Isolated Python benchmark harness, VT100 oracle, baselines, HM4 budgets, fault tests
scripts/                    # Build, headless verify, CLI demo, release/promote/package scripts
```

## Build Prerequisites (`libghostty-vt`)

- **macOS (`aarch64` / `x86_64`)**: `ghostty-vt-sys` links the official prebuilt XCFramework automatically.
- **Linux (`x86_64` / `aarch64`)**: Either Zig 0.17.1 must be on `PATH` (or via `ZIG=...`), or build and cache `libghostty-vt.a` once with `./scripts/build-ghostty-vt-linux.sh` (caches under `~/.cache/gmux-ghostty-vt/1.0.1/linux-<arch>/` and exports `GHOSTTY_VT_LIB_DIR` + `GHOSTTY_VT_INCLUDE_DIR`). `scripts/verify-headless.sh` auto-detects that cache directory when `GHOSTTY_VT_LIB_DIR` is unset.

## Conventions & Architecture Invariants

- **Workspace lints**: `unsafe_code = "forbid"` everywhere; `clippy::all` and `clippy::unwrap_used` are warnings promoted to errors in CI (`cargo clippy --workspace --all-targets -- -D warnings`). Keep `unwrap()` confined to `#[cfg(test)]` modules with `#[allow(clippy::unwrap_used)]`.
- **Single-threaded `!Send` shards**: `libghostty-vt` handles are `!Send`. `crates/gmux-daemon/src/shard.rs` pins each terminal to a deterministic Tokio `LocalSet` OS thread (`gmux-shard-<idx>`, `terminal_id % num_shards`) and publishes immutable `Arc<CanonicalGrid>` snapshots with pre-encoded row wire bytes (`Vec<Arc<[u8]>>`) for lock-free multi-subscriber reads.
- **Wire Protocol v1 (`HMXP`)**: Opaque `TerminalRef { terminal_id, incarnation }` only — no sessions, windows, panes, tabs, or layout trees. Strict decoding, capability-gated additive evolution, immutable `fixtures/v1/*.hmx`.
- **Ownership & fencing**: At most one active interactive owner per terminal, unlimited read-only observers, owner-only `RESIZE`, explicit `TAKE_OWNERSHIP`, `(terminal_id, incarnation, state, ownership)` recheck on every dispatch.
- **Manifest honesty**: `manifest.json` (`0600`, atomic temp + `fsync` + `rename` + dir `fsync`) reloads entries on boot as `TerminalState::Restorable` — never auto-spawning child commands.
- **CLI & Skill sync**: `clap` owns command inventory (`-h`, `help-dump`); `docs/site/skill.md` (`gmux skill`) owns static agent workflows (≤200 lines). Command PRs co-migrate callers, examples, tests, and release docs.

## Testing & Verification Commands

- `just verify` / `./scripts/verify-headless.sh` — Full 6-step standalone verification (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace --bins`, `cargo test --workspace`, `gmux-oracle` + 256-terminal `gmux-mock-server`/`gmux-smoke-client`, and `./scripts/demo-cli.sh`).
- `cargo test --workspace` — Unit and integration tests across all 7 crates (requires `GHOSTTY_VT_LIB_DIR`/`GHOSTTY_VT_INCLUDE_DIR` or Zig 0.17.1 on Linux).
- `python3 bench/test_harness.py` — Benchmark harness unit, Rust↔Python oracle parity, baseline integrity, and fault-injection tests.
- `./scripts/test-release.sh` — Release scripts, `.github/workflows/release.yml` checks, and tarball/`checksums.txt` smoke tests.
- `fab docs-index --check` — Validates `docs/memory/` frontmatter and generated `docs/memory/index.md`.
- `just release [patch|minor|major|X.Y.Z] [--dry-run]` and `just promote [tag]` — Release cutting and promotion (pre-release → Latest after 4-platform Release CI passes).

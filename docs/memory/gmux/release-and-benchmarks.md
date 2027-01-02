---
type: memory
description: "CI, 4-platform release packaging (gmux + gmuxd tarballs and checksums.txt), downstream Grid pinning ownership, Linux libghostty-vt caching, and the isolated bench/ qualification harness with frozen HM4 budgets."
---
# Release Pipeline and Benchmarks

**Domain**: gmux

## Overview

`gmux` ships prebuilt `--release` binaries (`gmux` and `gmuxd`) for four platforms via `.github/workflows/release.yml` and `scripts/`, verified by `.github/workflows/ci.yml` (`ci-gate`) and `./scripts/test-release.sh`. Performance and correctness at scale (`N = 1, 16, 64, 100, 256`) are governed by the isolated `bench/` harness, pure-std `crates/gmux-bench-workload`, and frozen HM4 budgets (`bench/baselines/budgets.json`).

## Requirements

### Requirement: CI Matrix, `libghostty-vt` Caching, and Verification Gate
- `.github/workflows/ci.yml` runs on `ubuntu-latest` and `macos-15-intel`, gated by a single branch-protection job `ci-gate` (`if: always()`).
- On macOS, `ghostty-vt-sys` links the official prebuilt XCFramework automatically. On Linux (`x86_64` and `aarch64`), `scripts/build-ghostty-vt-linux.sh` builds and caches pinned `libghostty-vt` `1.0.1` (SHA256-verified source + deps) using Zig `0.17.1` under `~/.cache/gmux-ghostty-vt/1.0.1/linux-<arch>/` (`GHOSTTY_VT_LIB_DIR` + `GHOSTTY_VT_INCLUDE_DIR`).
- CI executes:
  1. `./scripts/verify-headless.sh` (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --workspace --bins`, `cargo test --workspace`, `./target/debug/gmux-oracle`, 256-terminal `gmux-mock-server` + `gmux-smoke-client`, and `./scripts/demo-cli.sh`).
  2. Headless `gmux-viewer` verification across all 8 `fixtures/v1/*.hmx` files and a 16-terminal live `gmux-mock-server` stream.
  3. `python3 bench/test_harness.py` (unit, Rust↔Python oracle parity, baseline integrity, and fault-injection tests).
  4. `./scripts/test-release.sh` (release scripts, workflow YAML checks, and tarball/`checksums.txt` smoke tests).

### Requirement: 4-Platform Release Packaging, `checksums.txt`, and Two-Stage Promotion
- `just release [version|patch|minor|major] [--dry-run]` (`scripts/release.sh`) validates a clean `main` branch, updates `[workspace.package].version` in `Cargo.toml` and `Cargo.lock`, commits, tags `v<ver>`, and pushes both `main` and the tag.
- `.github/workflows/release.yml` verifies tag == `Cargo.toml` version, cross-compiles/builds `gmux` + `gmuxd` with `cargo build --release --locked`, and invokes `scripts/package-release.sh --strip` (which strips binaries, ad-hoc codesigns on `darwin`, verifies `--version`, and packages both binaries at the archive root) for four targets:
  - `gmux-<ver>-darwin-arm64.tar.gz` (`macos-15-intel`, `aarch64-apple-darwin`)
  - `gmux-<ver>-darwin-amd64.tar.gz` (`macos-15-intel`, `x86_64-apple-darwin`)
  - `gmux-<ver>-linux-amd64.tar.gz` (`ubuntu-24.04`)
  - `gmux-<ver>-linux-arm64.tar.gz` (`ubuntu-24.04-arm`)
- The `release` job downloads all 4 tarballs, generates and verifies `checksums.txt` via `LC_ALL=C sha256sum -- *.tar.gz > checksums.txt` (asserting 4 lines), and publishes a GitHub **pre-release** (`prerelease: true, make_latest: false`) with all 5 assets.
- `just promote [tag]` (`scripts/promote.sh`) waits for Release CI to pass, verifies all 5 release assets exist, and promotes the GitHub Release off pre-release to Latest.

### Requirement: Downstream Grid Pinning Ownership
- `gmux` and `gmuxd` are always packaged and consumed as a **version-locked pair** conforming to `shll standards version` (`gmux version v<ver>` / `gmuxd version v<ver>`).
- Downstream consumers — specifically `shllai/grid` (`configs/gmux/pinned-version.env` and `scripts/ensure-pinned-gmux.sh`) — own their pinned `gmux` + `gmuxd` pair, verifying tarball SHA256 digests against `checksums.txt` and verifying both binaries' `--version` output before atomic activation.
- Standalone `gmux` updates (`shll` / standalone installs) MUST preserve Grid's pinned `gmux` + `gmuxd` cache and live Grid workspace daemons without clobbering or decoupling the pinned pair.

### Requirement: Isolated Benchmark Harness (`bench/`) and Frozen HM4 Budgets
- `bench/` (`run_bench.py`, `summarize.py`, `test_harness.py`, `harness/`) benchmarks three backends in isolated private environments (stripping `TMUX*`, `RK_*`, `HEXOKIT_*`, `XK_*` env vars) with zero HexoKit dependency:
  - Baseline A (`tmux-attach`, `tmux 3.8a-hk8`, `798e2488`)
  - Baseline B (`stream-mux`, `tmux 3.8a-hk7`, `8f08bb29`)
  - Candidate C (`gmuxd` over Wire Protocol v1 `HMXP`)
- `crates/gmux-bench-workload` is a pure-`std`, zero-dependency (`unsafe_code = "forbid"`, ~1.5 MiB RSS/terminal) deterministic workload generator sharing `splitmix64` PRNG and `FNV-1a 32` checksums with `bench/harness/oracle.py`.
- Eight deterministic workloads (`idle`, `one_active`, `all_logs`, `all_tui`, `focused_flood`, `churn`, `resize`, `slow_reader`) run across scales `N = 1, 16, 64, 100, 256` (`N >= 64` split into `steady` and `stress` shards) with a 5-minute target and 6-minute hard wall timeout (`--wall-timeout-secs 360`), `SIGALRM` enforcement, and zero-leak cleanup verification.
- Frozen HM4 qualification budgets (`bench/baselines/budgets.json`, schema v1) enforce global invariants (`screen_correctness_mismatch_count = 0`, `focused_input_to_echo_missed = 0`, `cleanup_ok = true`, `pty_ratio_max = 1.0`, `shard_wall_timeout_secs = 360`) plus per-scale/workload bounds on echo p50/p99, worst neighbor freshness, server CPU%, mux RSS MiB (≤64 MiB at N=64, ≤96 MiB at N=100, ≤192 MiB at N=256), and total PTYs (`<= N`).
- Recorded A/B/C qualification results (`bench/results/SUMMARY.md`) pass 120/120 cells with 0 screen mismatches, 0 missed echoes, 0 leaks, 24/24 server CPU/RSS/PTY/echo-p50 budgets (0.83% idle CPU and 52.2–84.0 MiB RSS at N=256, sub-35 ms echo p99 on `all_tui`/`focused_flood`), while explicitly documenting the pure-Python stdlib receiver bottleneck (~4.4 MiB/s) on high-rate scrolling log workloads at N=100/256.

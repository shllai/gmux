# gmux

Standalone Rust terminal multiplexer with native grid streaming (`libghostty-vt`) and zero external multiplexer or browser dependency.

## Workspace Layout

- `docs/protocol-v1.md` — Frozen **Wire Protocol v1 (`HMXP`)** binary specification.
- `crates/gmux-proto` — Zero-dependency pure-Rust implementation of Wire Protocol v1 (`HMXP`) types, framing, fragmentation/reassembly, and Unix domain socket transport.
- `crates/gmux-daemon` — Standalone `gmuxd` daemon owning PTYs and child processes directly on sharded `!Send` Tokio `LocalSet` workers backed by `libghostty-vt`, with atomic plain-JSON restorable terminal manifest persistence and live `GRID_SNAPSHOT` / dirty-row `GRID_UPDATE` streaming.
- `crates/gmux` — Standalone `gmux` CLI (`daemon`, `create`/`new`, `list`/`ls`, `attach`, `detach`, `send`, `capture`, `signal`, `wait`, `respawn`, `close`/`rm`, `ping`, `skill`, `update`, and hidden `help-dump`), sharing one `clap` `DaemonArgs` definition with `gmuxd`.
- `crates/gmux-oracle` — Independent headless differential test client (`gmux-oracle`, zero daemon crate dependency) verifying screens, truecolor/BCE, wide CJK, emoji/graphemes, erase, scroll, wrap, resize, fragmentation, multi-subscriber coalescing, reconnect/resync, restart/restorable manifest, CLI lifecycle, interactive shell + editor input, ownership/observer rejection, stale-incarnation respawn/close races, safe resize propagation, and zero-leak teardown.
- `crates/gmux-mock` — Golden binary fixture corpus builder/verifier, standalone multi-terminal mock server (`gmux-mock-server`), and smoke decoder client (`gmux-smoke-client`).
- `crates/gmux-viewer` — Standalone desktop & headless software visual test viewer (`gmux-viewer`) supporting offline `.hmx` fixture replay and live Unix-socket inspection with zero browser dependency.
- `crates/gmux-bench-workload` — Pure-std deterministic workload generator binary used by the isolated benchmark harness.
- `bench/` — Isolated before/after benchmark harness, VT100 screen correctness oracle, deliberate fault tests, and committed Before baselines for `tmux` attach (`798e2488`) and `stream-mux` (`8f08bb29`) + frozen `HM4` qualification budgets (`bench/baselines/`).
- `fixtures/v1/` — Checked-in deterministic binary `.hmx` wire fixtures (`HMXP` v1).
- `docs/site/skill.md` — Canonical static agent usage briefing embedded into `gmux skill` (≤200 lines).
- `CHANGELOG.md` — Release notes and breaking-change migration guides (including the standardized `--json` envelope).
- `scripts/verify-headless.sh` — One-command standalone headless verification suite.
- `scripts/demo-cli.sh` & `docs/cli-demo.md` — Standalone runnable CLI demo (interactive shell + `vim`/`nano`, paste, resize, flooding sibling, detach/reattach — zero tmux).
- `scripts/build-ghostty-vt-linux.sh` — Arch-aware Linux (`x86_64` and `aarch64`) helper to build and cache the pinned `libghostty-vt` 1.0.1 static archive using Zig 0.17.x (macOS links the official prebuilt XCFramework automatically).
- `justfile`, `scripts/release.sh`, `scripts/promote.sh`, `scripts/package-release.sh`, `scripts/test-release.sh` — Toolkit-compliant release pipeline and verification tests.

## Quickstart

### One-Command Headless Verification

On macOS, `libghostty-vt` links the official prebuilt XCFramework automatically. On Linux, either put Zig 0.17.x on `PATH` or build/cache `libghostty-vt.a` once with `./scripts/build-ghostty-vt-linux.sh`:

```bash
./scripts/verify-headless.sh
```

### Using `gmuxd` and `gmux` CLI

```bash
# Start the standalone daemon
gmux daemon --state-dir /tmp/gmux-demo

# Create, list, interactive attach (Ctrl-] to detach), and read-only observer attach
gmux --socket /tmp/gmux-demo/gmux.sock create --cols 120 --rows 40 --label role=shell -- /bin/sh -i
gmux --socket /tmp/gmux-demo/gmux.sock list
gmux --socket /tmp/gmux-demo/gmux.sock attach 1001
gmux --socket /tmp/gmux-demo/gmux.sock attach --read-only 1001
gmux --socket /tmp/gmux-demo/gmux.sock detach 1001

# Programmatic control against detached terminals (even while another terminal stays focused)
gmux --socket /tmp/gmux-demo/gmux.sock send 1001 "echo hello 世界" --enter
gmux --socket /tmp/gmux-demo/gmux.sock send 1001 --key ctrl-c
gmux --socket /tmp/gmux-demo/gmux.sock send 1001 --paste $'line1\nline2'
gmux --socket /tmp/gmux-demo/gmux.sock wait 1001 --text "hello 世界" --timeout-ms 5000
gmux --socket /tmp/gmux-demo/gmux.sock capture 1001 --json

# Lifecycle control, agent skill bundle, and standalone updates
gmux --socket /tmp/gmux-demo/gmux.sock signal 1001 TERM
gmux --socket /tmp/gmux-demo/gmux.sock wait 1001
gmux --socket /tmp/gmux-demo/gmux.sock respawn 1001
gmux --socket /tmp/gmux-demo/gmux.sock close 1001
gmux skill
gmux update
```

All 10 structured verbs (`create`, `list`, `capture`, `wait`, `respawn`, `ping`, `detach`, `signal`, `send`, `close`) support `--json` using the toolkit envelope (`{"ok": true, "result": ...}` / `{"ok": false, "error": {"code", "message"}}`). Global `-q` / `--quiet` suppresses non-essential status output while preserving data and errors. See [`CHANGELOG.md`](CHANGELOG.md) for JSON envelope migration guidance.

Each terminal permits at most **one active interactive owner** and unlimited **read-only observers**. Only the active interactive owner may resize the PTY/VT grid, and every input/resize dispatch rechecks `(terminal_id, incarnation, state, ownership)` with zero wrong-terminal delivery and zero implicit replay on reconnect.

On daemon restart, descriptors persisted in `manifest.json` are reloaded honestly as `exited(restorable)` without ever silently launching commands on boot; call `gmux respawn <id>` to launch a fresh incarnation.

### Standalone Runnable CLI Demo

Run the reproducible end-to-end demo (interactive shell + `vim`/`nano`, UTF-8, special keys, bounded bracketed paste, owner-only `SIGWINCH` resize, flooding sibling, detach/reattach — zero tmux):

```bash
./scripts/demo-cli.sh                # Automated end-to-end demo
./scripts/demo-cli.sh --interactive  # Interactive TTY session (Ctrl-] to detach)
```

See [`docs/cli-demo.md`](docs/cli-demo.md) for the full step-by-step walkthrough and sample output.

## Standalone Visual Test Viewer (`gmux-viewer`)

Replay any golden v1 `.hmx` fixture offline in a standalone desktop window (no server required):

```bash
cargo run -p gmux-viewer --bin gmux-viewer -- \
  --fixture fixtures/v1/interleaved_streams_and_fragmentation.hmx
```

Connect live to a running `gmux` or `gmux-mock-server` Unix domain socket:

```bash
cargo run -p gmux-viewer --bin gmux-viewer -- \
  --socket /tmp/gmux-demo/gmux.sock
```

Render headless PNG screenshots of all golden fixtures (for CI / visual truth inspection without a display):

```bash
cargo run -p gmux-viewer --bin gmux-viewer -- \
  --fixture fixtures/v1 --headless --dirty-overlay --width-overlay --out-dir /tmp/gmux-shots
```

Interactive inspector controls: `Space` play/pause, `Left`/`Right` (or `,`/`.`) step frames, `Home`/`End` jump, `D` dirty-row highlight, `W` wide CJK/spacer/grapheme/wrap overlay, `S` DEC 2026 synchronized-output redraw gate, `M` multi-terminal tiled vs single view, `I` inspector panel, `Tab` cycle terminal, `PgUp`/`PgDn` tile pages, `+/-` scale, `P` save PNG, `T` live keyboard input mode (`Esc` exits).

## Releases

`gmux` publishes native prebuilt `--release` binaries (`gmux` and `gmuxd`) for all 4 platforms via [`.github/workflows/release.yml`](.github/workflows/release.yml), mirroring `shllai/tmux` and conforming to `shll standards version` and `shll standards update`.

### Cutting & Promoting a Release

```bash
# Preview the next version bump with zero mutations
just release --dry-run
just release 0.2.0 --dry-run

# Validate clean main branch, bump [workspace.package].version in Cargo.toml & Cargo.lock,
# commit, tag v<ver>, and push to trigger Release CI (publishes as pre-release first)
just release            # bumps patch (e.g. 0.1.0 -> 0.1.1)
just release minor      # bumps minor (e.g. 0.1.0 -> 0.2.0)
just release 0.2.0      # explicit semver

# Wait for Release CI to pass, verify all 5 assets exist, and promote to Latest
just promote            # defaults to latest v* tag
just promote v0.2.0
```

### Release Asset Layout & `--version` Contract

Every `v<ver>` GitHub Release publishes 5 assets:

| Asset | Runner | Contents (archive root) |
| --- | --- | --- |
| `gmux-<ver>-darwin-arm64.tar.gz` | `macos-15-intel` (`aarch64-apple-darwin`) | `gmux`, `gmuxd` |
| `gmux-<ver>-darwin-amd64.tar.gz` | `macos-15-intel` (`x86_64-apple-darwin`) | `gmux`, `gmuxd` |
| `gmux-<ver>-linux-amd64.tar.gz` | `ubuntu-24.04` | `gmux`, `gmuxd` |
| `gmux-<ver>-linux-arm64.tar.gz` | `ubuntu-24.04-arm` | `gmux`, `gmuxd` |
| `checksums.txt` | `ubuntu-24.04` | `LC_ALL=C sha256sum *.tar.gz` |

Both binaries satisfy `shll standards version` (purely local, exit `0`, `<2s`, exact first-line stdout format):

```text
gmux version v<ver>
gmuxd version v<ver>
```

### Pinning a Release in Downstream Consumers (e.g. `shllai/grid`)

Downstream repos can consume verified `gmux` + `gmuxd` binaries without requiring Rust or Zig by pinning the release version and per-platform SHA256 digests from `checksums.txt`:

```bash
# Example pinned-version.env
GMUX_VERSION=0.2.0
SHA256_DARWIN_ARM64=<64-hex-sha256-from-checksums.txt>
SHA256_DARWIN_AMD64=<64-hex-sha256-from-checksums.txt>
SHA256_LINUX_AMD64=<64-hex-sha256-from-checksums.txt>
SHA256_LINUX_ARM64=<64-hex-sha256-from-checksums.txt>
```

Download URL pattern:

```text
https://github.com/shllai/gmux/releases/download/v${GMUX_VERSION}/gmux-${GMUX_VERSION}-${os}-${arch}.tar.gz
```

Verify fail-closed before extracting and activating:

1. Check the downloaded tarball's SHA256 against the pinned digest (or `checksums.txt`).
2. Extract `gmux` and `gmuxd` from the archive root into a staging directory.
3. Verify `./gmux --version` equals `gmux version v${GMUX_VERSION}` and `./gmuxd --version` equals `gmuxd version v${GMUX_VERSION}` before atomically moving both binaries into the cached bin directory.

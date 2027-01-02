---
type: memory
description: "Standalone gmuxd daemon architecture in crates/gmux-daemon: !Send libghostty-vt Tokio LocalSet shards, pre-encoded CanonicalGrid snapshots, indexed priority scheduler, adaptive coalescing, bounded staging memory, laggard resync, scrollback caps, and live process/CWD inspection."
---
# Daemon and Shards (`gmuxd`)

**Domain**: gmux

## Overview

`crates/gmux-daemon` implements the standalone `gmuxd` multiplexer daemon (`src/bin/gmuxd.rs` and embeddable `run_daemon_foreground` / `spawn_daemon` in `src/server.rs`). `gmuxd` directly owns PTYs (`pty-process` async) and child processes, executes terminal emulation inside `libghostty-vt` (`ghostty-vt 0.9.0`), streams Wire Protocol v1 (`HMXP`) frames over a `0600` Unix domain socket, and writes scheduler/queue-peak metrics on `SIGUSR1` or shutdown when `--metrics-path` is configured.

## Requirements

### Requirement: `!Send` `libghostty-vt` Shards on Tokio `LocalSet` Threads
- `ghostty-vt` terminal handles are `!Send`. `ShardPool` (`crates/gmux-daemon/src/shard.rs`) spawns `num_shards` dedicated OS threads (`gmux-shard-<idx>`, default `available_parallelism().clamp(2, 8)`, configurable via `--shards`), each running a single-threaded Tokio runtime + `LocalSet`.
- Each terminal is deterministically assigned to shard `(terminal_id.0 as usize) % num_shards`, where its `VtEngine`, async PTY reader/writer tasks, and command mailbox live together with zero cross-thread locks on VT state.
- PTY write buffering is capped at `MAX_PENDING_PTY_WRITE_BYTES = 1 MiB` per terminal; DEC mode 2026 synchronized-output holds are bounded by `SYNC_OUTPUT_HOLD_TIMEOUT = 100 ms`; post-exit PTY drain waits up to `POST_EXIT_DRAIN_TIMEOUT = 150 ms`; graceful close/shutdown escalates `SIGHUP` → `SIGKILL` after `CLOSE_GRACE_PERIOD = 200 ms`.

### Requirement: Lock-Free Pre-Encoded `CanonicalGrid` Publication
- `VtEngine` (`crates/gmux-daemon/src/vt.rs`) translates `libghostty-vt` render state into an immutable `CanonicalGrid` published as `Arc<CanonicalGrid>` inside `TerminalHandle` (`RwLock<PublishedGrid>`).
- Each row is cached as pre-encoded Protocol v1 wire bytes (`row_wire: Vec<Arc<[u8]>>`, ~3 KiB per 80×24 terminal vs ~92 KiB unpacked `Cell` vectors) alongside per-row `row_seq`, `frame_seq`, `snapshot_seq`, and `title_seq`.
- Subscribers build `GRID_SNAPSHOT` and `GRID_UPDATE` frames directly from cached row wire bytes with zero `Cell` cloning. Any resize, screen buffer switch (`Normal` ↔ `Alternate`), initial frame, or respawn advances `snapshot_seq`, guaranteeing an atomic `GRID_SNAPSHOT` for every subscriber whose `last_sent_seq < snapshot_seq`.

### Requirement: Indexed Priority Scheduler, Echo Boost, and Adaptive Coalescing
- `crates/gmux-daemon/src/scheduler.rs` maintains a per-terminal subscriber index (`TerminalHandle::subscribers`) so idle terminals consume zero polling CPU (no global scan loops).
- Interactive `High`-priority focused terminals receive an immediate `0 ms` cadence plus an `ECHO_BOOST_WINDOW = 50 ms` boost after input so keystroke echoes bypass FPS pacing.
- `ActiveBgTracker` tracks concurrently active background terminals over `150 ms` epochs and adapts server-managed (`max_fps == 0`) background coalescing intervals smoothly from `8 ms` (0–4 active) up to `75 ms` (>140 active) so 64–256 flooding siblings cannot starve focused typing.

### Requirement: Bounded Staging Memory, Backpressure, and Laggard Resync
- `BackpressureConfig` & `StagingBudget` enforce strict memory and liveness ceilings:
  - `DEFAULT_PER_CLIENT_STAGING_LIMIT_BYTES = 2 MiB` (`--per-client-staging-bytes`)
  - `DEFAULT_TOTAL_STAGING_LIMIT_BYTES = 32 MiB` (`--total-staging-bytes`)
  - `DEFAULT_PER_CLIENT_EVENT_QUEUE_LIMIT = 256` ordered control/event messages per client
  - `DEFAULT_STALLED_WRITER_TIMEOUT = 5 s` (`--stalled-timeout-ms`, minimum `50 ms`) — cleanly disconnects stalled sockets that remain unwritable with staged bytes
  - `DEFAULT_LAGGARD_RESYNC_SEQ_GAP = 64` — subscribers lagging by ≥64 `frame_seq` updates resync cleanly via a single atomic `GRID_SNAPSHOT`
  - `DEFAULT_SOCKET_SEND_BUFFER_BYTES = 8 KiB` kernel `SO_SNDBUF` cap on accepted client sockets so bursting background siblings cannot accumulate a large kernel FIFO backlog ahead of focused `High`-priority echoes
- `SchedulerMetricsSnapshot` exposes current/peak staging bytes, peak dirty/control queue lengths, `coalesced_frames`, `laggard_resyncs`, `stalled_disconnects`, and per-priority frame counts (dumped atomically to `--metrics-path` on `SIGUSR1` or shutdown).

### Requirement: Per-Terminal Scrollback Caps and OSC 8 Hyperlink Bounds
- `ScrollbackLimits` (`crates/gmux-daemon/src/vt.rs`, `shard.rs`) defaults to `DEFAULT_MAX_SCROLLBACK_BYTES = 16 MiB` (`--max-scrollback-bytes`) and `DEFAULT_MAX_SCROLLBACK_LINES = 10_000` (`--max-scrollback-lines`) per terminal.
- Scrollback is queried on demand via `SCROLLBACK_GET` / `SCROLLBACK_PAGE`, preserving primary scrollback while the alternate screen is active (`ALT_SCREEN_ACTIVE` flag) and incrementing `history_epoch` on resize reflow or history clear.
- Per-terminal OSC 8 hyperlink interning is capped at `MAX_HYPERLINK_TABLE_ENTRIES = 4096` entries and `MAX_OSC8_OBSERVE_BUF = 4096` streaming observer bytes.

### Requirement: Ownership Enforcement, Metadata, and Lifecycle Bus
- `gmuxd` advertises `SERVER_CAPABILITIES = Capabilities::ALL_V1` and enforces single active interactive owner + unlimited read-only observers per terminal, explicit `TAKE_OWNERSHIP` transfer with per-recipient `OwnershipChanged { owner_connected, is_owner }` stamping, owner-only `RESIZE`, and `(terminal_id, incarnation, state, ownership)` validation on every dispatch.
- `crates/gmux-daemon/src/proc_info.rs` combines OSC 7 / OSC 9;9 / OSC 1337 CWD reports with safe OS process inspection (`/proc/<pid>/stat` & `/proc/<pid>/cwd` on Linux; `ps` & `lsof` fallback on macOS) to serve `TERMINAL_DESCRIBE` and checkpoint live CWD on graceful shutdown.
- `LifecycleBus` broadcasts monotonically sequenced global `LifecycleEvent` frames (`Created`, `Respawned`, `Exited`, `Closed`, `TitleChanged`, `CwdChanged`) over a 1024-slot broadcast channel to `SUBSCRIBE_LIFECYCLE` clients.
- Default paths (`crates/gmux-daemon/src/lib.rs`): socket `${GMUX_SOCKET:-${XDG_RUNTIME_DIR:-/tmp}/gmux-<uid>/gmux.sock}`, manifest `${GMUX_MANIFEST:-${XDG_STATE_HOME:-$HOME/.local/state}/gmux/manifest.json}` (or both colocated under `--state-dir`, or manifest disabled with `--no-manifest`).

---
type: memory
description: "Independent verification and inspection crates: gmux-oracle (24 headless differential checks with zero daemon crate dependency), gmux-mock (8 golden v1 .hmx fixtures, mock server, smoke client), and gmux-viewer (standalone desktop & headless software PNG renderer)."
---
# Oracle, Mock Corpus, and Visual Viewer

**Domain**: gmux

## Overview

Three workspace crates provide independent end-to-end verification, deterministic wire fixtures, and visual inspection with zero HexoKit, tmux, or browser dependency:

- `crates/gmux-oracle` — Independent headless differential test client (`gmux-oracle`) with **zero Cargo dependency on `gmux-daemon`**.
- `crates/gmux-mock` — Golden binary fixture generator/verifier (`gen-fixtures`), standalone multi-terminal mock server (`gmux-mock-server`), and smoke decoder client (`gmux-smoke-client`).
- `crates/gmux-viewer` — Standalone desktop (`winit` + `softbuffer`) and headless (`png`) software visual renderer (`gmux-viewer`).

## Requirements

### Requirement: Independent Headless Differential Oracle (`crates/gmux-oracle`)
- `gmux-oracle` depends only on `gmux-proto`, `ghostty-vt`, `rustix`, and `serde_json` — never `gmux-daemon` — and drives real `gmuxd` and `gmux` binaries over private temporary Unix domain sockets, verifying both wire decoding (`WireGrid`) and cell-for-cell differential parity against an independent local `ReferenceVt`.
- `crates/gmux-oracle/src/suite.rs` (`run_suite`) executes **24 named checks** (filterable via CLI):
  1. `normal_screen_sgr_cursor_modes`
  2. `alternate_screen_switch`
  3. `truecolor_rgb_and_bce`
  4. `wide_cjk_and_spacer_head`
  5. `emoji_and_grapheme_clusters`
  6. `erase_operations`
  7. `scroll_and_scroll_regions`
  8. `soft_wrap_and_resize_reflow`
  9. `fragmented_frames_and_interleaving`
  10. `multi_subscriber_grid_streaming`
  11. `reconnect_resync_and_disconnect_survival`
  12. `daemon_restart_manifest_restorable`
  13. `cli_lifecycle_and_clean_teardown`
  14. `interactive_shell_and_editor_input`
  15. `interactive_ownership_and_observer_rejection`
  16. `stale_incarnation_respawn_and_close_races`
  17. `safe_resize_propagation_to_all_viewers`
  18. `programmatic_cli_send_capture_wait_while_sibling_focused`
  19. `paged_scrollback_anchors_truncation_alt_screen_reflow`
  20. `ordered_events_resync_no_replay_and_extended_input`
  21. `capability_downgrade_and_negative_matrix`
  22. `pty_self_identity_env_and_secret_hygiene`
  23. `terminal_metadata_describe_labels_and_cwd_checkpoint`
  24. `ownership_takeover_and_lifecycle_push_stream`
- Integration tests in `crates/gmux-oracle/tests/integration.rs` and `scripts/verify-headless.sh` run the full suite and assert zero surviving child processes or leftover sockets on teardown.

### Requirement: Golden v1 Fixture Corpus and Mock Server (`crates/gmux-mock`)
- `fixtures/v1/` holds **8 checked-in immutable binary `.hmx` wire streams** indexed by `fixtures/v1/manifest.txt`:
  - `normal_screen_basic.hmx` (4 frames)
  - `alternate_screen_switch.hmx` (4 frames)
  - `truecolor_gradient.hmx` (1 frame)
  - `wide_cjk_and_wraps.hmx` (1 frame)
  - `emoji_graphemes.hmx` (1 frame)
  - `cursor_shapes_and_modes.hmx` (5 frames)
  - `interleaved_streams_and_fragmentation.hmx` (28 frames, 9 logical messages)
  - `metadata_ownership_and_lifecycle.hmx` (22 frames)
- `crates/gmux-mock/src/tests.rs` verifies byte-for-byte reproducibility against checked-in `fixtures/v1/*.hmx` and `manifest.txt`.
- `gmux-mock-server` serves synthetic multi-terminal streams (e.g. `--terminals 256 --fps 30`) over a Unix socket; `gmux-smoke-client` connects, decodes frames (e.g. `--frames 300 --timeout-secs 10`), and verifies protocol framing/reassembly integrity under load.

### Requirement: Standalone Software Visual Viewer (`crates/gmux-viewer`)
- `gmux-viewer` renders Wire Protocol v1 grids directly to a CPU `PixelBuffer` (`canvas.rs`, `font.rs`, `palette.rs`, `renderer.rs`, `state.rs`) with `unsafe_code = "forbid"` and zero browser dependency.
- Supports two input modes:
  - **Offline fixture replay** (`--fixture <file|dir>`): replays `.hmx` files with timeline stepping (`Space`, `Left`/`Right`, `,`/`.`, `Home`/`End`).
  - **Live Unix-socket inspection** (`--socket <path>`, `live.rs`): streams live terminals from `gmuxd` or `gmux-mock-server`, supporting tiled multi-terminal mode (`M`, `Tab`, `PgUp`/`PgDn`, up to `MAX_TILES_PER_PAGE`) and live keyboard input mode (`T`, `Esc` exits).
- Inspection overlays and fidelity guarantees:
  - Dirty-row highlight (`D`, `--dirty-overlay`), wide CJK/spacer/grapheme/wrap overlay (`W`, `--width-overlay`), DEC mode 2026 synchronized-output redraw gate (`S`), inspector panel (`I`), scale (`+`/`-`), and PNG export (`P`).
  - Headless rendering (`--headless --out <file>` or `--out-dir <dir>` with `--frames <N>` for live sockets) is verified in CI (`.github/workflows/ci.yml`) across all 8 golden fixtures plus a 16-terminal live `gmux-mock-server` capture.
- Unit tests (`crates/gmux-viewer/src/tests.rs`) prove exact sRGB 256-palette & truecolor rendering, wide CJK/spacer/wrap/grapheme span accuracy, strict viewport clipping, DEC 2026 atomic commit without tearing, interleaved multi-terminal hit testing, and deterministic PNG output for all golden fixtures.

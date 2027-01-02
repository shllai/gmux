---
type: memory
description: "Frozen Wire Protocol v1 (HMXP) binary specification and zero-dependency crates/gmux-proto implementation: framing, fragmentation, capability negotiation, grid RLE encoding, input/ownership fencing, scrollback, ordered events, metadata, lifecycle push stream, and error codes."
---
# Wire Protocol v1 (`HMXP`)

**Domain**: gmux

## Overview

`docs/protocol-v1.md` defines the frozen binary wire contract (`HMXP` v1), and `crates/gmux-proto` provides the pure-Rust, zero-dependency (`std`-only, `unsafe_code = "forbid"`) reference implementation shared by `gmux-daemon`, `gmux`, `gmux-oracle`, `gmux-mock`, and `gmux-viewer`.

Every terminal is addressed solely by an opaque `TerminalRef { terminal_id: u64, incarnation: u64 }`. Protocol v1 contains zero UI or multiplexer layout concepts (no sessions, windows, panes, tabs, splits, or layout trees).

## Requirements

### Requirement: Wire Framing, Limits, and Strict Decoding
- Every packet begins with a fixed **20-byte little-endian header** (`crates/gmux-proto/src/frame.rs`): `magic = "HMXP"` (`[0x48, 0x4D, 0x58, 0x50]`), `version = 1`, `opcode: u16`, `flags: u16`, `reserved = 0`, `request_id: u32` (`0` for server pushes), `payload_len: u32`.
- Frame payload ceilings: `MIN_FRAME_PAYLOAD_LEN = 16 KiB`, `DEFAULT_MAX_FRAME_PAYLOAD_LEN = 256 KiB`, `MAX_FRAME_PAYLOAD_LEN = 1 MiB`.
- Reassembly limits: `MAX_REASSEMBLED_MESSAGE_LEN = 8 MiB`, `MAX_FRAGMENT_COUNT = 64`, `MAX_INFLIGHT_FRAGMENT_STREAMS = 64`.
- Validation bounds (`crates/gmux-proto/src/types.rs`): `MAX_GRID_COLS = 1024`, `MAX_GRID_ROWS = 512`, `MAX_GRAPHEME_BYTES = 64`, `MAX_TEXT_INPUT_LEN = 64 KiB`, `MAX_PASTE_LEN = 256 KiB`, `MAX_SCROLLBACK_PAGE_ROWS = 512`, `MAX_HYPERLINK_URI_LEN = 2048`, `MAX_LABELS_COUNT = 128`.
- Decoders (`crates/gmux-proto/src/wire.rs`, `message.rs`) MUST reject unknown enum tags, non-zero reserved bits/fields, non-boolean bytes (`!= 0 && != 1`), invalid UTF-8, out-of-bounds lengths, and trailing unread payload bytes.

### Requirement: Fragmentation and Stream Interleaving
- Payloads exceeding the negotiated `max_frame_payload_len` split into chunks of `max_frame_payload_len - 8`, each prefixed by an 8-byte `FragmentHeader` (`stream_id: u32`, `fragment_index: u16`, `fragment_count: u16`) with `FLAG_FRAGMENTED` (`0x0001`), `FLAG_FRAGMENT_FIRST` (`0x0002` iff index `0`), and `FLAG_FRAGMENT_LAST` (`0x0004` iff final fragment).
- Unfragmented frames and distinct `stream_id` streams interleave freely on the same socket so interactive `INPUT_*`, `PING`/`PONG`, and high-priority `GRID_UPDATE` frames are never blocked behind large `GRID_SNAPSHOT` transfers.
- `FragmentReassembler` enforces exact monotonic fragment indexing, matching `(opcode, request_id, fragment_count)` per `stream_id`, and strict memory/stream ceilings.

### Requirement: Same-User Unix Socket Transport
- `crates/gmux-proto/src/transport.rs` provides `bind_unix_listener`, `connect_unix_stream`, `read_frame`, `write_frame`, and `FramedConn<S>`.
- `bind_unix_listener` creates missing parent directories with mode `0700`, refuses to unlink non-socket paths at the target, binds the `AF_UNIX` `SOCK_STREAM` socket, and sets socket permissions to `0600`.

### Requirement: Handshake, Version Negotiation, and Capability Gating
- Clients open every connection with an unfragmented `HELLO` (`0x0001`); servers reply with `WELCOME` (`0x0002`) carrying `negotiated_version = 1`, `negotiated_capabilities = client & server`, clamped `max_frame_payload_len`, `max_paste_len`, `server_name`, and `server_instance_id`.
- Unsupported wire versions or invalid version ranges return `ERROR { code: UnsupportedVersion }` in a v1 header and close the socket.
- `Capabilities` (`u64`, 15 defined bits `1 << 0` .. `1 << 14`): `CAP_FRAGMENTATION`, `CAP_SCROLLBACK`, `CAP_EVENTS_MOUSE`, `CAP_EVENTS_FOCUS`, `CAP_EVENTS_HYPERLINKS`, `CAP_EVENTS_CLIPBOARD`, `CAP_EVENTS_BELL`, `CAP_EVENTS_PROGRESS`, `CAP_KITTY_KEYBOARD`, `CAP_SYNCHRONIZED_OUTPUT`, `CAP_PRIORITY_SCHEDULING`, `CAP_RESTORABLE_STATE`, `CAP_TERMINAL_METADATA`, `CAP_OWNERSHIP_TAKEOVER`, `CAP_LIFECYCLE_EVENTS`. Unrecognized bits (`1 << 15..63`) mask out on intersection.
- Unnegotiated capability-gated opcodes fail with `ErrorCode::CapabilityNotNegotiated`; unnegotiated features downgrade cleanly (`TerminalState::Restorable` → `Exited { None, None }`, zeroed cell `hyperlink_id`, masked `KITTY_KEYBOARD_ACTIVE`, suppressed one-shot event variants).

### Requirement: Opcode Groups and Grid Wire Encoding
- **Session (`0x0001..=0x0006`)**: `HELLO`, `WELCOME`, `PING`, `PONG`, `OK`, `ERROR` (`ErrorCode` `1..=11`: `Internal`, `UnsupportedVersion`, `InvalidFrame`, `InvalidOpcode`, `CapabilityNotNegotiated`, `TerminalNotFound`, `IncarnationMismatch`, `InvalidArgument`, `LimitExceeded`, `TerminalExited`, `ReadOnly`).
- **Lifecycle (`0x0101..=0x010B`)**: `TERMINAL_CREATE`/`RESPONSE`, `TERMINAL_LIST`/`RESPONSE`, `TERMINAL_CLOSE`, `TERMINAL_RESPAWN`/`RESPONSE` (keeps `terminal_id`, increments `incarnation`), `TERMINAL_SIGNAL`, `TERMINAL_WAIT`/`RESPONSE`, `TERMINAL_STATE_CHANGED` (push).
- **Subscriptions (`0x0201..=0x0205`)**: `SUBSCRIBE`/`RESPONSE` (priority `High`/`Normal`/`Low`/`Paused`, `max_fps`, flags `REQUEST_INITIAL_SNAPSHOT`, `INCLUDE_EVENTS`, `READ_ONLY`, `TAKE_OWNERSHIP`), `UNSUBSCRIBE`, `RESYNC`, `SET_PRIORITY`.
- **Grid Frames (`0x0301..=0x0302`)**: `GRID_SNAPSHOT` (atomic full grid, mandatory on initial frame, resize, screen buffer switch, respawn, or laggard resync) and `GRID_UPDATE` (dirty rows carrying `base_seq` and `frame_seq > base_seq` to support coalescing without gaps).
- **`GridRow` encoding**: Deterministic RLE + style reuse (`row_flags: u8` for `WRAPPED`, `DOUBLE_WIDTH`, `DOUBLE_HEIGHT_*`; per-entry `cell_header` encoding `CellWidth` (`Normal`, `Wide`, `SpacerTail`, `SpacerHead`), content kind (`Empty`, `AsciiByte`, `UnicodeScalar`, `Grapheme`), `reuse_prev_style` / `default_style`, and optional `repeat: u16`; inline `CellStyle` with `Default`/`Indexed`/`Rgb` colors, SGR `wire_attrs`, optional `underline_color`, optional `hyperlink_id`). Sum of repeats MUST equal `cols`.
- **Input & Resize (`0x0401..=0x0405`)**: `INPUT_TEXT`, `INPUT_KEY`, `INPUT_PASTE`, `INPUT_RAW`, `RESIZE`.
- **Scrollback (`0x0501..=0x0502`, `CAP_SCROLLBACK`)**: On-demand `SCROLLBACK_GET` (`OffsetFromBottom`, `BeforeLineId`, `FromLineId`) / `SCROLLBACK_PAGE` (`history_epoch`, `earliest_line_id`, `first_line_id`, `truncated_lines`, `ScrollbackPageFlags`: `HAS_MORE_OLDER`, `HISTORY_TRUNCATED`, `ANCHOR_EVICTED`, `ALT_SCREEN_ACTIVE`).
- **Ordered Events & Extended Input (`0x0601..=0x0603`)**: `TERMINAL_EVENT` (`Bell`, `ClipboardSet`, `Progress`, `HyperlinkDefine`, `FocusChanged`, `MouseModeChanged`, `OwnershipChanged`), `INPUT_MOUSE`, `INPUT_FOCUS`. Delivered via monotonic `event_seq` separate from coalesced grid frames; never replayed on `RESYNC` or fresh `SUBSCRIBE`.
- **Metadata (`0x0701..=0x0703`, `CAP_TERMINAL_METADATA`)**: `TERMINAL_DESCRIBE`/`RESPONSE` (`TerminalDetails`: `info`, `cwd`, `shell_pid`, `foreground_pid`, `foreground_comm`, `argv`, sorted `labels`, `owner_connected`, `subscriber_count`) and `TERMINAL_SET_LABELS`.
- **Global Lifecycle Push (`0x0801..=0x0803`, `CAP_LIFECYCLE_EVENTS`)**: `SUBSCRIBE_LIFECYCLE`, `UNSUBSCRIBE_LIFECYCLE`, `LIFECYCLE_EVENT` (`Created`, `Respawned`, `Exited`, `Closed`, `TitleChanged`, `CwdChanged`) with strictly monotonic `seq`.

# Code Quality

## Principles

- Keep `crates/gmux-proto` zero-dependency pure Rust (`std` only) and `crates/gmux-bench-workload` pure `std`
- Respect workspace lints: zero `unsafe` (`unsafe_code = "forbid"`), zero production `.unwrap()` (`clippy::unwrap_used = "warn"`, `-D warnings` in CI)
- Keep `!Send` `libghostty-vt` state isolated inside `gmux-daemon` `LocalSet` shard actors; publish immutable `Arc<CanonicalGrid>` snapshots with pre-encoded row wire bytes across tasks
- Use `clap` as the single source of truth for CLI structure and keep `gmux daemon` and `gmuxd` flags unified
- Bound every queue, frame, staging buffer, scrollback history, and timeout explicitly

## Anti-Patterns

- Adding `unsafe` blocks or bypassing `ghostty-vt` FFI boundaries
- Introducing HexoKit, Grid, tmux, or browser dependencies or leaking UI/layout concepts into Protocol v1 or `gmuxd`
- Mutating existing golden `fixtures/v1/*.hmx` bytes incompatibly or skipping capability gating on new opcodes/events
- Auto-relaunching persisted `manifest.json` commands on daemon boot
- Persisting secrets, `GMUX_EPHEMERAL_ENV` keys, or daemon self-identity env vars (`GMUX_TERMINAL_ID`, `GMUX_INCARNATION`, `GMUX_SOCKET`) in `manifest.json`
- Hand-copying flag tables into `docs/site/skill.md` or shipping CLI changes without updating callers, examples, tests, and release guidance

## Test Strategy

test-alongside

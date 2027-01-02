# gmux Standalone CLI Demo

This standalone demo exercises `gmuxd` and the `gmux` CLI directly with **zero external daemon or `tmux` dependency**.

It demonstrates:
- **Single interactive owner + multiple read-only observers** per terminal (rejecting conflicting interactive attaches and unauthorized writes with `ErrorCode::ReadOnly`)
- **Safe owner-only PTY & VT resize** (`80x24` -> `100x30` via real `SIGWINCH`), propagating updated dimensions cleanly to all viewers
- **Interactive shell + real terminal editor (`vim` or `nano`)** receiving UTF-8 text, special keys (`Enter`, `Backspace`, `Escape`), keyboard modifiers (`Ctrl-C`), and bounded bracketed paste
- **Programmatic `send`, `capture`, and `wait`** targeting detached terminals while another terminal stays interactively focused and a noisy sibling continuously floods truecolor ANSI output
- **Clean detach (`Ctrl-]` / `gmux detach`) and reattach** with zero implicit input replay and zero-leak teardown

---

## Quick Run

### Automated Reproducible Run (works headlessly & in CI)

```bash
./scripts/demo-cli.sh
```

### Interactive TTY Run

```bash
./scripts/demo-cli.sh --interactive
```

In `--interactive` mode, the script starts `gmuxd`, spawns the interactive shell, editor (`vim`/`nano`), and flooding sibling, prints read-only observer and programmatic control commands you can run from a second terminal window, and attaches your TTY to the shell (`Ctrl-]` detaches without killing the terminal).

---

## Step-by-Step Walkthrough

1. **Start the standalone daemon & ping:**
   ```bash
   gmux daemon --state-dir /tmp/gmux-demo --default-fps 60 &
   gmux --socket /tmp/gmux-demo/gmux.sock ping
   ```

2. **Create 3 live terminals (shell, editor, flooding sibling):**
   ```bash
   gmux --socket /tmp/gmux-demo/gmux.sock create --cols 80 --rows 24 --env "PS1=demo$ " -- /bin/sh -i
   gmux --socket /tmp/gmux-demo/gmux.sock create --cols 80 --rows 24 -- vim -u NONE -N -n /tmp/gmux-demo/notes.txt
   gmux --socket /tmp/gmux-demo/gmux.sock create --cols 80 --rows 24 -- /bin/sh -c 'i=0; while :; do i=$((i+1)); printf "\033[38;2;255;140;40mFLOOD_LINE_%06d\033[0m\r\n" "$i"; done'
   gmux --socket /tmp/gmux-demo/gmux.sock list
   ```

3. **Interactive ownership, read-only observer, and safe owner-only resize:**
   - Attach one interactive owner (`gmux attach 1001`) and one read-only observer (`gmux attach --read-only 1001`).
   - A second interactive `gmux attach 1001` and programmatic `gmux send 1001 ...` are rejected with `ErrorCode::ReadOnly`.
   - Resizing the owner's TTY from `80x24` to `100x30` sends `SIGWINCH` to the PTY and propagates an atomic `100x30` `GRID_SNAPSHOT` to all viewers (`stty size` reports `30 100`).

4. **Drive detached `vim`/`nano` while `1001` stays focused and `1003` floods:**
   ```bash
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 --key i
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 "gmux Standalone Demo: café 漢字" --enter
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 "EditXX" --key Backspace --key Backspace
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 "_Verified" --enter
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 --paste $'Pasted Line 1\nPasted Line 2 🚀'
   gmux --socket /tmp/gmux-demo/gmux.sock wait 1002 --text "Pasted Line 2" --timeout-ms 5000
   gmux --socket /tmp/gmux-demo/gmux.sock capture 1002
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 --key Escape
   gmux --socket /tmp/gmux-demo/gmux.sock send 1002 ":wq" --enter
   gmux --socket /tmp/gmux-demo/gmux.sock wait 1002 --timeout-ms 5000 --json
   ```

5. **Detach (`Ctrl-]`), programmatic control on detached shell, and reattach:**
   - Pressing `Ctrl-]` (or running `gmux detach 1001`) releases interactive ownership while keeping the shell alive.
   - `gmux send 1001 --key ctrl-c` interrupts a foreground `sleep 30`, and `gmux attach 1001` reattaches cleanly with zero implicit input replay.

6. **Inspect flooding sibling & clean teardown:**
   - `gmux capture 1003` shows continuous uninterrupted output (>150k lines) while input stayed responsive.
   - `gmux close --force` closes all terminals and `SIGTERM` to `gmuxd` reaps all children and unlinks the Unix socket.

---

## Sample Observed Output (`./scripts/demo-cli.sh`)

```text
========================================================================
 gmux Standalone CLI Demo (standalone, zero tmux)
 State dir : /tmp/gmux-cli-demo.2zowMe
 Editor    : vim
========================================================================

==> [1/7] Starting standalone gmux daemon...
pong server=gmuxd version=1 rtt_us=223

==> [2/7] Creating interactive shell, vim editor, and flooding sibling...
ID         INC   STATE                SIZE       TITLE
1001       1     running              80x24      
1002       1     running              80x24      
1003       1     running              80x24      

==> [3/7] Interactive ownership, read-only observer, and safe owner-only resize (80x24 -> 100x30)...
  [OK] Second interactive attach to shell 1001 rejected (single interactive owner)
  [OK] Programmatic send to focused shell 1001 rejected (ReadOnly)
  [OK] Owner SIGWINCH resize verified: cols=100 rows=30 screen=normal

==> [4/7] Driving detached vim (1002) with UTF-8, special keys & bracketed paste while 1001 stays focused & 1003 floods...
--- Live read-only capture of vim (1002) before saving ---
gmux Standalone Demo: café 漢字
Edit_Verified
Pasted Line 1
Pasted Line 2 🚀
~
~
--------------------------------------------------------------------
  [OK] Editor exited cleanly: { "ok": true, "result": { "terminal_id": 1002, "incarnation": 1, "status": "exited", "exit_code": 0, "signal": null } }
--- Saved file (/tmp/gmux-cli-demo.2zowMe/notes.txt) ---
gmux Standalone Demo: café 漢字
Edit_Verified
Pasted Line 1
Pasted Line 2 🚀
--------------------------------

==> [5/7] Detaching interactive owner via Ctrl-] and verifying zero-replay reattach + detached send/wait...
  [OK] Detached via Ctrl-], drove detached shell with send/wait/Ctrl-C, and reattached cleanly

==> [6/7] Capturing live flooding sibling (1003) to confirm uninterrupted high-rate output...
FLOOD_LINE_154367
FLOOD_LINE_154368
FLOOD_LINE_154369

==> [7/7] Closing all terminals and stopping daemon cleanly...

STANDALONE GMUX CLI DEMO PASSED CLEANLY.
```

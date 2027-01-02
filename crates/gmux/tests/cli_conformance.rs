//! End-to-end CLI conformance tests for `gmux`:
//! - Standardized `--json` success & error envelopes across all 10 verbs
//! - Exit-code classification (`2` usage vs `1` operational vs `124` wait timeout)
//! - Global `-q`/`--quiet`, aliases (`new`, `ls`, `rm`), `last = true` (`--`), empty `list` stdout,
//!   `capture --ansi --json` rejection, and `wait --help` exit-124 documentation
//! - Standalone vs Grid-managed vs mixed vs uncertain-ownership `gmux update` isolation

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use gmux_daemon::{spawn_daemon, DaemonConfig};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("gmux-test-{prefix}-{pid}-{id}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn gmux_bin() -> &'static str {
    env!("CARGO_BIN_EXE_gmux")
}

fn run_gmux(sock: &Path, args: &[&str]) -> Output {
    Command::new(gmux_bin())
        .arg("--socket")
        .arg(sock)
        .args(args)
        .output()
        .expect("failed to execute gmux binary")
}

fn parse_json(out: &Output) -> serde_json::Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout was not valid JSON ({e}):\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn make_executable(path: &Path) {
    let mut perms = fs::metadata(path).expect("stat script").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod +x");
}

#[test]
fn json_envelopes_aliases_quiet_empty_list_and_exit_codes() {
    let tmp = TempDirGuard::new("cli-json");
    let sock = tmp.path().join("gmux.sock");
    let mut cfg = DaemonConfig::new(sock.clone());
    cfg.manifest_path = Some(tmp.path().join("manifest.json"));
    let daemon = spawn_daemon(cfg).expect("spawn isolated gmuxd");

    // 1. Empty `list` emits zero bytes on stdout (not `(no terminals)`).
    let empty_list = run_gmux(&sock, &["list"]);
    assert!(empty_list.status.success());
    assert!(
        empty_list.stdout.is_empty(),
        "empty list must emit 0 bytes on stdout, got: {:?}",
        String::from_utf8_lossy(&empty_list.stdout)
    );
    assert!(empty_list.stderr.is_empty());

    // `ls --json` alias emits `{"ok": true, "result": []}`.
    let empty_ls_json = run_gmux(&sock, &["ls", "--json"]);
    assert!(empty_ls_json.status.success());
    let doc = parse_json(&empty_ls_json);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"], serde_json::json!([]));

    // 2. `ping --json` + `-q ping`.
    let ping_json = run_gmux(&sock, &["ping", "--json"]);
    assert!(ping_json.status.success());
    let doc = parse_json(&ping_json);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["pong"], serde_json::json!(true));
    assert_eq!(doc["result"]["server"], serde_json::json!("gmuxd"));

    let ping_quiet = run_gmux(&sock, &["-q", "ping"]);
    assert!(ping_quiet.status.success());
    assert!(
        ping_quiet.stdout.is_empty(),
        "quiet ping should suppress human pong line"
    );

    // 3. `create` / `new` requires `--` before child command args (`last = true`).
    let missing_sep = run_gmux(&sock, &["create", "/bin/sh"]);
    assert_eq!(
        missing_sep.status.code(),
        Some(2),
        "create without `--` before command must exit 2"
    );

    // Create via `new` alias with `--json`.
    let created = run_gmux(
        &sock,
        &[
            "new",
            "--cols",
            "80",
            "--rows",
            "24",
            "--json",
            "--",
            "/bin/sh",
            "-c",
            "stty -echo 2>/dev/null; echo READY_LINE; exec cat",
        ],
    );
    assert!(
        created.status.success(),
        "new --json failed: {}",
        String::from_utf8_lossy(&created.stderr)
    );
    let doc = parse_json(&created);
    assert_eq!(doc["ok"], serde_json::json!(true));
    let tid = doc["result"]["terminal_id"]
        .as_u64()
        .expect("terminal_id in create result");
    let tid_s = tid.to_string();

    // 4. `list` vs `-q list`: quiet omits table header, keeps row data.
    let list_normal = run_gmux(&sock, &["list"]);
    assert!(list_normal.status.success());
    let normal_str = String::from_utf8(list_normal.stdout).expect("utf8");
    assert!(normal_str.starts_with("ID "));
    assert!(normal_str.contains(&tid_s));

    let list_quiet = run_gmux(&sock, &["-q", "list"]);
    assert!(list_quiet.status.success());
    let quiet_str = String::from_utf8(list_quiet.stdout).expect("utf8");
    assert!(
        !quiet_str.contains("ID "),
        "quiet list should omit table header, got: {quiet_str}"
    );
    assert!(quiet_str.contains(&tid_s));

    // 5. `wait --text --json` success + `wait --text --json` timeout (exit 124).
    let wait_ready = run_gmux(
        &sock,
        &[
            "wait",
            &tid_s,
            "--text",
            "READY_LINE",
            "--timeout-ms",
            "4000",
            "--json",
        ],
    );
    assert!(wait_ready.status.success());
    let doc = parse_json(&wait_ready);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["status"], serde_json::json!("matched"));
    assert_eq!(doc["result"]["matched"], serde_json::json!(true));

    let wait_timeout = run_gmux(
        &sock,
        &[
            "wait",
            &tid_s,
            "--text",
            "WILL_NEVER_APPEAR_XYZ",
            "--timeout-ms",
            "120",
            "--json",
        ],
    );
    assert_eq!(
        wait_timeout.status.code(),
        Some(124),
        "wait --text timeout must exit 124"
    );
    let doc = parse_json(&wait_timeout);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["result"]["status"], serde_json::json!("timed_out"));
    assert_eq!(doc["error"]["code"], serde_json::json!("timeout"));

    // 6. `send --json` success + empty `send --json` usage error (exit 2).
    let empty_send = run_gmux(&sock, &["send", &tid_s, "--json"]);
    assert_eq!(empty_send.status.code(), Some(2));
    let doc = parse_json(&empty_send);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["error"]["code"], serde_json::json!("usage"));

    let sent = run_gmux(
        &sock,
        &["send", &tid_s, "HELLO_ENVELOPE", "--enter", "--json"],
    );
    assert!(sent.status.success());
    let doc = parse_json(&sent);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["terminal_id"], serde_json::json!(tid));
    assert_eq!(doc["result"]["sent"], serde_json::json!(true));

    // Wait for echoed line then verify `capture --json` and `capture --ansi --json` conflict.
    let wait_echo = run_gmux(
        &sock,
        &[
            "wait",
            &tid_s,
            "--text",
            "HELLO_ENVELOPE",
            "--timeout-ms",
            "4000",
        ],
    );
    assert!(wait_echo.status.success());

    let cap = run_gmux(&sock, &["capture", &tid_s, "--json"]);
    assert!(cap.status.success());
    let doc = parse_json(&cap);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert!(doc["result"]["text"]
        .as_str()
        .unwrap_or("")
        .contains("HELLO_ENVELOPE"));

    let bad_cap = run_gmux(&sock, &["capture", &tid_s, "--ansi", "--json"]);
    assert_eq!(
        bad_cap.status.code(),
        Some(2),
        "capture --ansi --json must exit 2"
    );
    let doc = parse_json(&bad_cap);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["error"]["code"], serde_json::json!("usage"));

    // 7. `detach --json`.
    let det = run_gmux(&sock, &["detach", &tid_s, "--json"]);
    assert!(det.status.success());
    let doc = parse_json(&det);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["terminal_id"], serde_json::json!(tid));
    assert_eq!(doc["result"]["detached_clients"], serde_json::json!(0));
    assert_eq!(doc["result"]["state"], serde_json::json!("running"));

    // 8. `signal --json` (invalid signal exits 2, valid TERM exits 0).
    let bad_sig = run_gmux(&sock, &["signal", &tid_s, "NOTASIG", "--json"]);
    assert_eq!(bad_sig.status.code(), Some(2));
    let doc = parse_json(&bad_sig);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["error"]["code"], serde_json::json!("usage"));

    let sig = run_gmux(&sock, &["signal", &tid_s, "TERM", "--json"]);
    assert!(sig.status.success());
    let doc = parse_json(&sig);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["signal"], serde_json::json!("TERM"));

    let waited = run_gmux(&sock, &["wait", &tid_s, "--timeout-ms", "4000", "--json"]);
    assert!(waited.status.success());
    let doc = parse_json(&waited);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["status"], serde_json::json!("exited"));

    // 9. `respawn --json` (requires `--` before override command; succeeds with `--`).
    let bad_respawn = run_gmux(&sock, &["respawn", &tid_s, "/bin/sh"]);
    assert_eq!(bad_respawn.status.code(), Some(2));

    let respawned = run_gmux(
        &sock,
        &["respawn", &tid_s, "--json", "--", "/bin/sh", "-c", "exit 0"],
    );
    assert!(respawned.status.success());
    let doc = parse_json(&respawned);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["incarnation"], serde_json::json!(2));

    // 10. `close` via `rm` alias with `--json`, plus operational error envelope on missing terminal.
    let closed = run_gmux(&sock, &["rm", &tid_s, "--force", "--json"]);
    assert!(closed.status.success());
    let doc = parse_json(&closed);
    assert_eq!(doc["ok"], serde_json::json!(true));
    assert_eq!(doc["result"]["terminal_id"], serde_json::json!(tid));
    assert_eq!(doc["result"]["force"], serde_json::json!(true));
    assert_eq!(doc["result"]["closed"], serde_json::json!(true));

    let missing_close = run_gmux(&sock, &["close", "999999", "--json"]);
    assert_eq!(missing_close.status.code(), Some(1));
    let doc = parse_json(&missing_close);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["error"]["code"], serde_json::json!("operational"));

    // Operational error when socket does not exist.
    let dead_sock = tmp.path().join("does-not-exist.sock");
    let dead_ping = run_gmux(&dead_sock, &["ping", "--json"]);
    assert_eq!(dead_ping.status.code(), Some(1));
    let doc = parse_json(&dead_ping);
    assert_eq!(doc["ok"], serde_json::json!(false));
    assert_eq!(doc["error"]["code"], serde_json::json!("operational"));

    // Verify `wait --help` explicitly documents exit 124 timeout.
    let wait_help = Command::new(gmux_bin())
        .args(["wait", "--help"])
        .output()
        .expect("gmux wait --help");
    assert!(wait_help.status.success());
    let wait_help_str = String::from_utf8(wait_help.stdout).expect("utf8");
    assert!(
        wait_help_str.contains("124"),
        "wait --help must document exit code 124 timeout, got:\n{wait_help_str}"
    );

    daemon.shutdown();
}

#[test]
fn update_standalone_grid_managed_mixed_and_uncertain_installations() {
    let tmp = TempDirGuard::new("update-isolation");
    let home = tmp.path().join("home");
    let xdg_data = tmp.path().join("xdg-data");
    let xdg_cache = tmp.path().join("xdg-cache");
    let fake_bin = tmp.path().join("fake-bin");
    let shll_log = tmp.path().join("shll.log");

    fs::create_dir_all(&home).expect("create home");
    fs::create_dir_all(&fake_bin).expect("create fake-bin");

    // Fake `shll` script that logs invocations and exits 0 (no network, prompt-free).
    let fake_shll = fake_bin.join("shll");
    fs::write(
        &fake_shll,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\necho \"fake-shll: updated $*\"\nexit 0\n",
            shll_log.display()
        ),
    )
    .expect("write fake shll");
    make_executable(&fake_shll);

    // Prepare BOTH installations simultaneously (mixed installation host):
    // A) Standalone shll-managed layout: <xdg_data>/shll/libexec/gmux/0.1.4/{gmux,gmuxd} + <xdg_data>/shll/bin/gmux
    let shll_ver_dir = xdg_data.join("shll/libexec/gmux/0.1.4");
    let shll_bin_dir = xdg_data.join("shll/bin");
    fs::create_dir_all(&shll_ver_dir).expect("create shll libexec dir");
    fs::create_dir_all(&shll_bin_dir).expect("create shll bin dir");
    let shll_gmux_real = shll_ver_dir.join("gmux");
    fs::copy(gmux_bin(), &shll_gmux_real).expect("copy gmux to shll libexec");
    let shll_gmux_link = shll_bin_dir.join("gmux");
    symlink(&shll_gmux_real, &shll_gmux_link).expect("symlink shll/bin/gmux");

    // B) Grid-managed pinned layout: <xdg_cache>/grid/gmux/0.1.4/bin/{gmux,gmuxd} + pinned-version.env
    let grid_ver_dir = xdg_cache.join("grid/gmux/0.1.4");
    let grid_bin_dir = grid_ver_dir.join("bin");
    fs::create_dir_all(&grid_bin_dir).expect("create grid bin dir");
    let grid_gmux = grid_bin_dir.join("gmux");
    let grid_gmuxd = grid_bin_dir.join("gmuxd");
    let grid_pin = grid_ver_dir.join("pinned-version.env");
    fs::copy(gmux_bin(), &grid_gmux).expect("copy gmux to grid cache");
    fs::write(&grid_gmuxd, b"GRID-PINNED-GMUXD-BYTES").expect("write grid gmuxd sentinel");
    fs::write(
        &grid_pin,
        b"GMUX_VERSION=0.1.4\nSHA256_LINUX_AMD64=deadbeef\n",
    )
    .expect("write pinned-version.env");

    let grid_gmux_before = fs::read(&grid_gmux).expect("read grid gmux");
    let grid_gmuxd_before = fs::read(&grid_gmuxd).expect("read grid gmuxd");
    let grid_pin_before = fs::read(&grid_pin).expect("read grid pin");

    let path_env = format!("{}:/usr/bin:/bin", fake_bin.display());

    // Case 1: Grid-managed binary invoked directly -> MUST NOT invoke `shll`, MUST explain Grid upgrade, exit 0.
    let grid_out = Command::new(&grid_gmux)
        .args(["update", "--skip-brew-update"])
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_CACHE_HOME", &xdg_cache)
        .env("PATH", &path_env)
        .env_remove("GRID_GMUX_CACHE_DIR")
        .output()
        .expect("run grid-managed gmux update");
    assert!(
        grid_out.status.success(),
        "grid-managed gmux update should exit 0, stderr: {}",
        String::from_utf8_lossy(&grid_out.stderr)
    );
    let grid_stdout = String::from_utf8(grid_out.stdout).expect("utf8");
    assert!(
        grid_stdout.contains("managed by Grid") && grid_stdout.contains("grid update"),
        "expected clear Grid upgrade guidance, got:\n{grid_stdout}"
    );
    assert!(
        !shll_log.exists(),
        "Grid-managed gmux update MUST NOT delegate to shll"
    );

    // Case 2: Standalone shll-managed binary on the same mixed host -> delegates ONLY `shll update gmux`,
    // accepts `--skip-brew-update` no-op, and leaves Grid's pinned pair + checksums byte-identical!
    let shll_out = Command::new(&shll_gmux_link)
        .args(["update", "--skip-brew-update"])
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_CACHE_HOME", &xdg_cache)
        .env("PATH", &path_env)
        .env_remove("GRID_GMUX_CACHE_DIR")
        .output()
        .expect("run shll-managed gmux update");
    assert!(
        shll_out.status.success(),
        "standalone shll-managed gmux update failed: {}",
        String::from_utf8_lossy(&shll_out.stderr)
    );
    let log_content = fs::read_to_string(&shll_log).expect("shll log must exist");
    assert_eq!(
        log_content.trim(),
        "update gmux",
        "expected exact delegation `shll update gmux`, got: {log_content:?}"
    );

    // Verify Grid-managed pair and pin file are 100% unchanged byte-for-byte.
    assert_eq!(
        fs::read(&grid_gmux).expect("read grid gmux"),
        grid_gmux_before
    );
    assert_eq!(
        fs::read(&grid_gmuxd).expect("read grid gmuxd"),
        grid_gmuxd_before
    );
    assert_eq!(fs::read(&grid_pin).expect("read grid pin"), grid_pin_before);

    // Case 3: Uncertain ownership — standalone custom path AND a shll/bin symlink pointing outside shll ->
    // MUST NOT invoke `shll`, prints clean degradation message, exits 0.
    let _ = fs::remove_file(&shll_log);
    let custom_dir = tmp.path().join("custom-bin");
    fs::create_dir_all(&custom_dir).expect("create custom dir");
    let custom_gmux = custom_dir.join("gmux");
    fs::copy(gmux_bin(), &custom_gmux).expect("copy gmux to custom dir");

    let uncertain_out = Command::new(&custom_gmux)
        .arg("update")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_CACHE_HOME", &xdg_cache)
        .env("PATH", &path_env)
        .env_remove("GRID_GMUX_CACHE_DIR")
        .output()
        .expect("run unmanaged gmux update");
    assert!(uncertain_out.status.success());
    let uncertain_stdout = String::from_utf8(uncertain_out.stdout).expect("utf8");
    assert!(
        uncertain_stdout.contains("not installed via shll or Homebrew"),
        "expected unmanaged degradation message, got:\n{uncertain_stdout}"
    );
    assert!(
        !shll_log.exists(),
        "unmanaged gmux update MUST NOT delegate to shll"
    );

    // Case 4: Cross-symlink inside shll/bin pointing to Grid-managed copy -> caught as GridManaged, never delegated!
    let sneaky_link = shll_bin_dir.join("gmux-grid-link");
    symlink(&grid_gmux, &sneaky_link).expect("create cross-symlink");
    let sneaky_out = Command::new(&sneaky_link)
        .arg("update")
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .env("XDG_CACHE_HOME", &xdg_cache)
        .env("PATH", &path_env)
        .env_remove("GRID_GMUX_CACHE_DIR")
        .output()
        .expect("run cross-symlink gmux update");
    assert!(sneaky_out.status.success());
    let sneaky_stdout = String::from_utf8(sneaky_out.stdout).expect("utf8");
    assert!(
        sneaky_stdout.contains("managed by Grid"),
        "symlink targeting Grid-managed binary must be caught as Grid-managed, got:\n{sneaky_stdout}"
    );
    assert!(
        !shll_log.exists(),
        "cross-symlink to Grid copy MUST NOT delegate to shll"
    );

    // Case 5: `gmux update --help` advertises `--skip-brew-update`.
    let upd_help = Command::new(gmux_bin())
        .args(["update", "--help"])
        .output()
        .expect("gmux update --help");
    assert!(upd_help.status.success());
    let upd_help_str = String::from_utf8(upd_help.stdout).expect("utf8");
    assert!(
        upd_help_str.contains("--skip-brew-update"),
        "gmux update --help must advertise --skip-brew-update"
    );
}

use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn gmuxd_version_flag_conforms_to_shll_standard() {
    let bin = env!("CARGO_BIN_EXE_gmuxd");
    let expected = format!("gmuxd version v{}", env!("CARGO_PKG_VERSION"));

    for flag in ["--version", "-V"] {
        let start = Instant::now();
        let output = Command::new(bin)
            .arg(flag)
            .env("GMUX_SOCKET", "/nonexistent/gmuxd-version-test.sock")
            .env("GMUX_MANIFEST", "/nonexistent/gmuxd-version-test.json")
            .output()
            .expect("failed to execute gmuxd binary");
        let elapsed = start.elapsed();

        assert!(
            output.status.success(),
            "gmuxd {flag} exited with {:?}; stderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "gmuxd {flag} exceeded 2s budget: {elapsed:?}"
        );
        assert!(
            output.stderr.is_empty(),
            "gmuxd {flag} wrote unexpected stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8(output.stdout).expect("stdout must be valid UTF-8");
        let first_non_empty = stdout
            .lines()
            .find(|line| !line.trim().is_empty())
            .expect("stdout must contain a non-empty version line");
        assert_eq!(
            first_non_empty, expected,
            "gmuxd {flag} first non-empty line did not match shll version contract"
        );
    }
}

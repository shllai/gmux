use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn gmux_version_flag_conforms_to_shll_standard() {
    let bin = env!("CARGO_BIN_EXE_gmux");
    let expected = format!("gmux version v{}", env!("CARGO_PKG_VERSION"));

    for flag in ["--version", "-V"] {
        let start = Instant::now();
        let output = Command::new(bin)
            .arg(flag)
            .env("GMUX_SOCKET", "/nonexistent/gmux-version-test.sock")
            .output()
            .expect("failed to execute gmux binary");
        let elapsed = start.elapsed();

        assert!(
            output.status.success(),
            "gmux {flag} exited with {:?}; stderr: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "gmux {flag} exceeded 2s budget: {elapsed:?}"
        );
        assert!(
            output.stderr.is_empty(),
            "gmux {flag} wrote unexpected stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let stdout = String::from_utf8(output.stdout).expect("stdout must be valid UTF-8");
        let first_non_empty = stdout
            .lines()
            .find(|line| !line.trim().is_empty())
            .expect("stdout must contain a non-empty version line");
        assert_eq!(
            first_non_empty, expected,
            "gmux {flag} first non-empty line did not match shll version contract"
        );
    }
}

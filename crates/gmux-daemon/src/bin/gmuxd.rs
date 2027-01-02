use std::process::ExitCode;

use clap::Parser;
use gmux_daemon::{run_daemon_foreground, GmuxdCli};

fn main() -> ExitCode {
    let cli = GmuxdCli::parse();
    let cfg = cli.into_config();

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("gmuxd: failed to create Tokio runtime: {err}");
            return ExitCode::FAILURE;
        }
    };

    match rt.block_on(run_daemon_foreground(cfg)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("gmuxd: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    #[test]
    fn parse_version_flags_exit_without_starting_daemon() {
        let expected = format!("gmuxd version v{}\n", env!("CARGO_PKG_VERSION"));
        for flag in ["--version", "-V"] {
            let err = GmuxdCli::try_parse_from(["gmuxd", flag]).expect_err("version should exit");
            assert_eq!(err.kind(), ErrorKind::DisplayVersion);
            assert_eq!(err.to_string(), expected);
        }
    }

    #[test]
    fn parse_equals_style_flags_and_all_daemon_options() {
        let parsed = GmuxdCli::try_parse_from([
            "gmuxd",
            "--socket=/tmp/test.sock",
            "--manifest=/tmp/manifest.json",
            "--state-dir=/tmp/state",
            "--max-frame-payload=65536",
            "--default-fps=30",
            "--shards=4",
            "--max-scrollback-lines=5000",
            "--max-scrollback-bytes=8388608",
            "--metrics-path=/tmp/metrics.json",
            "--per-client-staging-bytes=1048576",
            "--total-staging-bytes=4194304",
            "--stalled-timeout-ms=2500",
            "--manifest-exclude-env=SECRET_*",
            "--manifest-exclude-env=TOKEN",
        ])
        .expect("equals-style flags should parse");
        let cfg = parsed.into_config();
        assert_eq!(cfg.socket_path, std::path::PathBuf::from("/tmp/test.sock"));
        assert_eq!(
            cfg.manifest_path,
            Some(std::path::PathBuf::from("/tmp/manifest.json"))
        );
        assert_eq!(cfg.max_frame_payload_len, 65536);
        assert_eq!(cfg.default_fps, 30);
        assert_eq!(cfg.num_shards, 4);
        assert_eq!(cfg.scrollback_limits.max_lines, Some(5000));
        assert_eq!(cfg.scrollback_limits.max_bytes, 8_388_608);
        assert_eq!(
            cfg.metrics_path,
            Some(std::path::PathBuf::from("/tmp/metrics.json"))
        );
        assert_eq!(cfg.backpressure.per_client_staging_limit_bytes, 1_048_576);
        assert_eq!(cfg.backpressure.total_staging_limit_bytes, 4_194_304);
        assert_eq!(
            cfg.backpressure.stalled_writer_timeout,
            std::time::Duration::from_millis(2500)
        );
        assert_eq!(cfg.manifest_exclude_env, vec!["SECRET_*", "TOKEN"]);
    }
}

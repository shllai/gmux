//! Shared clap argument definitions for `gmuxd` and `gmux daemon`.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Parser};

use crate::{default_manifest_path, default_socket_path, DaemonConfig};

/// Shared daemon configuration flags accepted by both `gmuxd` and `gmux daemon`.
#[derive(Args, Debug, Clone, PartialEq, Eq)]
pub struct DaemonArgs {
    /// Plain-JSON restorable manifest path
    #[arg(long, env = "GMUX_MANIFEST", value_name = "PATH")]
    pub manifest: Option<PathBuf>,

    /// Disable manifest persistence (ephemeral daemon)
    #[arg(long)]
    pub no_manifest: bool,

    /// Store both gmux.sock and manifest.json in this directory
    #[arg(long, value_name = "DIR")]
    pub state_dir: Option<PathBuf>,

    /// Negotiable wire frame payload ceiling in bytes (16384..=1048576, default 262144)
    #[arg(long, value_name = "BYTES")]
    pub max_frame_payload: Option<u32>,

    /// Default subscriber FPS cap
    #[arg(long, default_value_t = 60, value_name = "N")]
    pub default_fps: u16,

    /// Number of !Send libghostty-vt worker shards
    #[arg(long, value_name = "N")]
    pub shards: Option<usize>,

    /// Maximum scrollback lines per terminal (default 10000)
    #[arg(long, value_name = "N")]
    pub max_scrollback_lines: Option<usize>,

    /// Maximum scrollback memory in bytes per terminal (default 16 MiB)
    #[arg(long, value_name = "BYTES")]
    pub max_scrollback_bytes: Option<usize>,

    /// Write scheduler & queue-peak JSON metrics on SIGUSR1 / shutdown
    #[arg(long, value_name = "PATH")]
    pub metrics_path: Option<PathBuf>,

    /// Per-client outbound staging byte ceiling
    #[arg(long, value_name = "BYTES")]
    pub per_client_staging_bytes: Option<usize>,

    /// Daemon-wide outbound staging byte ceiling
    #[arg(long, value_name = "BYTES")]
    pub total_staging_bytes: Option<usize>,

    /// Disconnect stalled readers after <MS> unwritable milliseconds
    #[arg(long, value_name = "MS")]
    pub stalled_timeout_ms: Option<u64>,

    /// Exclude env name or prefix (e.g. FOO*) from manifest (repeatable)
    #[arg(long = "manifest-exclude-env", value_name = "PATTERN")]
    pub manifest_exclude_env: Vec<String>,
}

impl DaemonArgs {
    /// Convert parsed CLI arguments and an optional `--socket` override into a [`DaemonConfig`].
    pub fn into_config(self, socket: Option<PathBuf>) -> DaemonConfig {
        let socket_path = socket
            .or_else(|| self.state_dir.as_ref().map(|d| d.join("gmux.sock")))
            .unwrap_or_else(default_socket_path);

        let manifest_path = if self.no_manifest {
            None
        } else {
            Some(
                self.manifest
                    .or_else(|| self.state_dir.as_ref().map(|d| d.join("manifest.json")))
                    .unwrap_or_else(default_manifest_path),
            )
        };

        let mut cfg = DaemonConfig::new(socket_path);
        cfg.manifest_path = manifest_path;
        if let Some(m) = self.max_frame_payload {
            cfg.max_frame_payload_len = m;
        }
        cfg.default_fps = self.default_fps.max(1);
        if let Some(s) = self.shards {
            cfg.num_shards = s.max(1);
        }
        if let Some(lines) = self.max_scrollback_lines {
            cfg.scrollback_limits.max_lines = Some(lines);
        }
        if let Some(bytes) = self.max_scrollback_bytes {
            cfg.scrollback_limits.max_bytes = bytes;
        }
        cfg.metrics_path = self.metrics_path;
        if let Some(bytes) = self.per_client_staging_bytes {
            cfg.backpressure.per_client_staging_limit_bytes = bytes;
        }
        if let Some(bytes) = self.total_staging_bytes {
            cfg.backpressure.total_staging_limit_bytes = bytes;
        }
        if let Some(ms) = self.stalled_timeout_ms {
            cfg.backpressure.stalled_writer_timeout = Duration::from_millis(ms.max(50));
        }
        cfg.manifest_exclude_env = self
            .manifest_exclude_env
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect();
        cfg
    }
}

/// Top-level CLI parser for the standalone `gmuxd` binary.
#[derive(Parser, Debug, Clone)]
#[command(
    name = "gmuxd",
    version = concat!("version v", env!("CARGO_PKG_VERSION")),
    about = "Standalone gmux terminal multiplexer daemon"
)]
pub struct GmuxdCli {
    /// Path to the gmuxd Unix domain socket
    #[arg(long, env = "GMUX_SOCKET", value_name = "PATH")]
    pub socket: Option<PathBuf>,

    #[command(flatten)]
    pub daemon: DaemonArgs,
}

impl GmuxdCli {
    pub fn into_config(self) -> DaemonConfig {
        self.daemon.into_config(self.socket)
    }
}

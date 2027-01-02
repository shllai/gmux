//! Command-line interface definition and execution for `gmux`.

use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{CommandFactory, Parser, Subcommand};
use gmux_daemon::{run_daemon_foreground, DaemonArgs, LABEL_ENV_PREFIX};
use gmux_proto::{
    CursorShape, Incarnation, KeyCode, KeyEventKind, Modifiers, ScreenKind, SignalKind, TerminalId,
    TerminalInfo, TerminalState, WaitStatus,
};
use serde::Serialize;

use crate::attach::{detach_local_clients, parse_detach_key, run_attach, AttachOptions};
use crate::help_dump::build_help_dump;
use crate::skill::{write_skill, SkillError};
use crate::update::{run_update, UpdateEnv};
use crate::{parse_hex_bytes, parse_key_spec, GmuxClient, WaitTextOutcome};

/// Typed CLI error separating usage/validation errors (exit 2) from operational failures (exit 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// Invalid arguments, conflicting flags, malformed values, or unknown skill topic (exit 2).
    Usage(String),
    /// Daemon/socket/protocol/I/O/runtime failure (exit 1).
    Operational(String),
}

impl CliError {
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Usage(_) => ExitCode::from(2),
            Self::Operational(_) => ExitCode::FAILURE,
        }
    }

    pub fn envelope_code(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Operational(_) => "operational",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Usage(msg) | Self::Operational(msg) => msg,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for CliError {}

#[derive(Parser, Debug)]
#[command(
    name = "gmux",
    version = concat!("version v", env!("CARGO_PKG_VERSION")),
    about = "Standalone Rust terminal multiplexer CLI"
)]
pub struct Cli {
    /// Path to the gmuxd Unix domain socket
    #[arg(long, env = "GMUX_SOCKET", global = true, value_name = "PATH")]
    pub socket: Option<PathBuf>,

    /// Suppress non-essential status/chatter output (data and errors still print)
    #[arg(short, long, global = true)]
    pub quiet: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Run the standalone gmux daemon in the foreground
    Daemon(DaemonArgs),

    /// Create a new terminal running a command or default shell
    #[command(visible_alias = "new")]
    Create {
        #[arg(long, default_value_t = 80)]
        cols: u16,
        #[arg(long, default_value_t = 24)]
        rows: u16,
        #[arg(long)]
        cwd: Option<String>,
        /// Environment variables (KEY=VALUE), repeatable
        #[arg(long = "env", value_name = "KEY=VALUE")]
        envs: Vec<String>,
        /// Optional manifest string labels (KEY=VALUE), repeatable
        #[arg(long = "label", value_name = "KEY=VALUE")]
        labels: Vec<String>,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
        /// Command and arguments after `--` (defaults to $SHELL or /bin/sh)
        #[arg(last = true, value_name = "COMMAND")]
        command: Vec<String>,
    },

    /// List all running and exited/restorable terminals
    #[command(visible_alias = "ls")]
    List {
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Attach to a live terminal stream (Ctrl-] to detach without killing the terminal)
    Attach {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Require exact incarnation (default: latest)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Detach key (e.g. ctrl-], ctrl-b, none)
        #[arg(long, default_value = "ctrl-]")]
        detach_key: String,
        /// Do not forward stdin to the terminal
        #[arg(long)]
        read_only: bool,
        /// Do not resize remote terminal to local TTY dimensions
        #[arg(long)]
        no_resize: bool,
        /// Subscription FPS cap
        #[arg(long, default_value_t = 60)]
        fps: u16,
        /// Optional maximum frames to receive before detaching cleanly
        #[arg(long)]
        max_frames: Option<u64>,
    },

    /// Cleanly detach local gmux attach client(s) from a terminal while keeping it alive
    Detach {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Send a POSIX signal to a running terminal
    Signal {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Signal name (INT, TERM, KILL, HUP, QUIT, STOP, CONT, USR1, USR2) or number
        signal: String,
        /// Require exact incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Send UTF-8 text, special keys/modifiers, or bounded bracketed paste to a detached terminal
    Send {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Optional UTF-8 text to deliver via INPUT_TEXT
        text: Option<String>,
        /// Require exact incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Read UTF-8 text from stdin and deliver via INPUT_TEXT
        #[arg(long)]
        stdin: bool,
        /// Send a special key or modified key via INPUT_KEY (repeatable, e.g. Enter, Escape, ctrl-c, alt-x, shift-tab, Up)
        #[arg(long = "key", value_name = "SPEC")]
        keys: Vec<String>,
        /// Send bounded bracketed paste text via INPUT_PASTE
        #[arg(long)]
        paste: Option<String>,
        /// Read bytes from a file (or `-` for stdin) and send via INPUT_PASTE
        #[arg(long)]
        paste_file: Option<PathBuf>,
        /// Send raw hex-encoded bytes via INPUT_RAW
        #[arg(long)]
        raw_hex: Option<String>,
        /// Append an Enter key press after delivering input
        #[arg(long)]
        enter: bool,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Capture the current visible viewport of a terminal strictly as a read-only observer
    Capture {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Require exact incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Preserve ANSI SGR colors and attributes (mutually exclusive with --json)
        #[arg(long)]
        ansi: bool,
        /// Print machine-readable JSON envelope (grid dimensions, cursor, screen, lines, text)
        #[arg(long)]
        json: bool,
    },

    /// Wait for a terminal process to exit, or for visible screen text to appear (--text)
    #[command(
        after_help = "Exit codes:\n  0    terminal exited (or --text matched)\n  1    operational failure (or terminal exited before --text matched)\n  2    usage/validation error\n  124  timed out waiting for exit or --text"
    )]
    Wait {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Require exact incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Wait as a read-only observer until the visible viewport contains this substring
        #[arg(long)]
        text: Option<String>,
        /// Timeout in milliseconds (0 = poll immediately for exit, omit = wait indefinitely; exits 124 on timeout)
        #[arg(long)]
        timeout_ms: Option<u32>,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Explicitly respawn an exited/restorable (or running) terminal with a new incarnation
    Respawn {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Require exact current incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        #[arg(long)]
        cwd: Option<String>,
        /// Environment variables (KEY=VALUE), repeatable
        #[arg(long = "env", value_name = "KEY=VALUE")]
        envs: Vec<String>,
        /// Optional manifest string labels (KEY=VALUE), repeatable
        #[arg(long = "label", value_name = "KEY=VALUE")]
        labels: Vec<String>,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
        /// Override command and arguments after `--` (omit to reuse manifest descriptor)
        #[arg(last = true, value_name = "COMMAND")]
        command: Vec<String>,
    },

    /// Close a terminal, terminate its child process, and remove it from the manifest
    #[command(visible_alias = "rm")]
    Close {
        /// Opaque terminal ID
        terminal_id: u64,
        /// Require exact incarnation (default: current)
        #[arg(long)]
        incarnation: Option<u64>,
        /// Send SIGKILL immediately instead of graceful SIGHUP
        #[arg(short, long)]
        force: bool,
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Ping the daemon and report round-trip latency
    Ping {
        /// Print machine-readable JSON envelope
        #[arg(long)]
        json: bool,
    },

    /// Print the embedded static agent usage skill bundle (`gmux skill topics` lists topics)
    Skill {
        /// Optional topic name (reserved: `topics`)
        topic: Option<String>,
    },

    /// Emit machine-readable CLI help tree as JSON
    #[command(name = "help-dump", hide = true)]
    HelpDump,

    /// Upgrade a standalone gmux installation via `shll update gmux` (prompt-free)
    Update {
        /// Accepted for compatibility with older shll releases (skips `brew update` in Cellar fallback)
        #[arg(long)]
        skip_brew_update: bool,
    },
}

impl Commands {
    fn wants_json(&self) -> bool {
        match self {
            Self::Create { json, .. }
            | Self::List { json }
            | Self::Detach { json, .. }
            | Self::Signal { json, .. }
            | Self::Send { json, .. }
            | Self::Capture { json, .. }
            | Self::Wait { json, .. }
            | Self::Respawn { json, .. }
            | Self::Close { json, .. }
            | Self::Ping { json } => *json,
            Self::Daemon(_)
            | Self::Attach { .. }
            | Self::Skill { .. }
            | Self::HelpDump
            | Self::Update { .. } => false,
        }
    }
}

#[derive(Serialize)]
struct JsonEnvelopeOk<T: Serialize> {
    ok: bool,
    result: T,
}

#[derive(Serialize)]
struct JsonErrorDetail<'a> {
    code: &'a str,
    message: &'a str,
}

#[derive(Serialize)]
struct JsonEnvelopeErr<'a, T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<T>,
    error: JsonErrorDetail<'a>,
}

fn emit_json_ok<T: Serialize>(result: T) -> Result<(), CliError> {
    let text = serde_json::to_string_pretty(&JsonEnvelopeOk { ok: true, result })
        .map_err(|e| CliError::Operational(format!("failed to serialize JSON output: {e}")))?;
    write_stdout_line(&text)
}

fn emit_json_err<T: Serialize>(code: &str, message: &str, result: Option<T>) {
    if let Ok(text) = serde_json::to_string_pretty(&JsonEnvelopeErr {
        ok: false,
        result,
        error: JsonErrorDetail { code, message },
    }) {
        let _ = write_stdout_line(&text);
    }
}

#[derive(Serialize)]
struct JsonTerminal {
    terminal_id: u64,
    incarnation: u64,
    cols: u16,
    rows: u16,
    state: &'static str,
    exit_code: Option<i32>,
    signal: Option<u32>,
    title: String,
    created_at_ms: u64,
}

impl From<&TerminalInfo> for JsonTerminal {
    fn from(info: &TerminalInfo) -> Self {
        let (state, exit_code, signal) = match info.state {
            TerminalState::Running => ("running", None, None),
            TerminalState::Exited { exit_code, signal } => ("exited", exit_code, signal),
            TerminalState::Restorable => ("restorable", None, None),
        };
        Self {
            terminal_id: info.terminal_ref.terminal_id.0,
            incarnation: info.terminal_ref.incarnation.0,
            cols: info.cols,
            rows: info.rows,
            state,
            exit_code,
            signal,
            title: info.title.clone(),
            created_at_ms: info.created_at_ms,
        }
    }
}

fn parse_kv_pairs(items: &[String], flag: &str) -> Result<Vec<(String, String)>, CliError> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some((k, v)) = item.split_once('=') else {
            return Err(CliError::Usage(format!(
                "{flag} expects KEY=VALUE, got `{item}`"
            )));
        };
        if k.is_empty() {
            return Err(CliError::Usage(format!(
                "{flag} key cannot be empty in `{item}`"
            )));
        }
        out.push((k.to_string(), v.to_string()));
    }
    Ok(out)
}

fn parse_signal_kind(raw: &str) -> Result<(SignalKind, String), CliError> {
    let upper = raw.trim().to_ascii_uppercase();
    let stripped = upper.strip_prefix("SIG").unwrap_or(&upper);
    match stripped {
        "INT" => Ok((SignalKind::SigInt, "INT".to_string())),
        "TERM" => Ok((SignalKind::SigTerm, "TERM".to_string())),
        "KILL" => Ok((SignalKind::SigKill, "KILL".to_string())),
        "HUP" => Ok((SignalKind::SigHup, "HUP".to_string())),
        "QUIT" => Ok((SignalKind::SigQuit, "QUIT".to_string())),
        "STOP" => Ok((SignalKind::SigStop, "STOP".to_string())),
        "CONT" => Ok((SignalKind::SigCont, "CONT".to_string())),
        "USR1" => Ok((SignalKind::SigUsr1, "USR1".to_string())),
        "USR2" => Ok((SignalKind::SigUsr2, "USR2".to_string())),
        other => {
            if let Ok(num) = other.parse::<u32>() {
                Ok((SignalKind::Raw(num), num.to_string()))
            } else {
                Err(CliError::Usage(format!("unknown signal `{raw}`")))
            }
        }
    }
}

fn write_stdout_line(text: &str) -> Result<(), CliError> {
    let mut out = io::stdout().lock();
    match writeln!(out, "{text}") {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(CliError::Operational(format!("stdout write failed: {err}"))),
    }
}

fn format_state(state: TerminalState) -> String {
    match state {
        TerminalState::Running => "running".into(),
        TerminalState::Exited {
            exit_code: Some(c), ..
        } => format!("exited(code={c})"),
        TerminalState::Exited {
            signal: Some(s), ..
        } => format!("exited(sig={s})"),
        TerminalState::Exited {
            exit_code: None,
            signal: None,
        } => "exited".into(),
        TerminalState::Restorable => "restorable".into(),
    }
}

/// Process entrypoint for `gmux`.
pub fn main_entry() -> ExitCode {
    let cli = Cli::parse();
    let wants_json = cli.command.wants_json();
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            if wants_json {
                emit_json_err::<serde_json::Value>(err.envelope_code(), err.message(), None);
            }
            eprintln!("gmux: {}", err.message());
            err.exit_code()
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, CliError> {
    let quiet = cli.quiet;
    match cli.command {
        Commands::Daemon(daemon_args) => {
            let cfg = daemon_args.into_config(cli.socket);
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .map_err(|e| CliError::Operational(format!("failed to start runtime: {e}")))?;
            rt.block_on(run_daemon_foreground(cfg))
                .map_err(|e| CliError::Operational(format!("daemon error: {e}")))?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::Ping { json } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let rtt = client
                .ping()
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                #[derive(Serialize)]
                struct JsonPing<'a> {
                    pong: bool,
                    server: &'a str,
                    version: u16,
                    rtt_us: u128,
                }
                emit_json_ok(JsonPing {
                    pong: true,
                    server: &client.welcome().server_name,
                    version: client.welcome().negotiated_version,
                    rtt_us: rtt.as_micros(),
                })?;
            } else if !quiet {
                write_stdout_line(&format!(
                    "pong server={} version={} rtt_us={}",
                    client.welcome().server_name,
                    client.welcome().negotiated_version,
                    rtt.as_micros()
                ))?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Create {
            cols,
            rows,
            cwd,
            envs,
            labels,
            json,
            command,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut env_pairs = parse_kv_pairs(&envs, "--env")?;
            for (k, v) in parse_kv_pairs(&labels, "--label")? {
                env_pairs.push((format!("{LABEL_ENV_PREFIX}{k}"), v));
            }
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let info = client
                .create_terminal(cols, rows, command, cwd, env_pairs)
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                emit_json_ok(JsonTerminal::from(&info))?;
            } else {
                write_stdout_line(&format!(
                    "{} {} {}x{} {}",
                    info.terminal_ref.terminal_id.0,
                    info.terminal_ref.incarnation.0,
                    info.cols,
                    info.rows,
                    format_state(info.state)
                ))?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::List { json } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let terminals = client
                .list_terminals()
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                let items: Vec<JsonTerminal> = terminals.iter().map(JsonTerminal::from).collect();
                emit_json_ok(items)?;
            } else if !terminals.is_empty() {
                if !quiet {
                    write_stdout_line(&format!(
                        "{:<10} {:<5} {:<20} {:<10} TITLE",
                        "ID", "INC", "STATE", "SIZE"
                    ))?;
                }
                for t in terminals {
                    write_stdout_line(&format!(
                        "{:<10} {:<5} {:<20} {:<10} {}",
                        t.terminal_ref.terminal_id.0,
                        t.terminal_ref.incarnation.0,
                        format_state(t.state),
                        format!("{}x{}", t.cols, t.rows),
                        t.title
                    ))?;
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Attach {
            terminal_id,
            incarnation,
            detach_key,
            read_only,
            no_resize,
            fps,
            max_frames,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let detach_byte = parse_detach_key(&detach_key).map_err(CliError::Usage)?;
            run_attach(
                &socket,
                AttachOptions {
                    terminal_id: TerminalId(terminal_id),
                    incarnation: incarnation.map(Incarnation),
                    detach_byte,
                    read_only,
                    no_resize,
                    max_fps: fps,
                    max_frames,
                },
            )
            .map_err(|e| CliError::Operational(e.to_string()))?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::Detach { terminal_id, json } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let count = detach_local_clients(&socket, TerminalId(terminal_id)).map_err(|e| {
                CliError::Operational(format!("failed to detach local attach clients: {e}"))
            })?;
            // Confirm terminal exists and remains untouched in daemon
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let list = client
                .list_terminals()
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let info = list
                .into_iter()
                .find(|t| t.terminal_ref.terminal_id == TerminalId(terminal_id))
                .ok_or_else(|| {
                    CliError::Operational(format!("terminal {terminal_id} not found"))
                })?;
            let state_str = format_state(info.state);
            if json {
                #[derive(Serialize)]
                struct JsonDetach {
                    terminal_id: u64,
                    detached_clients: usize,
                    state: String,
                }
                emit_json_ok(JsonDetach {
                    terminal_id,
                    detached_clients: count,
                    state: state_str,
                })?;
            } else if !quiet {
                write_stdout_line(&format!(
                    "detached {count} client(s) from terminal {terminal_id} (state={state_str})"
                ))?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Signal {
            terminal_id,
            signal,
            incarnation,
            json,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let (sig, sig_name) = parse_signal_kind(&signal)?;
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let tref = client
                .resolve_ref(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;
            client
                .signal_terminal(tref, sig)
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                #[derive(Serialize)]
                struct JsonSignal {
                    terminal_id: u64,
                    incarnation: u64,
                    signal: String,
                }
                emit_json_ok(JsonSignal {
                    terminal_id: tref.terminal_id.0,
                    incarnation: tref.incarnation.0,
                    signal: sig_name,
                })?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Send {
            terminal_id,
            text,
            incarnation,
            stdin,
            keys,
            paste,
            paste_file,
            raw_hex,
            enter,
            json,
        } => {
            if text.is_none()
                && !stdin
                && keys.is_empty()
                && paste.is_none()
                && paste_file.is_none()
                && raw_hex.is_none()
                && !enter
            {
                return Err(CliError::Usage(
                    "nothing to send (provide TEXT, --stdin, --key, --paste, --paste-file, --raw-hex, or --enter)"
                        .into(),
                ));
            }

            let parsed_keys: Vec<(KeyCode, Modifiers)> = keys
                .iter()
                .map(|k| parse_key_spec(k).map_err(CliError::Usage))
                .collect::<Result<_, _>>()?;
            let raw_bytes = match raw_hex {
                Some(ref h) => Some(parse_hex_bytes(h).map_err(CliError::Usage)?),
                None => None,
            };
            let stdin_text = if stdin {
                let mut s = String::new();
                io::stdin()
                    .read_to_string(&mut s)
                    .map_err(|e| CliError::Operational(format!("failed to read stdin: {e}")))?;
                Some(s)
            } else {
                None
            };
            let file_paste = match paste_file {
                Some(ref p) if p.as_os_str() == "-" => {
                    let mut buf = Vec::new();
                    io::stdin().read_to_end(&mut buf).map_err(|e| {
                        CliError::Operational(format!("failed to read paste bytes from stdin: {e}"))
                    })?;
                    Some(buf)
                }
                Some(ref p) => Some(fs::read(p).map_err(|e| {
                    CliError::Operational(format!("failed to read paste file {}: {e}", p.display()))
                })?),
                None => None,
            };

            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli-send")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let tref = client
                .resolve_ref(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;

            if let Some(t) = text {
                client
                    .send_input_text(tref, t)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            if let Some(t) = stdin_text {
                client
                    .send_input_text(tref, t)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            if let Some(p) = paste {
                client
                    .send_input_paste(tref, p.into_bytes())
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            if let Some(data) = file_paste {
                client
                    .send_input_paste(tref, data)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            if let Some(bytes) = raw_bytes {
                client
                    .send_input_raw(tref, bytes)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            for (key, mods) in parsed_keys {
                client
                    .send_input_key(tref, key, mods, KeyEventKind::Press)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }
            if enter {
                client
                    .send_input_key(tref, KeyCode::Enter, Modifiers::NONE, KeyEventKind::Press)
                    .map_err(|e| CliError::Operational(e.to_string()))?;
            }

            if json {
                #[derive(Serialize)]
                struct JsonSend {
                    terminal_id: u64,
                    incarnation: u64,
                    sent: bool,
                }
                emit_json_ok(JsonSend {
                    terminal_id: tref.terminal_id.0,
                    incarnation: tref.incarnation.0,
                    sent: true,
                })?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Capture {
            terminal_id,
            incarnation,
            ansi,
            json,
        } => {
            if ansi && json {
                return Err(CliError::Usage(
                    "--ansi cannot be combined with --json".into(),
                ));
            }
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli-capture")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let cap = client
                .capture_terminal(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;

            if json {
                #[derive(Serialize)]
                struct JsonCursor {
                    col: u16,
                    row: u16,
                    visible: bool,
                    shape: &'static str,
                    blinking: bool,
                }
                #[derive(Serialize)]
                struct JsonCapture {
                    terminal_id: u64,
                    incarnation: u64,
                    frame_seq: u64,
                    cols: u16,
                    rows: u16,
                    screen: &'static str,
                    cursor: JsonCursor,
                    modes: u32,
                    title: String,
                    scrollback_lines: u32,
                    lines: Vec<String>,
                    text: String,
                }
                let shape = match cap.cursor.shape {
                    CursorShape::Block => "block",
                    CursorShape::Underline => "underline",
                    CursorShape::Bar => "bar",
                    CursorShape::HollowBlock => "hollow_block",
                };
                let screen = match cap.screen {
                    ScreenKind::Normal => "normal",
                    ScreenKind::Alternate => "alternate",
                };
                let payload = JsonCapture {
                    terminal_id: cap.terminal_ref.terminal_id.0,
                    incarnation: cap.terminal_ref.incarnation.0,
                    frame_seq: cap.frame_seq,
                    cols: cap.cols,
                    rows: cap.rows,
                    screen,
                    cursor: JsonCursor {
                        col: cap.cursor.col,
                        row: cap.cursor.row,
                        visible: cap.cursor.visible,
                        shape,
                        blinking: cap.cursor.blinking,
                    },
                    modes: cap.modes.0,
                    title: cap.title.clone(),
                    scrollback_lines: cap.scrollback_lines,
                    lines: cap.plain_lines(),
                    text: cap.plain_text(),
                };
                emit_json_ok(payload)?;
            } else if ansi {
                write_stdout_line(&cap.ansi_text())?;
            } else {
                write_stdout_line(&cap.plain_text())?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Wait {
            terminal_id,
            incarnation,
            text,
            timeout_ms,
            json,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;

            if let Some(needle) = text {
                let timeout = timeout_ms.map(|ms| Duration::from_millis(u64::from(ms)));
                let outcome = client
                    .wait_for_text(
                        TerminalId(terminal_id),
                        incarnation.map(Incarnation),
                        &needle,
                        timeout,
                    )
                    .map_err(|e| CliError::Operational(e.to_string()))?;

                #[derive(Serialize)]
                struct JsonWaitText {
                    terminal_id: u64,
                    incarnation: u64,
                    status: &'static str,
                    matched: bool,
                    exit_code: Option<i32>,
                    signal: Option<u32>,
                }

                let (tref, label, matched, exit_code, signal, cli_code) = match outcome {
                    WaitTextOutcome::Matched(cap) => (
                        cap.terminal_ref,
                        "matched",
                        true,
                        None,
                        None,
                        ExitCode::SUCCESS,
                    ),
                    WaitTextOutcome::Exited {
                        terminal_ref,
                        exit_code,
                        signal,
                    } => (
                        terminal_ref,
                        "exited",
                        false,
                        exit_code,
                        signal,
                        ExitCode::FAILURE,
                    ),
                    WaitTextOutcome::TimedOut { terminal_ref } => (
                        terminal_ref,
                        "timed_out",
                        false,
                        None,
                        None,
                        ExitCode::from(124),
                    ),
                };

                if json {
                    let payload = JsonWaitText {
                        terminal_id: tref.terminal_id.0,
                        incarnation: tref.incarnation.0,
                        status: label,
                        matched,
                        exit_code,
                        signal,
                    };
                    if cli_code == ExitCode::SUCCESS {
                        emit_json_ok(payload)?;
                    } else if label == "timed_out" {
                        emit_json_err(
                            "timeout",
                            &format!("timed out waiting for text on terminal {terminal_id}"),
                            Some(payload),
                        );
                    } else {
                        emit_json_err(
                            "operational",
                            &format!("terminal {terminal_id} exited before text matched"),
                            Some(payload),
                        );
                    }
                } else if !quiet {
                    write_stdout_line(label)?;
                }
                return Ok(cli_code);
            }

            let tref = client
                .resolve_ref(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let status = client
                .wait_terminal(tref, timeout_ms.unwrap_or(u32::MAX))
                .map_err(|e| CliError::Operational(e.to_string()))?;

            #[derive(Serialize)]
            struct JsonWait {
                terminal_id: u64,
                incarnation: u64,
                status: &'static str,
                exit_code: Option<i32>,
                signal: Option<u32>,
            }

            let (label, exit_code, signal, cli_code) = match status {
                WaitStatus::Running => ("running", None, None, ExitCode::SUCCESS),
                WaitStatus::TimedOut => ("timed_out", None, None, ExitCode::from(124)),
                WaitStatus::Exited { exit_code, signal } => {
                    ("exited", exit_code, signal, ExitCode::SUCCESS)
                }
            };
            if json {
                let payload = JsonWait {
                    terminal_id: tref.terminal_id.0,
                    incarnation: tref.incarnation.0,
                    status: label,
                    exit_code,
                    signal,
                };
                if cli_code == ExitCode::SUCCESS {
                    emit_json_ok(payload)?;
                } else {
                    emit_json_err(
                        "timeout",
                        &format!("timed out waiting for terminal {terminal_id}"),
                        Some(payload),
                    );
                }
            } else if !quiet {
                match status {
                    WaitStatus::Running => write_stdout_line("running")?,
                    WaitStatus::TimedOut => write_stdout_line("timed_out")?,
                    WaitStatus::Exited {
                        exit_code: Some(c), ..
                    } => write_stdout_line(&format!("exited code={c}"))?,
                    WaitStatus::Exited {
                        signal: Some(s), ..
                    } => write_stdout_line(&format!("exited signal={s}"))?,
                    WaitStatus::Exited {
                        exit_code: None,
                        signal: None,
                    } => write_stdout_line("exited")?,
                }
            }
            Ok(cli_code)
        }

        Commands::Respawn {
            terminal_id,
            incarnation,
            cwd,
            envs,
            labels,
            json,
            command,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut env_pairs = parse_kv_pairs(&envs, "--env")?;
            for (k, v) in parse_kv_pairs(&labels, "--label")? {
                env_pairs.push((format!("{LABEL_ENV_PREFIX}{k}"), v));
            }
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let tref = client
                .resolve_ref(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let info = client
                .respawn_terminal(tref, command, cwd, env_pairs)
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                emit_json_ok(JsonTerminal::from(&info))?;
            } else {
                write_stdout_line(&format!(
                    "{} {} {}x{} {}",
                    info.terminal_ref.terminal_id.0,
                    info.terminal_ref.incarnation.0,
                    info.cols,
                    info.rows,
                    format_state(info.state)
                ))?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Close {
            terminal_id,
            incarnation,
            force,
            json,
        } => {
            let socket = cli.socket.unwrap_or_else(gmux_daemon::default_socket_path);
            let mut client = GmuxClient::connect(&socket, "gmux-cli")
                .map_err(|e| CliError::Operational(e.to_string()))?;
            let tref = client
                .resolve_ref(TerminalId(terminal_id), incarnation.map(Incarnation))
                .map_err(|e| CliError::Operational(e.to_string()))?;
            client
                .close_terminal(tref, force)
                .map_err(|e| CliError::Operational(e.to_string()))?;
            if json {
                #[derive(Serialize)]
                struct JsonClose {
                    terminal_id: u64,
                    incarnation: u64,
                    force: bool,
                    closed: bool,
                }
                emit_json_ok(JsonClose {
                    terminal_id: tref.terminal_id.0,
                    incarnation: tref.incarnation.0,
                    force,
                    closed: true,
                })?;
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Skill { topic } => {
            let stdout = io::stdout().lock();
            write_skill(topic.as_deref(), stdout).map_err(|err| match err {
                SkillError::UnknownTopic(_) => CliError::Usage(err.to_string()),
                SkillError::Io(_) => CliError::Operational(err.to_string()),
            })?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::HelpDump => {
            let doc = build_help_dump(Cli::command());
            let json = serde_json::to_string_pretty(&doc).map_err(|e| {
                CliError::Operational(format!("failed to serialize help-dump: {e}"))
            })?;
            let mut out = io::stdout().lock();
            match writeln!(out, "{json}") {
                Ok(()) => Ok(ExitCode::SUCCESS),
                Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(ExitCode::SUCCESS),
                Err(err) => Err(CliError::Operational(format!("stdout write failed: {err}"))),
            }
        }

        Commands::Update { skip_brew_update } => {
            let env = UpdateEnv::from_current_process().map_err(CliError::Operational)?;
            let version = concat!("v", env!("CARGO_PKG_VERSION"));
            let stdout = io::stdout().lock();
            let stderr = io::stderr().lock();
            let outcome = run_update(&env, skip_brew_update, version, stdout, stderr);
            Ok(outcome.exit_code())
        }
    }
}

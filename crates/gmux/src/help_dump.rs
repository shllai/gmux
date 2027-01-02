//! Machine-readable command tree dumper (`gmux help-dump`) per `shll standards help-dump`.

use clap::Command;
use serde::{Deserialize, Serialize};

/// Current `help-dump` schema version.
pub const HELP_DUMP_SCHEMA_VERSION: u32 = 1;

/// Top-level `gmux help-dump` JSON document (deliberately omits `captured_at`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HelpDumpDoc {
    pub tool: String,
    pub version: String,
    pub schema_version: u32,
    pub root: HelpNode,
}

/// Recursive command tree node emitted by `help-dump`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HelpNode {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub path: String,
    pub short: String,
    pub usage: String,
    pub text: String,
    pub commands: Vec<HelpNode>,
}

/// Build a [`HelpDumpDoc`] by walking a live [`clap::Command`] tree recursively.
pub fn build_help_dump(mut root_cmd: Command) -> HelpDumpDoc {
    let tool = root_cmd.get_name().to_string();
    root_cmd.build();
    let root = walk_command(&mut root_cmd, None);
    HelpDumpDoc {
        tool,
        version: concat!("v", env!("CARGO_PKG_VERSION")).to_string(),
        schema_version: HELP_DUMP_SCHEMA_VERSION,
        root,
    }
}

fn walk_command(cmd: &mut Command, parent_path: Option<&str>) -> HelpNode {
    let name = cmd.get_name().to_string();
    let path = match parent_path {
        Some(parent) => format!("{parent} {name}"),
        None => name.clone(),
    };

    // Ensure bin_name matches full invocation path so usage and -h match live execution byte-for-byte.
    cmd.set_bin_name(path.clone());

    let aliases: Vec<String> = cmd.get_visible_aliases().map(str::to_string).collect();
    let short = cmd
        .get_about()
        .map(std::string::ToString::to_string)
        .unwrap_or_default();
    let raw_usage = cmd.render_usage().to_string();
    let usage = raw_usage
        .strip_prefix("Usage: ")
        .unwrap_or(&raw_usage)
        .trim()
        .to_string();
    let text = cmd.render_help().to_string();

    let mut commands = Vec::new();
    for sub in cmd.get_subcommands_mut() {
        let sub_name = sub.get_name();
        if sub.is_hide_set() || sub_name == "help" || sub_name == "completion" {
            continue;
        }
        commands.push(walk_command(sub, Some(&path)));
    }

    HelpNode {
        name,
        aliases,
        path,
        short,
        usage,
        text,
        commands,
    }
}

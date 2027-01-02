//! CI drift & conformance guard suite for `gmux`:
//! - Canonical `docs/site/skill.md` byte-identity & <=200-line budget
//! - `gmux skill topics` & unknown-topic exit-2 contract
//! - Fenced + inline-backtick `gmux <cmd> [--flag]` resolution against `Cli::command()`
//! - `gmux help-dump` schema v1 conformance & byte-for-byte `-h` parity
//! - Zero stale legacy branding (`xk`, `rk`, `run-kit`, `HexoKit`, `Hexomux`, `rk-daemon`)
//!   across help output, skill bundle, and `README.md`
//! - `gmux daemon` <-> `gmuxd` flag parity via shared `DaemonArgs`

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::CommandFactory;
use gmux::cli::Cli;
use gmux::help_dump::HelpDumpDoc;
use gmux::skill::CORE_SKILL;
use gmux_daemon::GmuxdCli;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/gmux should sit two levels below repo root")
        .to_path_buf()
}

fn gmux_bin() -> &'static str {
    env!("CARGO_BIN_EXE_gmux")
}

#[test]
fn canonical_skill_is_byte_identical_and_within_200_line_budget() {
    let skill_path = repo_root().join("docs/site/skill.md");
    let on_disk = fs::read_to_string(&skill_path).expect("docs/site/skill.md must exist");

    assert_eq!(
        CORE_SKILL, on_disk,
        "embedded CORE_SKILL drifted from canonical docs/site/skill.md"
    );

    let line_count = on_disk.lines().count();
    assert!(
        line_count <= 200,
        "docs/site/skill.md exceeds 200-line core budget: {line_count} lines"
    );
    assert!(
        line_count >= 20,
        "docs/site/skill.md looks unexpectedly empty ({line_count} lines)"
    );

    let output = Command::new(gmux_bin())
        .arg("skill")
        .output()
        .expect("failed to run gmux skill");
    assert!(
        output.status.success(),
        "gmux skill failed: {:?}",
        output.status.code()
    );
    assert!(
        output.stderr.is_empty(),
        "gmux skill wrote stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        on_disk.as_bytes(),
        "gmux skill stdout must be byte-identical to docs/site/skill.md"
    );
}

#[test]
fn skill_topics_and_unknown_topic_contract() {
    let topics_out = Command::new(gmux_bin())
        .args(["skill", "topics"])
        .output()
        .expect("failed to run gmux skill topics");
    assert!(
        topics_out.status.success(),
        "gmux skill topics should exit 0, got {:?}",
        topics_out.status.code()
    );
    assert!(
        topics_out.stdout.is_empty(),
        "gmux skill topics must emit empty stdout when no topic pages exist, got: {:?}",
        String::from_utf8_lossy(&topics_out.stdout)
    );
    assert!(
        topics_out.stderr.is_empty(),
        "gmux skill topics wrote stderr: {}",
        String::from_utf8_lossy(&topics_out.stderr)
    );

    let unknown_out = Command::new(gmux_bin())
        .args(["skill", "nonexistent-topic"])
        .output()
        .expect("failed to run gmux skill nonexistent-topic");
    assert_eq!(
        unknown_out.status.code(),
        Some(2),
        "unknown skill topic must exit 2"
    );
    assert!(
        unknown_out.stdout.is_empty(),
        "unknown skill topic must not write stdout"
    );
    let stderr = String::from_utf8_lossy(&unknown_out.stderr);
    assert!(
        stderr.contains("unknown skill topic"),
        "expected clear unknown-topic diagnostic on stderr, got: {stderr}"
    );
}

/// Extract shell-like tokens from a single command line (handles simple quotes).
fn split_cmd_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                '#' if cur.is_empty() => break,
                c if c.is_whitespace() => {
                    if !cur.is_empty() {
                        tokens.push(std::mem::take(&mut cur));
                    }
                }
                '|' | '&' | ';' if cur.is_empty() => break,
                _ => cur.push(ch),
            }
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

/// Extract shell-fenced lines and (optionally) inline-backtick spans beginning with `gmux `.
fn extract_gmux_invocations(markdown: &str, include_inline: bool) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_fence = false;
    let mut fence_is_shell = false;

    for raw_line in markdown.lines() {
        let trimmed = raw_line.trim();
        if let Some(lang) = trimmed.strip_prefix("```") {
            if in_fence {
                in_fence = false;
                fence_is_shell = false;
            } else {
                in_fence = true;
                let tag = lang.trim().to_ascii_lowercase();
                fence_is_shell = matches!(tag.as_str(), "" | "bash" | "sh" | "shell" | "console");
            }
            continue;
        }
        if in_fence {
            if fence_is_shell {
                let line = trimmed.strip_prefix("$ ").unwrap_or(trimmed);
                if line.starts_with("gmux ") {
                    found.push(line.to_string());
                }
            }
            continue;
        }

        if !include_inline {
            continue;
        }

        // Inline backticks on non-fenced lines
        let mut rest = raw_line;
        while let Some(start) = rest.find('`') {
            let after_start = &rest[start + 1..];
            let Some(end) = after_start.find('`') else {
                break;
            };
            let span = after_start[..end].trim();
            if span.starts_with("gmux ") {
                found.push(span.to_string());
            }
            rest = &after_start[end + 1..];
        }
    }
    found
}

fn collect_arg_flags(cmd: &clap::Command) -> (BTreeMap<String, bool>, BTreeMap<char, bool>) {
    let mut longs = BTreeMap::new();
    let mut shorts = BTreeMap::new();
    for arg in cmd.get_arguments() {
        let takes_val = arg.get_action().takes_values();
        if let Some(long) = arg.get_long() {
            longs.insert(long.to_string(), takes_val);
        }
        if let Some(short) = arg.get_short() {
            shorts.insert(short, takes_val);
        }
    }
    longs.insert("help".to_string(), false);
    shorts.insert('h', false);
    longs.insert("version".to_string(), false);
    shorts.insert('V', false);
    (longs, shorts)
}

fn verify_gmux_invocation_against_cli(root: &clap::Command, invocation: &str) {
    let tokens = split_cmd_tokens(invocation);
    if tokens.len() < 2 || tokens[0] != "gmux" {
        return;
    }

    let (root_longs, root_shorts) = collect_arg_flags(root);
    let mut idx = 1usize;

    // Consume any global flags placed before the subcommand.
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if let Some(flag) = tok.strip_prefix("--") {
            let (name, has_eq) = match flag.split_once('=') {
                Some((n, _)) => (n, true),
                None => (flag, false),
            };
            let Some(&takes_val) = root_longs.get(name) else {
                panic!("unknown root flag `--{name}` in `{invocation}`");
            };
            idx += 1;
            if takes_val && !has_eq && idx < tokens.len() {
                idx += 1;
            }
        } else if tok.starts_with('-') && tok.len() == 2 {
            let ch = tok.chars().nth(1).expect("short flag char");
            let Some(&takes_val) = root_shorts.get(&ch) else {
                panic!("unknown root short flag `-{ch}` in `{invocation}`");
            };
            idx += 1;
            if takes_val && idx < tokens.len() {
                idx += 1;
            }
        } else {
            break;
        }
    }

    if idx >= tokens.len() {
        return;
    }

    let sub_tok = &tokens[idx];
    // Skip placeholder syntax like `gmux <command> --help`
    if sub_tok.starts_with('<') && sub_tok.ends_with('>') {
        return;
    }

    let sub = root
        .get_subcommands()
        .find(|c| c.get_name() == sub_tok || c.get_all_aliases().any(|a| a == sub_tok))
        .unwrap_or_else(|| {
            panic!("unknown subcommand `{sub_tok}` referenced in `{invocation}`");
        });

    let (mut sub_longs, mut sub_shorts) = collect_arg_flags(sub);
    // Global root flags are valid after any subcommand too.
    for (k, v) in root_longs {
        sub_longs.entry(k).or_insert(v);
    }
    for (k, v) in root_shorts {
        sub_shorts.entry(k).or_insert(v);
    }

    idx += 1;
    while idx < tokens.len() {
        let tok = &tokens[idx];
        // Everything after `--` belongs to the child command, not gmux.
        if tok == "--" {
            break;
        }
        if let Some(flag) = tok.strip_prefix("--") {
            let (name, has_eq) = match flag.split_once('=') {
                Some((n, _)) => (n, true),
                None => (flag, false),
            };
            let Some(&takes_val) = sub_longs.get(name) else {
                panic!(
                    "unknown flag `--{name}` for `gmux {}` in `{invocation}`",
                    sub.get_name()
                );
            };
            idx += 1;
            if takes_val && !has_eq && idx < tokens.len() {
                idx += 1;
            }
        } else if tok.starts_with('-') && tok.len() == 2 && tok != "-" {
            let ch = tok.chars().nth(1).expect("short flag char");
            let Some(&takes_val) = sub_shorts.get(&ch) else {
                panic!(
                    "unknown short flag `-{ch}` for `gmux {}` in `{invocation}`",
                    sub.get_name()
                );
            };
            idx += 1;
            if takes_val && idx < tokens.len() {
                idx += 1;
            }
        } else {
            idx += 1;
        }
    }
}

#[test]
fn skill_and_readme_commands_resolve_against_live_cli() {
    let mut root = Cli::command();
    root.build();

    let skill_md = fs::read_to_string(repo_root().join("docs/site/skill.md"))
        .expect("docs/site/skill.md must exist");
    let skill_cmds = extract_gmux_invocations(&skill_md, true);
    assert!(
        skill_cmds.len() >= 15,
        "expected >=15 gmux invocations in docs/site/skill.md, found {}",
        skill_cmds.len()
    );
    for cmd in &skill_cmds {
        verify_gmux_invocation_against_cli(&root, cmd);
    }

    let readme_md =
        fs::read_to_string(repo_root().join("README.md")).expect("README.md must exist");
    let readme_cmds = extract_gmux_invocations(&readme_md, false);
    assert!(
        readme_cmds.len() >= 10,
        "expected >=10 gmux shell invocations in README.md, found {}",
        readme_cmds.len()
    );
    for cmd in &readme_cmds {
        verify_gmux_invocation_against_cli(&root, cmd);
    }
}

#[test]
fn help_dump_conforms_to_schema_v1_and_matches_live_help() {
    let output = Command::new(gmux_bin())
        .arg("help-dump")
        .output()
        .expect("failed to execute gmux help-dump");
    assert!(
        output.status.success(),
        "gmux help-dump exited {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "gmux help-dump must emit empty stderr, got: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let raw_value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("help-dump stdout must be valid JSON");
    let obj = raw_value
        .as_object()
        .expect("help-dump root must be a JSON object");

    assert!(
        !obj.contains_key("captured_at"),
        "help-dump MUST NOT emit captured_at"
    );
    let keys: BTreeSet<&str> = obj.keys().map(String::as_str).collect();
    let expected_keys: BTreeSet<&str> = ["tool", "version", "schema_version", "root"]
        .into_iter()
        .collect();
    assert_eq!(keys, expected_keys, "unexpected top-level help-dump keys");

    let doc: HelpDumpDoc = serde_json::from_slice(&output.stdout)
        .expect("help-dump must deserialize into HelpDumpDoc");
    assert_eq!(doc.tool, "gmux");
    assert_eq!(doc.version, concat!("v", env!("CARGO_PKG_VERSION")));
    assert_eq!(doc.schema_version, 1);
    assert_eq!(doc.root.name, "gmux");
    assert_eq!(doc.root.path, "gmux");

    // Verify no hidden/auto commands appear anywhere in the tree.
    fn assert_tree_valid(node: &gmux::help_dump::HelpNode, raw_node: &serde_json::Value) {
        assert!(!node.name.is_empty());
        assert!(!node.path.is_empty());
        assert!(!node.usage.is_empty());
        assert!(!node.text.is_empty());
        assert!(
            !matches!(node.name.as_str(), "help" | "completion" | "help-dump"),
            "forbidden node `{}` leaked into help-dump tree",
            node.name
        );

        let raw_obj = raw_node
            .as_object()
            .expect("help-dump node must be a JSON object");
        if node.aliases.is_empty() {
            assert!(
                !raw_obj.contains_key("aliases"),
                "node `{}` with no aliases must omit the `aliases` key",
                node.path
            );
        }

        let raw_children = raw_obj["commands"]
            .as_array()
            .expect("commands must be an array");
        assert_eq!(node.commands.len(), raw_children.len());
        for (child, raw_child) in node.commands.iter().zip(raw_children.iter()) {
            assert_tree_valid(child, raw_child);
        }
    }
    assert_tree_valid(&doc.root, &raw_value["root"]);

    // Verify aliases metadata on aliased commands.
    let by_name: BTreeMap<&str, &gmux::help_dump::HelpNode> = doc
        .root
        .commands
        .iter()
        .map(|n| (n.name.as_str(), n))
        .collect();
    assert_eq!(by_name["create"].aliases, vec!["new"]);
    assert_eq!(by_name["list"].aliases, vec!["ls"]);
    assert_eq!(by_name["close"].aliases, vec!["rm"]);
    assert!(by_name["ping"].aliases.is_empty());

    // Verify `help-dump` does not appear in `gmux -h`.
    let root_h = Command::new(gmux_bin())
        .arg("-h")
        .output()
        .expect("failed to run gmux -h");
    assert!(root_h.status.success());
    let root_h_text = String::from_utf8(root_h.stdout).expect("utf-8");
    assert!(
        !root_h_text.contains("help-dump"),
        "help-dump must be hidden from `gmux -h`"
    );
    assert_eq!(
        doc.root.text, root_h_text,
        "root help-dump text must match live `gmux -h` byte-for-byte"
    );

    // Verify every top-level subcommand's help-dump text matches live `gmux <subcmd> -h`.
    for sub in &doc.root.commands {
        let sub_h = Command::new(gmux_bin())
            .args([sub.name.as_str(), "-h"])
            .output()
            .expect("failed to run subcommand -h");
        assert!(sub_h.status.success());
        let live_text = String::from_utf8(sub_h.stdout).expect("utf-8");
        assert_eq!(
            sub.text, live_text,
            "help-dump text for `{}` drifted from live `gmux {} -h`",
            sub.path, sub.name
        );
    }
}

fn find_stale_brand_tokens(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut hits = Vec::new();
    for phrase in ["hexokit", "hexomux", "run-kit", "rk-daemon"] {
        if lower.contains(phrase) {
            hits.push(phrase.to_string());
        }
    }
    // Check standalone word-bounded `xk` / `rk`.
    let bytes = lower.as_bytes();
    for token in ["xk", "rk"] {
        let tbytes = token.as_bytes();
        let mut start = 0usize;
        while let Some(pos) = lower[start..].find(token) {
            let abs = start + pos;
            let before_ok =
                abs == 0 || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
            let after_idx = abs + tbytes.len();
            let after_ok = after_idx >= bytes.len()
                || !(bytes[after_idx].is_ascii_alphanumeric() || bytes[after_idx] == b'_');
            if before_ok && after_ok {
                hits.push(token.to_string());
                break;
            }
            start = abs + 1;
        }
    }
    hits
}

#[test]
fn zero_stale_legacy_branding_in_help_skill_and_readme() {
    let skill = fs::read_to_string(repo_root().join("docs/site/skill.md"))
        .expect("docs/site/skill.md must exist");
    assert!(
        find_stale_brand_tokens(&skill).is_empty(),
        "stale legacy brand found in docs/site/skill.md: {:?}",
        find_stale_brand_tokens(&skill)
    );

    let readme = fs::read_to_string(repo_root().join("README.md")).expect("README.md must exist");
    assert!(
        find_stale_brand_tokens(&readme).is_empty(),
        "stale legacy brand found in README.md: {:?}",
        find_stale_brand_tokens(&readme)
    );

    let dump_out = Command::new(gmux_bin())
        .arg("help-dump")
        .output()
        .expect("gmux help-dump");
    assert!(dump_out.status.success());
    let dump_str = String::from_utf8(dump_out.stdout).expect("utf-8");
    assert!(
        find_stale_brand_tokens(&dump_str).is_empty(),
        "stale legacy brand found in gmux help-dump: {:?}",
        find_stale_brand_tokens(&dump_str)
    );

    let mut gmuxd_cmd = GmuxdCli::command();
    let gmuxd_help = gmuxd_cmd.render_long_help().to_string();
    assert!(
        find_stale_brand_tokens(&gmuxd_help).is_empty(),
        "stale legacy brand found in gmuxd --help: {:?}",
        find_stale_brand_tokens(&gmuxd_help)
    );
}

#[test]
fn gmux_daemon_and_gmuxd_have_exact_daemon_flag_parity() {
    let mut cli_cmd = Cli::command();
    cli_cmd.build();
    let daemon_sub = cli_cmd
        .get_subcommands()
        .find(|c| c.get_name() == "daemon")
        .expect("gmux daemon subcommand must exist");

    let mut gmuxd_cmd = GmuxdCli::command();
    gmuxd_cmd.build();

    let daemon_flags: BTreeSet<String> = daemon_sub
        .get_arguments()
        .filter_map(|a| a.get_long().map(str::to_string))
        .filter(|name| !matches!(name.as_str(), "help" | "version" | "quiet"))
        .collect();

    let gmuxd_flags: BTreeSet<String> = gmuxd_cmd
        .get_arguments()
        .filter_map(|a| a.get_long().map(str::to_string))
        .filter(|name| !matches!(name.as_str(), "help" | "version"))
        .collect();

    assert_eq!(
        daemon_flags, gmuxd_flags,
        "gmux daemon and gmuxd flag sets drifted"
    );

    // Ensure all 7 previously drifted flags are present on both entrypoints.
    for required in [
        "socket",
        "manifest",
        "no-manifest",
        "state-dir",
        "max-frame-payload",
        "default-fps",
        "shards",
        "max-scrollback-lines",
        "max-scrollback-bytes",
        "metrics-path",
        "per-client-staging-bytes",
        "total-staging-bytes",
        "stalled-timeout-ms",
        "manifest-exclude-env",
    ] {
        assert!(
            gmuxd_flags.contains(required),
            "missing required daemon flag `--{required}`"
        );
    }
}

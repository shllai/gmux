//! Standalone `gmux update` delegating to `shll update gmux` while protecting Grid-managed pairs.
//!
//! Conforms to `shll standards update`:
//! - Prompt-free unconditionally (`Stdio::null()` stdin).
//! - Accepts `--skip-brew-update` (no-op on `shll` delegation, honored on `/Cellar/` fallback).
//! - Inspects the running binary's actual path (and canonical symlink target) before taking action:
//!   1. Grid-managed copies (`Grid.app`, `grid/gmux`, `GRID_GMUX_CACHE_DIR`, or sibling/ancestor
//!      `pinned-version.env` / `.grid-managed`) are NEVER modified or delegated — prints clear
//!      instructions to upgrade via Grid and exits `0`.
//!   2. Standalone `shll`-managed copies (`shll/libexec/...` or `shll/bin/...`, with resolved
//!      target verified inside `shll/`) delegate to `shll update gmux`.
//!   3. Standalone Homebrew `/Cellar/` copies delegate to `shll update gmux` when `shll` is on
//!      `PATH`, otherwise fall back to `brew upgrade sahil87/tap/gmux`.
//!   4. Dev builds, hand-placed binaries, or symlinks of uncertain ownership degrade cleanly with
//!      manual-upgrade guidance and exit `0`.

use std::env;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

const SHLL_TOOL_NAME: &str = "gmux";
const BREW_FORMULA: &str = "sahil87/tap/gmux";
const TOOLKIT_INSTALL_URL: &str = "https://shll.ai/install";

/// Environment snapshot used to classify the running `gmux` binary and locate external tools.
#[derive(Debug, Clone)]
pub struct UpdateEnv {
    pub exe_path: PathBuf,
    pub resolved_path: PathBuf,
    pub path_env: Option<String>,
    pub home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub xdg_cache_home: Option<PathBuf>,
    pub grid_gmux_cache_dir: Option<PathBuf>,
}

impl UpdateEnv {
    /// Capture the live process environment.
    pub fn from_current_process() -> Result<Self, String> {
        let exe_path =
            env::current_exe().map_err(|e| format!("failed to locate current executable: {e}"))?;
        let resolved_path = std::fs::canonicalize(&exe_path).unwrap_or_else(|_| exe_path.clone());
        Ok(Self {
            exe_path,
            resolved_path,
            path_env: env::var("PATH").ok(),
            home: env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            xdg_data_home: env::var_os("XDG_DATA_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            xdg_cache_home: env::var_os("XDG_CACHE_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            grid_gmux_cache_dir: env::var_os("GRID_GMUX_CACHE_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        })
    }

    fn shll_root(&self) -> Option<PathBuf> {
        if let Some(ref data_home) = self.xdg_data_home {
            return Some(data_home.join("shll"));
        }
        self.home
            .as_ref()
            .map(|h| h.join(".local").join("share").join("shll"))
    }

    fn grid_managed_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(ref explicit) = self.grid_gmux_cache_dir {
            roots.push(explicit.clone());
        }
        if let Some(ref cache_home) = self.xdg_cache_home {
            roots.push(cache_home.join("grid"));
        } else if let Some(ref home) = self.home {
            roots.push(home.join(".cache").join("grid"));
        }
        if let Some(ref data_home) = self.xdg_data_home {
            roots.push(data_home.join("grid"));
        } else if let Some(ref home) = self.home {
            roots.push(home.join(".local").join("share").join("grid"));
        }
        if let Some(ref home) = self.home {
            roots.push(home.join("Library").join("Caches").join("grid"));
            roots.push(
                home.join("Library")
                    .join("Application Support")
                    .join("Grid"),
            );
        }
        roots
    }
}

/// Ownership classification for the running `gmux` binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    /// Grid owns this version-locked `gmux` + `gmuxd` pair.
    GridManaged { reason: String },
    /// Standalone `shll`-managed installation under `shll/libexec` or `shll/bin`.
    ShllManaged,
    /// Standalone Homebrew Cellar installation (`/Cellar/`).
    Homebrew,
    /// Dev build, hand-placed binary, or symlink of uncertain ownership.
    Unmanaged { reason: String },
}

/// Outcome of executing `gmux update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    /// Completed cleanly (including up-to-date, Grid-managed refusal, or unmanaged guidance).
    Ok,
    /// Delegated subprocess returned a non-zero exit code (already printed its own diagnostics).
    DelegatedExit(u8),
    /// Operational failure before/during delegation (message already written to stderr).
    Failed(String),
}

impl UpdateOutcome {
    pub fn exit_code(&self) -> ExitCode {
        match self {
            Self::Ok => ExitCode::SUCCESS,
            Self::DelegatedExit(code) => ExitCode::from(*code),
            Self::Failed(_) => ExitCode::FAILURE,
        }
    }
}

/// Classify how the running `gmux` executable was installed.
///
/// Grid ownership is checked first (fail-closed) across both the raw executable path and the
/// canonical symlink target so Grid-pinned pairs and cross-symlinks are never touched.
pub fn classify_install(env: &UpdateEnv) -> InstallKind {
    let candidates = [&env.exe_path, &env.resolved_path];

    // 1. Grid-managed ownership check (highest priority, fail-closed).
    for root in env.grid_managed_roots() {
        let canon_root = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        for cand in candidates {
            if cand.starts_with(&root) || cand.starts_with(&canon_root) {
                return InstallKind::GridManaged {
                    reason: format!("located under Grid directory {}", root.display()),
                };
            }
        }
    }

    for cand in candidates {
        if has_component_str(cand, "Grid.app") {
            return InstallKind::GridManaged {
                reason: "bundled inside Grid.app".to_string(),
            };
        }
        if has_adjacent_components(cand, "grid", "gmux")
            || has_adjacent_components(cand, "grid", "bin")
            || has_adjacent_components(cand, "grid", "libexec")
        {
            return InstallKind::GridManaged {
                reason: format!("located under Grid-managed path {}", cand.display()),
            };
        }
        if let Some(marker) = find_grid_marker_near(cand) {
            return InstallKind::GridManaged {
                reason: format!("Grid ownership marker present at {}", marker.display()),
            };
        }
    }

    // 2. Standalone shll-managed check: require the canonical resolved target itself to live
    //    inside shll/libexec or shll/bin so symlinks pointing to foreign/dev binaries are rejected
    //    as uncertain ownership rather than replaced.
    let resolved_in_shll = is_shll_managed_path(&env.resolved_path, env.shll_root().as_deref());
    let exe_in_shll = is_shll_managed_path(&env.exe_path, env.shll_root().as_deref());
    if resolved_in_shll {
        return InstallKind::ShllManaged;
    }
    if exe_in_shll && !resolved_in_shll {
        return InstallKind::Unmanaged {
            reason: format!(
                "symlink {} resolves outside shll to {} (uncertain ownership)",
                env.exe_path.display(),
                env.resolved_path.display()
            ),
        };
    }

    // 3. Standalone Homebrew Cellar install.
    if has_component_str(&env.resolved_path, "Cellar") {
        return InstallKind::Homebrew;
    }

    // 4. Dev build / hand-placed / uncertain ownership.
    InstallKind::Unmanaged {
        reason: format!(
            "{} is not inside shll or Homebrew Cellar",
            env.resolved_path.display()
        ),
    }
}

/// Run `gmux update` against `env`, writing human output to `out` and diagnostics to `err_out`.
pub fn run_update(
    env: &UpdateEnv,
    skip_brew_update: bool,
    current_version: &str,
    mut out: impl Write,
    mut err_out: impl Write,
) -> UpdateOutcome {
    match classify_install(env) {
        InstallKind::GridManaged { reason } => {
            let _ = writeln!(out, "gmux {current_version} is managed by Grid ({reason}).");
            let _ = writeln!(
                out,
                "Standalone `gmux update` leaves Grid's version-locked gmux + gmuxd pair, pins, and checksums untouched."
            );
            let _ = writeln!(
                out,
                "Upgrade through Grid instead: run `grid update` or `shll update gridd` (or bump Grid's configs/gmux/pinned-version.env)."
            );
            UpdateOutcome::Ok
        }

        InstallKind::Unmanaged { reason } => {
            let _ = writeln!(
                out,
                "gmux {current_version} was not installed via shll or Homebrew ({reason})."
            );
            let _ = writeln!(
                out,
                "Upgrade it however you installed it, or install the standalone toolkit via {TOOLKIT_INSTALL_URL}"
            );
            UpdateOutcome::Ok
        }

        InstallKind::ShllManaged => {
            let Some(shll_bin) = find_shll_binary(env) else {
                let msg =
                    "gmux update: `shll` not found on PATH; cannot delegate `shll update gmux`"
                        .to_string();
                let _ = writeln!(err_out, "{msg}");
                return UpdateOutcome::Failed(msg);
            };
            delegate_to_shll(&shll_bin, env.path_env.as_deref(), err_out)
        }

        InstallKind::Homebrew => {
            if let Some(shll_bin) = find_shll_binary(env) {
                return delegate_to_shll(&shll_bin, env.path_env.as_deref(), err_out);
            }
            let Some(brew_bin) = find_on_path("brew", env.path_env.as_deref()) else {
                let msg =
                    "gmux update: neither `shll` nor `brew` found on PATH for Cellar installation"
                        .to_string();
                let _ = writeln!(err_out, "{msg}");
                return UpdateOutcome::Failed(msg);
            };
            run_brew_fallback(&brew_bin, skip_brew_update, err_out)
        }
    }
}

fn delegate_to_shll(
    shll_bin: &Path,
    path_env: Option<&str>,
    mut err_out: impl Write,
) -> UpdateOutcome {
    let mut cmd = Command::new(shll_bin);
    cmd.args(["update", SHLL_TOOL_NAME])
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    if let Some(p) = path_env {
        cmd.env("PATH", p);
    }
    match cmd.status() {
        Ok(status) if status.success() => UpdateOutcome::Ok,
        Ok(status) => {
            let code = status
                .code()
                .and_then(|c| u8::try_from(c).ok())
                .unwrap_or(1);
            UpdateOutcome::DelegatedExit(code)
        }
        Err(err) => {
            let msg = format!(
                "gmux update: failed to invoke {}: {err}",
                shll_bin.display()
            );
            let _ = writeln!(err_out, "{msg}");
            UpdateOutcome::Failed(msg)
        }
    }
}

fn run_brew_fallback(
    brew_bin: &Path,
    skip_brew_update: bool,
    mut err_out: impl Write,
) -> UpdateOutcome {
    if !skip_brew_update {
        let status = Command::new(brew_bin)
            .args(["update", "--quiet"])
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status();
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => {
                let code = s.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1);
                return UpdateOutcome::DelegatedExit(code);
            }
            Err(err) => {
                let msg = format!("gmux update: failed to run brew update: {err}");
                let _ = writeln!(err_out, "{msg}");
                return UpdateOutcome::Failed(msg);
            }
        }
    }

    let status = Command::new(brew_bin)
        .args(["upgrade", BREW_FORMULA])
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();
    match status {
        Ok(s) if s.success() => UpdateOutcome::Ok,
        Ok(s) => {
            let code = s.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1);
            UpdateOutcome::DelegatedExit(code)
        }
        Err(err) => {
            let msg = format!("gmux update: failed to run brew upgrade: {err}");
            let _ = writeln!(err_out, "{msg}");
            UpdateOutcome::Failed(msg)
        }
    }
}

fn is_shll_managed_path(path: &Path, shll_root: Option<&Path>) -> bool {
    if let Some(root) = shll_root {
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        for base in [root, canon_root.as_path()] {
            if path.starts_with(base.join("libexec")) || path.starts_with(base.join("bin")) {
                return true;
            }
        }
    }
    has_adjacent_components(path, "shll", "libexec") || has_adjacent_components(path, "shll", "bin")
}

fn has_component_str(path: &Path, needle: &str) -> bool {
    let want = OsStr::new(needle);
    path.components().any(|c| match c {
        Component::Normal(s) => s == want,
        _ => false,
    })
}

fn has_adjacent_components(path: &Path, first: &str, second: &str) -> bool {
    let a = OsStr::new(first);
    let b = OsStr::new(second);
    let mut prev: Option<&OsStr> = None;
    for comp in path.components() {
        if let Component::Normal(cur) = comp {
            if prev == Some(a) && cur == b {
                return true;
            }
            prev = Some(cur);
        } else {
            prev = None;
        }
    }
    false
}

fn find_grid_marker_near(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent();
    // Check binary's directory and up to two parent levels (e.g. <root>/gmux/<ver>/bin/gmux).
    for _ in 0..3 {
        let Some(current) = dir else {
            break;
        };
        for marker in [".grid-managed", "pinned-version.env"] {
            let candidate = current.join(marker);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        dir = current.parent();
    }
    None
}

fn find_shll_binary(env: &UpdateEnv) -> Option<PathBuf> {
    if let Some(found) = find_on_path("shll", env.path_env.as_deref()) {
        return Some(found);
    }
    if let Some(root) = env.shll_root() {
        let candidate = root.join("bin").join("shll");
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn find_on_path(binary: &str, path_env: Option<&str>) -> Option<PathBuf> {
    let path_str = path_env?;
    for dir in env::split_paths(path_str) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(binary);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_env(exe: &str, resolved: &str) -> UpdateEnv {
        UpdateEnv {
            exe_path: PathBuf::from(exe),
            resolved_path: PathBuf::from(resolved),
            path_env: None,
            home: Some(PathBuf::from("/Users/dev")),
            xdg_data_home: None,
            xdg_cache_home: None,
            grid_gmux_cache_dir: None,
        }
    }

    #[test]
    fn classifies_grid_app_and_grid_cache_as_grid_managed() {
        let app_env = base_env(
            "/Applications/Grid.app/Contents/Resources/bin/gmux",
            "/Applications/Grid.app/Contents/Resources/bin/gmux",
        );
        assert!(matches!(
            classify_install(&app_env),
            InstallKind::GridManaged { .. }
        ));

        let mut env_override =
            base_env("/opt/custom-pinned/bin/gmux", "/opt/custom-pinned/bin/gmux");
        env_override.grid_gmux_cache_dir = Some(PathBuf::from("/opt/custom-pinned"));
        assert!(matches!(
            classify_install(&env_override),
            InstallKind::GridManaged { .. }
        ));
    }

    #[test]
    fn classifies_shll_symlink_to_foreign_binary_as_unmanaged() {
        let env = base_env(
            "/Users/dev/.local/share/shll/bin/gmux",
            "/Users/dev/code/gmux/target/debug/gmux",
        );
        assert!(matches!(
            classify_install(&env),
            InstallKind::Unmanaged { .. }
        ));
    }

    #[test]
    fn classifies_shll_libexec_and_homebrew_cellar() {
        let shll_env = base_env(
            "/Users/dev/.local/share/shll/bin/gmux",
            "/Users/dev/.local/share/shll/libexec/gmux/0.1.4/gmux",
        );
        assert_eq!(classify_install(&shll_env), InstallKind::ShllManaged);

        let brew_env = base_env(
            "/opt/homebrew/bin/gmux",
            "/opt/homebrew/Cellar/gmux/0.1.4/bin/gmux",
        );
        assert_eq!(classify_install(&brew_env), InstallKind::Homebrew);
    }
}

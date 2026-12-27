#!/usr/bin/env bash
set -euo pipefail

# scripts/release.sh — Bump [workspace.package].version in Cargo.toml (and Cargo.lock),
# commit on main, tag v<ver>, and push both main and tag so .github/workflows/release.yml
# builds and publishes the 4-platform pre-release.
#
# Usage: release.sh [version|patch|minor|major] [--dry-run]

usage() {
  cat <<'EOF'
Usage: release.sh [version|patch|minor|major] [--dry-run]

  version    Optional explicit semver (e.g. 0.2.0, v0.2.0, 0.2.0-rc.1) or bump
             keyword: patch, minor, or major.
             Defaults to bumping patch from [workspace.package].version in Cargo.toml.
  --dry-run  Print the resolved version bump and planned actions with zero mutations.
EOF
}

spec=""
dry_run=0

for arg in "$@"; do
  case "$arg" in
    --dry-run)
      dry_run=1
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    -*)
      echo "ERROR: Unknown flag '$arg'." >&2
      echo "" >&2
      usage >&2
      exit 1
      ;;
    *)
      if [ -n "$spec" ]; then
        echo "ERROR: Multiple versions specified: '$spec' and '$arg'." >&2
        exit 1
      fi
      spec="$arg"
      ;;
  esac
done

repo_root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$repo_root"

# ── Parse current [workspace.package].version from Cargo.toml ────────

read_workspace_version() {
  awk '
    /^\[workspace\.package\][[:space:]]*$/ { in_sec = 1; next }
    /^\[/ { in_sec = 0 }
    in_sec && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]*"/ {
      line = $0
      sub(/^[^"]*"/, "", line)
      sub(/".*$/, "", line)
      print line
      exit
    }
  ' "$1"
}

if [ ! -f Cargo.toml ]; then
  echo "ERROR: Cargo.toml not found at repo root '${repo_root}'." >&2
  exit 1
fi

current_ver="$(read_workspace_version Cargo.toml)"
if [ -z "$current_ver" ]; then
  echo "ERROR: Could not parse [workspace.package].version from Cargo.toml." >&2
  exit 1
fi

# ── Resolve next version ─────────────────────────────────────────────

bump_semver() {
  local base="$1" kind="$2"
  local core="${base%%-*}"
  if ! [[ "$core" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
    echo "ERROR: Current version '$base' is not valid semver (X.Y.Z); pass an explicit version." >&2
    exit 1
  fi
  local major="${BASH_REMATCH[1]}"
  local minor="${BASH_REMATCH[2]}"
  local patch="${BASH_REMATCH[3]}"
  case "$kind" in
    patch) patch=$((patch + 1)) ;;
    minor) minor=$((minor + 1)); patch=0 ;;
    major) major=$((major + 1)); minor=0; patch=0 ;;
    *)
      echo "ERROR: Unknown bump kind '$kind'." >&2
      exit 1
      ;;
  esac
  printf '%s.%s.%s\n' "$major" "$minor" "$patch"
}

if [ -z "$spec" ]; then
  next_ver="$(bump_semver "$current_ver" patch)"
else
  case "$spec" in
    patch|minor|major)
      next_ver="$(bump_semver "$current_ver" "$spec")"
      ;;
    *)
      next_ver="${spec#v}"
      if ! [[ "$next_ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
        echo "ERROR: Invalid version '${spec}'. Expected semver (e.g. 0.2.0 or 0.2.0-rc.1) or patch|minor|major." >&2
        exit 1
      fi
      ;;
  esac
fi

tag="v${next_ver}"

# ── Pre-flight checks ────────────────────────────────────────────────

status_porcelain="$(git status --porcelain)"
branch="$(git branch --show-current)"

if [ "$dry_run" -eq 0 ]; then
  if [ -n "$status_porcelain" ]; then
    echo "ERROR: Working tree is not clean. Commit or stash changes first." >&2
    exit 1
  fi

  if [ "$branch" != "main" ]; then
    echo "ERROR: Releases must be cut from branch 'main' (current: '${branch:-detached}')." >&2
    exit 1
  fi

  git fetch origin main --tags --quiet

  behind="$(git rev-list --count HEAD..origin/main)"
  if [ "$behind" -gt 0 ]; then
    echo "ERROR: Local 'main' is ${behind} commit(s) behind origin/main. Pull first." >&2
    exit 1
  fi
fi

if git rev-parse -q --verify "refs/tags/${tag}" >/dev/null 2>&1; then
  echo "ERROR: Tag '${tag}' already exists." >&2
  exit 1
fi

echo "Current version: ${current_ver}"
echo "Next version:    ${next_ver} (tag: ${tag})"

if [ "$dry_run" -eq 1 ]; then
  echo ""
  if [ -n "$status_porcelain" ]; then
    echo "[dry-run] Note: working tree is not clean (would abort without --dry-run)."
  fi
  if [ "$branch" != "main" ]; then
    echo "[dry-run] Note: current branch is '${branch:-detached}', not 'main' (would abort without --dry-run)."
  fi
  if [ "$next_ver" != "$current_ver" ]; then
    echo "[dry-run] Would bump [workspace.package].version in Cargo.toml (${current_ver} -> ${next_ver}),"
    echo "[dry-run] refresh Cargo.lock via 'cargo metadata --format-version 1 --offline',"
    echo "[dry-run] commit 'Release ${tag}', tag '${tag}', and push origin main ${tag}."
  else
    echo "[dry-run] Cargo.toml is already at ${next_ver}; would tag '${tag}' and push origin main ${tag}."
  fi
  exit 0
fi

# ── Update Cargo.toml & Cargo.lock ───────────────────────────────────

update_workspace_version() {
  local file="$1" new_ver="$2"
  local tmp
  tmp="$(mktemp "${file}.tmp.XXXXXX")"
  NEW_VER="$new_ver" awk '
    BEGIN { in_sec = 0; replaced = 0 }
    /^\[workspace\.package\][[:space:]]*$/ { in_sec = 1; print; next }
    /^\[/ { in_sec = 0; print; next }
    in_sec && !replaced && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]*"/ {
      sub(/"[^"]*"/, "\"" ENVIRON["NEW_VER"] "\"")
      replaced = 1
      print
      next
    }
    { print }
    END { if (!replaced) exit 1 }
  ' "$file" > "$tmp"
  chmod 0644 "$tmp"
  mv -f "$tmp" "$file"
}

if [ "$next_ver" != "$current_ver" ]; then
  update_workspace_version Cargo.toml "$next_ver"

  verified_ver="$(read_workspace_version Cargo.toml)"
  if [ "$verified_ver" != "$next_ver" ]; then
    echo "ERROR: Failed to update [workspace.package].version in Cargo.toml (got '${verified_ver}')." >&2
    exit 1
  fi

  # Refresh workspace crate versions in Cargo.lock without touching external deps.
  if ! command -v cargo >/dev/null 2>&1; then
    echo "ERROR: cargo is required to refresh Cargo.lock." >&2
    exit 1
  fi
  cargo metadata --format-version 1 --offline >/dev/null

  git add Cargo.toml Cargo.lock
  if ! git diff --cached --quiet; then
    git commit -m "Release ${tag}"
  fi
fi

git tag "${tag}"

echo "Pushing main and ${tag} to origin..."
git push origin main "${tag}"

echo ""
echo "Release CI triggered for ${tag} (publishes as pre-release first)."
echo "Next: just promote ${tag}"

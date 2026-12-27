#!/usr/bin/env bash
set -euo pipefail

# scripts/promote.sh — Wait for the Release CI run for <tag> to pass and
# promote the GitHub Release off pre-release to Latest.
#
# Usage: promote.sh [tag]

REPO="${HEXOMUX_REPO:-shllai/hexomux}"
WORKFLOW="release.yml"

usage() {
  cat <<'EOF'
Usage: promote.sh [tag]

  tag  Release tag to promote (e.g. v0.1.0 or 0.1.0).
       Defaults to the latest v* tag.
EOF
}

tag=""

for arg in "$@"; do
  case "$arg" in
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
      if [ -n "$tag" ]; then
        echo "ERROR: Multiple tags specified: '$tag' and '$arg'." >&2
        exit 1
      fi
      tag="$arg"
      ;;
  esac
done

if ! command -v gh >/dev/null 2>&1; then
  echo "ERROR: gh CLI is required (https://cli.github.com)." >&2
  exit 1
fi

repo_root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

if [ -z "$tag" ]; then
  git -C "$repo_root" fetch origin --tags --quiet
  tag="$(git -C "$repo_root" tag -l 'v*' --sort=-v:refname | head -n 1)"
  if [ -z "$tag" ]; then
    echo "ERROR: No v* tags found; pass an explicit tag." >&2
    exit 1
  fi
fi

# Normalize bare version (0.1.0 -> v0.1.0)
case "$tag" in
  v*) ;;
  *) tag="v${tag}" ;;
esac

echo "Checking Release workflow for ${tag} on ${REPO}..."

run_id=""
for _ in $(seq 1 15); do
  run_id="$(gh run list --repo "$REPO" --workflow "$WORKFLOW" --limit 20 \
    --json databaseId,headBranch \
    --jq ".[] | select(.headBranch == \"${tag}\") | .databaseId" | head -n 1)"
  if [ -n "$run_id" ]; then
    break
  fi
  sleep 2
done

if [ -z "$run_id" ]; then
  echo "ERROR: Could not find a Release workflow run for tag '${tag}'." >&2
  exit 1
fi

status="$(gh run view "$run_id" --repo "$REPO" --json status,conclusion --jq '"\(.status):\(.conclusion // "")"')"
case "$status" in
  completed:success)
    echo "Release run ${run_id} already succeeded."
    ;;
  completed:*)
    echo "ERROR: Release run ${run_id} finished with '${status}'. Refusing to promote." >&2
    exit 1
    ;;
  *)
    echo "Watching Release run ${run_id}..."
    gh run watch "$run_id" --repo "$REPO" --exit-status
    ;;
esac

# Verify the release has checksums.txt + all 4 platform tarballs before promoting.
ver="${tag#v}"
assets="$(gh release view "$tag" --repo "$REPO" --json assets --jq '.assets[].name')"
for required in \
  "checksums.txt" \
  "hexomux-${ver}-darwin-amd64.tar.gz" \
  "hexomux-${ver}-darwin-arm64.tar.gz" \
  "hexomux-${ver}-linux-amd64.tar.gz" \
  "hexomux-${ver}-linux-arm64.tar.gz"; do
  if ! printf '%s\n' "$assets" | grep -Fxq "$required"; then
    echo "ERROR: Release '${tag}' is missing required asset '${required}'. Refusing to promote." >&2
    exit 1
  fi
done

echo "Promoting ${tag} to Latest release on ${REPO}..."
gh release edit "$tag" --repo "$REPO" --prerelease=false --latest

echo "Done: ${REPO} ${tag} is now Latest."

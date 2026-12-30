#!/usr/bin/env bash
set -euo pipefail

# scripts/test-release.sh — Hermetic test suite for gmux release pipeline:
#   - bash -n syntax checks + YAML validation of release/CI workflows
#   - scripts/build-ghostty-vt-linux.sh arch resolution (x86_64 & aarch64)
#   - scripts/release.sh --dry-run (zero mutation) + full isolated git bump/commit/tag/push
#   - scripts/promote.sh workflow & asset verification + promotion call (stubbed gh)
#   - scripts/package-release.sh tarball + checksums.txt smoke check

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/gmux-release-test.XXXXXX")"
trap 'rm -rf -- "$TMP_ROOT"' EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

assert_eq() {
  local got="$1" want="$2" msg="$3"
  if [ "$got" != "$want" ]; then
    fail "${msg}: got '${got}', want '${want}'"
  fi
}

echo "==> [1/6] Shell syntax checks"
for script in \
  "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" \
  "${REPO_ROOT}/scripts/release.sh" \
  "${REPO_ROOT}/scripts/promote.sh" \
  "${REPO_ROOT}/scripts/package-release.sh" \
  "${REPO_ROOT}/scripts/verify-headless.sh" \
  "${REPO_ROOT}/scripts/test-release.sh"; do
  bash -n "$script" || fail "bash -n failed for ${script}"
done
if command -v shellcheck >/dev/null 2>&1; then
  shellcheck \
    "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" \
    "${REPO_ROOT}/scripts/release.sh" \
    "${REPO_ROOT}/scripts/promote.sh" \
    "${REPO_ROOT}/scripts/package-release.sh" \
    "${REPO_ROOT}/scripts/test-release.sh"
fi

echo "==> [2/6] Workflow YAML validation"
YAML_PY=""
for py in python3 /usr/bin/python3; do
  if command -v "$py" >/dev/null 2>&1 && "$py" -c "import yaml" 2>/dev/null; then
    YAML_PY="$py"
    break
  fi
done
if [ -n "$YAML_PY" ]; then
  "$YAML_PY" - "${REPO_ROOT}/.github/workflows/release.yml" "${REPO_ROOT}/.github/workflows/ci.yml" <<'PY'
import re
import sys
import yaml

SHA_PIN_RE = re.compile(r"^[^@]+@[0-9a-f]{40}$")

for path in sys.argv[1:]:
    with open(path, "r", encoding="utf-8") as fh:
        doc = yaml.safe_load(fh)
    assert isinstance(doc, dict), f"{path} did not parse as mapping"
    assert "jobs" in doc and doc["jobs"], f"{path} missing jobs"
    assert doc.get("permissions") == {"contents": "read"}, (
        f"{path} must declare top-level permissions: contents: read, got {doc.get('permissions')}"
    )
    for job_name, job in doc["jobs"].items():
        for step in job.get("steps", []):
            uses = step.get("uses")
            if uses is not None:
                assert SHA_PIN_RE.match(uses), (
                    f"{path} job '{job_name}' action '{uses}' must be pinned to a 40-char commit SHA"
                )

with open(sys.argv[1], "r", encoding="utf-8") as fh:
    rel = yaml.safe_load(fh)
with open(sys.argv[2], "r", encoding="utf-8") as fh:
    ci = yaml.safe_load(fh)
assert rel["jobs"]["release"].get("permissions") == {"contents": "write"}, (
    "release.yml 'release' job must scope permissions: contents: write"
)
assert "permissions" not in rel["jobs"]["build"], (
    "release.yml 'build' job must inherit read-only top-level permissions"
)
assert ci["jobs"]["ci-gate"].get("if") == "always()", "ci.yml ci-gate must set if: always()"
assert "check" in ci["jobs"]["ci-gate"].get("needs", []), "ci.yml ci-gate must depend on check"
on_cfg = rel.get("on", rel.get(True))
assert "push" in on_cfg and "v*" in on_cfg["push"]["tags"], "release.yml must trigger on push tags v*"
assert "workflow_dispatch" in on_cfg, "release.yml must support workflow_dispatch"
matrix = rel["jobs"]["build"]["strategy"]["matrix"]["include"]
platforms = {(m["os"], m["arch"], m["runner"]) for m in matrix}
expected = {
    ("darwin", "arm64", "macos-15-intel"),
    ("darwin", "amd64", "macos-15-intel"),
    ("linux", "amd64", "ubuntu-24.04"),
    ("linux", "arm64", "ubuntu-24.04-arm"),
}
assert platforms == expected, f"unexpected build matrix: {platforms}"
rel_text = open(sys.argv[1], "r", encoding="utf-8").read()
ci_text = open(sys.argv[2], "r", encoding="utf-8").read()
assert "hexomux" not in rel_text.lower(), "release.yml still references hexomux"
assert "hexomux" not in ci_text.lower(), "ci.yml still references hexomux"
assert "-p gmux --bin gmux" in rel_text and "-p gmux-daemon --bin gmuxd" in rel_text, (
    "release.yml must build gmux and gmuxd"
)
assert "dist/gmux-*.tar.gz" in rel_text, "release.yml must publish gmux-*.tar.gz archives"
print(f"Validated {len(sys.argv) - 1} workflow files (4 native release platforms verified)")
PY
elif command -v yq >/dev/null 2>&1; then
  yq eval '.' "${REPO_ROOT}/.github/workflows/release.yml" >/dev/null
  yq eval '.' "${REPO_ROOT}/.github/workflows/ci.yml" >/dev/null
  echo "Validated workflow YAML via yq"
else
  echo "Neither PyYAML nor yq available; skipping deep YAML parse"
fi

echo "==> [3/6] Arch-aware Linux libghostty-vt helper checks"
assert_eq \
  "$(GMUX_LINUX_ARCH=x86_64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-arch)" \
  "x86_64" "x86_64 arch"
assert_eq \
  "$(GMUX_LINUX_ARCH=amd64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-arch)" \
  "x86_64" "amd64 normalized to x86_64"
assert_eq \
  "$(GMUX_LINUX_ARCH=aarch64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-arch)" \
  "aarch64" "aarch64 arch"
assert_eq \
  "$(GMUX_LINUX_ARCH=arm64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-arch)" \
  "aarch64" "arm64 normalized to aarch64"
assert_eq \
  "$(HOME=/tmp/h GMUX_LINUX_ARCH=x86_64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-cache-dir)" \
  "/tmp/h/.cache/gmux-ghostty-vt/1.0.1/linux-x86_64" "x86_64 cache dir"
assert_eq \
  "$(HOME=/tmp/h GMUX_LINUX_ARCH=aarch64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-cache-dir)" \
  "/tmp/h/.cache/gmux-ghostty-vt/1.0.1/linux-aarch64" "aarch64 cache dir"
assert_eq \
  "$(GMUX_LINUX_ARCH=x86_64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-zig-url)" \
  "https://ziglang.org/download/0.17.1/zig-x86_64-linux-0.17.1.tar.xz" "x86_64 zig url"
assert_eq \
  "$(GMUX_LINUX_ARCH=aarch64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-zig-url)" \
  "https://ziglang.org/download/0.17.1/zig-aarch64-linux-0.17.1.tar.xz" "aarch64 zig url"
if GMUX_LINUX_ARCH=riscv64 "${REPO_ROOT}/scripts/build-ghostty-vt-linux.sh" --print-arch >/dev/null 2>&1; then
  fail "expected riscv64 to fail"
fi

echo "==> [4/6] scripts/release.sh --dry-run + isolated git bump/commit/tag/push"
# Real-repo --dry-run checks (zero mutations)
before_toml="$(cat "${REPO_ROOT}/Cargo.toml")"
before_lock_sum="$(cksum "${REPO_ROOT}/Cargo.lock")"
dry_out="$("${REPO_ROOT}/scripts/release.sh" --dry-run)"
printf '%s\n' "$dry_out" | grep -Fq "[dry-run]" || fail "missing [dry-run] banner"
assert_eq "$(cat "${REPO_ROOT}/Cargo.toml")" "$before_toml" "Cargo.toml mutated during --dry-run"
assert_eq "$(cksum "${REPO_ROOT}/Cargo.lock")" "$before_lock_sum" "Cargo.lock mutated during --dry-run"

dry_minor="$("${REPO_ROOT}/scripts/release.sh" minor --dry-run)"
printf '%s\n' "$dry_minor" | grep -Eq 'Next version:[[:space:]]+[0-9]+\.[0-9]+\.0 \(tag: v[0-9]+\.[0-9]+\.0\)' \
  || fail "minor dry-run did not compute .0 patch: ${dry_minor}"

dry_explicit="$("${REPO_ROOT}/scripts/release.sh" v9.8.7-rc.1 --dry-run)"
printf '%s\n' "$dry_explicit" | grep -Fq "Next version:    9.8.7-rc.1 (tag: v9.8.7-rc.1)" \
  || fail "explicit dry-run mismatch: ${dry_explicit}"

if "${REPO_ROOT}/scripts/release.sh" not-a-version --dry-run >/dev/null 2>&1; then
  fail "expected invalid semver to fail"
fi

# Isolated git repo + bare origin fixture for full release.sh execution
bare_origin="${TMP_ROOT}/origin.git"
fixture_repo="${TMP_ROOT}/repo"
git init --bare -q "$bare_origin"
mkdir -p "${fixture_repo}/scripts" "${fixture_repo}/crates/demo/src"
cp "${REPO_ROOT}/scripts/release.sh" "${fixture_repo}/scripts/release.sh"
cat > "${fixture_repo}/Cargo.toml" <<'EOF'
[workspace]
resolver = "2"
members = ["crates/demo"]

[workspace.package]
version = "0.1.0"
edition = "2021"
EOF
cat > "${fixture_repo}/crates/demo/Cargo.toml" <<'EOF'
[package]
name = "demo"
version.workspace = true
edition.workspace = true
EOF
cat > "${fixture_repo}/crates/demo/src/lib.rs" <<'EOF'
pub fn ok() -> bool { true }
EOF
(
  cd "$fixture_repo"
  cargo metadata --format-version 1 --offline >/dev/null
  git init -q -b main
  git config user.name "Test User"
  git config user.email "test@example.com"
  git remote add origin "$bare_origin"
  git add .
  git commit -q -m "initial"
  git push -q -u origin main

  # Reject non-main branch
  git checkout -q -b feat-test
  if ./scripts/release.sh 0.1.1 >/dev/null 2>&1; then
    fail "release.sh should reject non-main branch"
  fi
  git checkout -q main

  # Reject dirty working tree
  echo "// dirty" >> crates/demo/src/lib.rs
  if ./scripts/release.sh 0.1.1 >/dev/null 2>&1; then
    fail "release.sh should reject dirty working tree"
  fi
  git checkout -q -- crates/demo/src/lib.rs

  # Execute real bump + commit + tag + push against bare origin
  ./scripts/release.sh >/dev/null
  grep -Fq 'version = "0.1.1"' Cargo.toml || fail "Cargo.toml not bumped to 0.1.1"
  grep -Fq 'version = "0.1.1"' Cargo.lock || fail "Cargo.lock not updated to 0.1.1"
  assert_eq "$(git log -1 --pretty=%s)" "Release v0.1.1" "commit message"
  git rev-parse -q --verify refs/tags/v0.1.1 >/dev/null || fail "local tag v0.1.1 missing"
  git --git-dir="$bare_origin" rev-parse -q --verify refs/tags/v0.1.1 >/dev/null || fail "remote tag v0.1.1 missing"

  # Reject duplicate tag
  if ./scripts/release.sh 0.1.1 >/dev/null 2>&1; then
    fail "release.sh should reject existing tag v0.1.1"
  fi
)

echo "==> [5/6] scripts/promote.sh checks (stubbed gh)"
promo_bin="${TMP_ROOT}/promo-bin"
mkdir -p "$promo_bin"
cp "${REPO_ROOT}/scripts/promote.sh" "${fixture_repo}/scripts/promote.sh"
cat > "${promo_bin}/gh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "${PROMOTE_LOG}"
case "$1 $2" in
  "run list")
    echo "123456"
    ;;
  "run view")
    echo "${PROMOTE_STATUS:-completed:success}"
    ;;
  "release view")
    if [ "${PROMOTE_MISSING_ASSET:-0}" = "1" ]; then
      printf '%s\n' \
        "checksums.txt" \
        "gmux-0.1.1-darwin-amd64.tar.gz" \
        "gmux-0.1.1-linux-amd64.tar.gz"
    else
      printf '%s\n' \
        "checksums.txt" \
        "gmux-0.1.1-darwin-amd64.tar.gz" \
        "gmux-0.1.1-darwin-arm64.tar.gz" \
        "gmux-0.1.1-linux-amd64.tar.gz" \
        "gmux-0.1.1-linux-arm64.tar.gz"
    fi
    ;;
  "release edit")
    ;;
  *)
    echo "unexpected gh invocation: $*" >&2
    exit 1
    ;;
esac
STUB
chmod +x "${promo_bin}/gh"

promo_log="${TMP_ROOT}/promote.log"
: > "$promo_log"
(
  cd "$fixture_repo"
  # Default tag (picks latest v0.1.1) succeeds and promotes
  PATH="${promo_bin}:${PATH}" PROMOTE_LOG="$promo_log" ./scripts/promote.sh >/dev/null
  grep -Fq "release edit v0.1.1 --repo shllai/gmux --prerelease=false --latest" "$promo_log" \
    || fail "promote.sh did not call gh release edit for v0.1.1"

  # Refuses failed CI run
  if PATH="${promo_bin}:${PATH}" PROMOTE_LOG="$promo_log" PROMOTE_STATUS="completed:failure" \
      ./scripts/promote.sh 0.1.1 >/dev/null 2>&1; then
    fail "promote.sh should refuse failed release run"
  fi

  # Refuses incomplete release assets
  if PATH="${promo_bin}:${PATH}" PROMOTE_LOG="$promo_log" PROMOTE_MISSING_ASSET=1 \
      ./scripts/promote.sh v0.1.1 >/dev/null 2>&1; then
    fail "promote.sh should refuse incomplete release assets"
  fi
)

echo "==> [6/6] Local tarball + checksums.txt smoke check"
bin_dir=""
if [ -x "${REPO_ROOT}/target/release/gmux" ] && [ -x "${REPO_ROOT}/target/release/gmuxd" ]; then
  bin_dir="${REPO_ROOT}/target/release"
elif [ -x "${REPO_ROOT}/target/debug/gmux" ] && [ -x "${REPO_ROOT}/target/debug/gmuxd" ]; then
  bin_dir="${REPO_ROOT}/target/debug"
fi

if [ -n "$bin_dir" ]; then
  host_os="$(uname -s | tr '[:upper:]' '[:lower:]')"
  case "$(uname -m)" in
    x86_64|amd64) host_arch="amd64" ;;
    aarch64|arm64) host_arch="arm64" ;;
    *) fail "unsupported host arch $(uname -m)" ;;
  esac
  ws_ver="$(awk '
    /^\[workspace\.package\][[:space:]]*$/ { in_sec = 1; next }
    /^\[/ { in_sec = 0 }
    in_sec && /^[[:space:]]*version[[:space:]]*=[[:space:]]*"[^"]*"/ {
      line = $0; sub(/^[^"]*"/, "", line); sub(/".*$/, "", line); print line; exit
    }
  ' "${REPO_ROOT}/Cargo.toml")"

  pkg_out="${TMP_ROOT}/dist"
  "${REPO_ROOT}/scripts/package-release.sh" \
    --version "$ws_ver" \
    --os "$host_os" \
    --arch "$host_arch" \
    --bin-dir "$bin_dir" \
    --out-dir "$pkg_out" >/dev/null

  tarball="gmux-${ws_ver}-${host_os}-${host_arch}.tar.gz"
  [ -f "${pkg_out}/${tarball}" ] || fail "missing tarball ${tarball}"

  # Verify tarball contains exactly gmux and gmuxd at root
  entries="$(tar -tzf "${pkg_out}/${tarball}" | LC_ALL=C sort)"
  assert_eq "$entries" "$(printf 'gmux\ngmuxd')" "tarball entries"

  # Verify checksums.txt generation & verification
  (
    cd "$pkg_out"
    if command -v sha256sum >/dev/null 2>&1; then
      LC_ALL=C sha256sum -- *.tar.gz > checksums.txt
      LC_ALL=C sha256sum -c checksums.txt >/dev/null
    else
      LC_ALL=C shasum -a 256 -- *.tar.gz > checksums.txt
      LC_ALL=C shasum -a 256 -c checksums.txt >/dev/null
    fi
    grep -Eq "^[0-9a-f]{64}  ${tarball}$" checksums.txt || fail "checksums.txt line format mismatch"
  )
  echo "Smoke-verified ${tarball} + checksums.txt"
else
  echo "Skipping tarball binary smoke check (binaries not built yet)"
fi

echo "ALL GMUX RELEASE PIPELINE TESTS PASSED."

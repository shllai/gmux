#!/usr/bin/env bash
set -euo pipefail

# Build and cache the pinned libghostty-vt 1.0.1 static library on Linux
# (supports both x86_64 and aarch64 hosts).
# Outputs:
#   <OUT_DIR>/lib/libghostty-vt.a
#   <OUT_DIR>/include/ghostty/vt.h
#
# Usage:
#   scripts/build-ghostty-vt-linux.sh [OUT_DIR]
#   scripts/build-ghostty-vt-linux.sh --print-arch
#   scripts/build-ghostty-vt-linux.sh --print-cache-dir
#   scripts/build-ghostty-vt-linux.sh --print-zig-url
# Then export:
#   export GHOSTTY_VT_LIB_DIR="<OUT_DIR>/lib"
#   export GHOSTTY_VT_INCLUDE_DIR="<OUT_DIR>/include"

VERSION="1.0.1"
ZIG_VERSION="0.17.1"
SRC_URL="https://release.files.ghostty.org/libghostty-vt/${VERSION}/libghostty-vt-${VERSION}.tar.gz"
SRC_SHA256="333dfce97641ef9b536bb9e08907ad86abaaada50e8f7417b70d9284adef37aa"
DEPS_URL="https://release.files.ghostty.org/libghostty-vt/${VERSION}/libghostty-vt-${VERSION}-deps.tar.gz"
DEPS_SHA256="91a4e10960a52bf5bf4b15aa2a2cddaff8a89d6cd903d3055bda4fd17de3356d"

RAW_ARCH="${HEXOMUX_LINUX_ARCH:-$(uname -m)}"
case "$RAW_ARCH" in
  x86_64|amd64)
    ARCH="x86_64"
    ZIG_TARGET="x86_64-linux-gnu"
    ;;
  aarch64|arm64)
    ARCH="aarch64"
    ZIG_TARGET="aarch64-linux-gnu"
    ;;
  *)
    echo "Unsupported Linux architecture: ${RAW_ARCH}" >&2
    exit 1
    ;;
esac

DEFAULT_CACHE_DIR="${HOME}/.cache/hexomux-ghostty-vt/${VERSION}/linux-${ARCH}"
ZIG_URL="https://ziglang.org/download/${ZIG_VERSION}/zig-${ARCH}-linux-${ZIG_VERSION}.tar.xz"

case "${1:-}" in
  --print-arch)
    printf '%s\n' "$ARCH"
    exit 0
    ;;
  --print-cache-dir)
    printf '%s\n' "$DEFAULT_CACHE_DIR"
    exit 0
    ;;
  --print-zig-url)
    printf '%s\n' "$ZIG_URL"
    exit 0
    ;;
  -h|--help)
    cat <<EOF
Usage: $(basename "$0") [OUT_DIR]
       $(basename "$0") --print-arch | --print-cache-dir | --print-zig-url

Builds and caches libghostty-vt ${VERSION} for Linux (${ARCH}) using Zig ${ZIG_VERSION}.
Default cache directory: ${DEFAULT_CACHE_DIR}
Zig tarball URL:         ${ZIG_URL}
EOF
    exit 0
    ;;
  -*)
    echo "Unknown flag: $1" >&2
    exit 1
    ;;
esac

OUT_DIR="${1:-${DEFAULT_CACHE_DIR}}"
LIB_FILE="${OUT_DIR}/lib/libghostty-vt.a"
HDR_FILE="${OUT_DIR}/include/ghostty/vt.h"
STAMP_FILE="${OUT_DIR}/.sha256"

if [[ -f "$LIB_FILE" && -f "$HDR_FILE" && -f "$STAMP_FILE" ]] && [[ "$(cat "$STAMP_FILE")" == "${SRC_SHA256}" ]]; then
  echo "Using cached libghostty-vt ${VERSION} (${ARCH}) at ${OUT_DIR}"
  exit 0
fi

# Locate Zig 0.17.x
ZIG_BIN="${ZIG:-}"
if [[ -z "$ZIG_BIN" ]]; then
  if command -v zig >/dev/null 2>&1 && zig version 2>/dev/null | grep -q '^0\.17\.'; then
    ZIG_BIN="$(command -v zig)"
  elif [[ -x "${HOME}/.local/share/mise/installs/zig/${ZIG_VERSION}/zig" ]]; then
    ZIG_BIN="${HOME}/.local/share/mise/installs/zig/${ZIG_VERSION}/zig"
  fi
fi

if [[ -z "$ZIG_BIN" ]]; then
  echo "Zig 0.17.x not found. Set ZIG=/path/to/zig or install Zig ${ZIG_VERSION} (${ZIG_URL})." >&2
  exit 1
fi

echo "Building libghostty-vt ${VERSION} for ${ZIG_TARGET} using $("$ZIG_BIN" version)..."
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/hexomux-ghostty-vt.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT

curl -fsSL "$SRC_URL" -o "${WORK_DIR}/src.tar.gz"
echo "${SRC_SHA256}  ${WORK_DIR}/src.tar.gz" | sha256sum -c -

curl -fsSL "$DEPS_URL" -o "${WORK_DIR}/deps.tar.gz"
echo "${DEPS_SHA256}  ${WORK_DIR}/deps.tar.gz" | sha256sum -c -

tar -xzf "${WORK_DIR}/src.tar.gz" -C "$WORK_DIR"
tar -xzf "${WORK_DIR}/deps.tar.gz" -C "$WORK_DIR"

SRC_DIR="${WORK_DIR}/libghostty-vt-${VERSION}"
DEPS_DIR="${WORK_DIR}/libghostty-vt-${VERSION}-deps"
VER_STR="$VERSION"
if [[ -f "${SRC_DIR}/VERSION" ]]; then
  VER_STR="$(tr -d '[:space:]' < "${SRC_DIR}/VERSION")"
fi
LIB_VER_STR="$VERSION"
if [[ -f "${SRC_DIR}/LIB_VERSION" ]]; then
  LIB_VER_STR="$(tr -d '[:space:]' < "${SRC_DIR}/LIB_VERSION")"
fi

mkdir -p "$OUT_DIR"
(
  cd "$SRC_DIR"
  ZIG_GLOBAL_CACHE_DIR="${WORK_DIR}/zig-global" "$ZIG_BIN" build \
    -Demit-lib-vt \
    -Doptimize=ReleaseFast \
    -Dsimd=true \
    "-Dtarget=${ZIG_TARGET}" \
    -Dcpu=baseline \
    "-Dversion-string=${VER_STR}" \
    "-Dlib-version-string=${LIB_VER_STR}" \
    -Demit-xcframework=false \
    -Demit-themes=false \
    --prefix "$OUT_DIR" \
    --cache-dir "${WORK_DIR}/zig-cache" \
    --system "$DEPS_DIR"
)

if [[ ! -f "$LIB_FILE" || ! -f "$HDR_FILE" ]]; then
  echo "Expected outputs missing under ${OUT_DIR}" >&2
  exit 1
fi

# Only the static archive + headers are needed for Rust linking; prune shared libs from cache.
rm -f "${OUT_DIR}"/lib/libghostty-vt.so*

printf '%s\n' "$SRC_SHA256" > "$STAMP_FILE"
echo "Cached libghostty-vt ${VERSION} (${ARCH}) at ${OUT_DIR}"

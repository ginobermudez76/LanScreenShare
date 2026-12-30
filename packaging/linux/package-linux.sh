#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${1:-${REPO_ROOT}/dist/linux/AppDir}"

cd "${REPO_ROOT}"
cargo build --release -p ffi_bridge -p linux_wayland --locked

mkdir -p "${OUT_DIR}/usr/lib" "${OUT_DIR}/usr/share/doc/lanscreenshare"
cp -f "${REPO_ROOT}/target/release/libffi_bridge.so" "${OUT_DIR}/usr/lib/"
cp -f "${REPO_ROOT}/LICENSE" "${OUT_DIR}/usr/share/doc/lanscreenshare/"
cp -f "${REPO_ROOT}/THIRD-PARTY-NOTICES.md" "${OUT_DIR}/usr/share/doc/lanscreenshare/"

echo "Linux Rust+FFI AppDir staged in ${OUT_DIR}"

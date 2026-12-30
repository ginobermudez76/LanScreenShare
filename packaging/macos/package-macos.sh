#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${1:-${REPO_ROOT}/dist/macos}"

cd "${REPO_ROOT}"
cargo build --release -p ffi_bridge -p macos_native --locked

mkdir -p "${OUT_DIR}/lib" "${OUT_DIR}/notices"
cp -f "${REPO_ROOT}/target/release/libffi_bridge.dylib" "${OUT_DIR}/lib/"
cp -f "${REPO_ROOT}/LICENSE" "${OUT_DIR}/notices/"
cp -f "${REPO_ROOT}/THIRD-PARTY-NOTICES.md" "${OUT_DIR}/notices/"

echo "macOS Rust+FFI artifacts staged in ${OUT_DIR}"

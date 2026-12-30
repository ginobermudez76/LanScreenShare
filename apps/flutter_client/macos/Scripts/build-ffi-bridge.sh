#!/bin/bash
# Xcode build phase: compiles crates/ffi_bridge for every requested architecture
# and merges the slices into ${BUILT_PRODUCTS_DIR}/libffi_bridge.a.
set -euo pipefail

export PATH="${CARGO_HOME:-${HOME}/.cargo}/bin:/opt/homebrew/bin:/usr/local/bin:${PATH}"
REPO_ROOT="$(cd "${PROJECT_DIR}/../../.." && pwd)"
CARGO_OUT="${REPO_ROOT}/target"

if ! command -v cargo >/dev/null; then
  echo "error: cargo not found. Install Rust from https://rustup.rs" >&2
  exit 1
fi

profile_dir="release"
profile_flags=(--release)
if [[ "${CONFIGURATION}" == "Debug" ]]; then
  profile_dir="debug"
  profile_flags=(--profile dev)
fi

rust_target() {
  local arch="$1"
  case "${arch}" in
    arm64) echo "aarch64-apple-darwin" ;;
    x86_64) echo "x86_64-apple-darwin" ;;
    *) echo "error: unsupported architecture ${arch}" >&2; return 1 ;;
  esac
}

cd "${REPO_ROOT}"
slices=()
for arch in ${ARCHS}; do
  target="$(rust_target "${arch}")"
  cargo build -p ffi_bridge --lib --locked --target "${target}" \
    --target-dir "${CARGO_OUT}" "${profile_flags[@]}"
  slices+=("${CARGO_OUT}/${target}/${profile_dir}/libffi_bridge.a")
done

mkdir -p "${BUILT_PRODUCTS_DIR}"
lipo -create "${slices[@]}" -output "${BUILT_PRODUCTS_DIR}/libffi_bridge.a"

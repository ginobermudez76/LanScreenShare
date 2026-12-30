#!/usr/bin/env bash
# Builds the universal LanScreenShare.app and its .dmg.
#
# Usage: package-macos.sh [output directory]
#
# Optional environment:
#   CODESIGN_IDENTITY  "Developer ID Application: ..." (default: ad-hoc signature)
#   NOTARY_PROFILE     notarytool keychain profile; requires CODESIGN_IDENTITY
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CLIENT_DIR="${REPO_ROOT}/apps/flutter_client"
OUT_DIR="${1:-${REPO_ROOT}/dist/macos}"
IDENTITY="${CODESIGN_IDENTITY:--}"
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
APP="${OUT_DIR}/LanScreenShare.app"
DMG="${OUT_DIR}/LanScreenShare.dmg"

if [[ -n "${NOTARY_PROFILE}" && "${IDENTITY}" == "-" ]]; then
  echo "error: NOTARY_PROFILE requires CODESIGN_IDENTITY" >&2
  exit 1
fi

build_app() {
  (cd "${REPO_ROOT}" && rustup target add aarch64-apple-darwin x86_64-apple-darwin)
  (cd "${CLIENT_DIR}" && flutter pub get --enforce-lockfile && flutter build macos --release)
  mkdir -p "${OUT_DIR}"
  rm -rf "${APP}" "${DMG}"
  ditto "${CLIENT_DIR}/build/macos/Build/Products/Release/LanScreenShare.app" "${APP}"
}

add_notices() {
  local notices="${APP}/Contents/Resources/Legal"
  mkdir -p "${notices}"
  cp "${REPO_ROOT}/LICENSE" "${REPO_ROOT}/THIRD-PARTY-NOTICES.md" "${notices}/"
  cp "$(cd "${REPO_ROOT}" && rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" \
    "${notices}/RUST-STANDARD-LIBRARY.html"
  (cd "${REPO_ROOT}" && python3 packaging/macos/collect_rust_notices.py) >"${notices}/RUST-CRATES.txt"
}

sign() {
  local options=(--force --sign "${IDENTITY}")
  if [[ "${IDENTITY}" != "-" ]]; then
    options+=(--options runtime --timestamp)
  fi
  find "${APP}/Contents/Frameworks" -mindepth 1 -maxdepth 1 \
    -exec codesign "${options[@]}" {} \;
  codesign "${options[@]}" \
    --entitlements "${CLIENT_DIR}/macos/Runner/Release.entitlements" "${APP}"
}

verify_app() {
  local arch archs file
  codesign --verify --deep --strict "${APP}"
  archs="$(lipo -archs "${APP}/Contents/MacOS/LanScreenShare")"
  for arch in arm64 x86_64; do
    if [[ " ${archs} " != *" ${arch} "* ]]; then
      echo "error: ${arch} slice missing (found: ${archs})" >&2
      return 1
    fi
  done
  for file in LICENSE THIRD-PARTY-NOTICES.md RUST-CRATES.txt RUST-STANDARD-LIBRARY.html; do
    if [[ ! -s "${APP}/Contents/Resources/Legal/${file}" ]]; then
      echo "error: legal notice ${file} missing" >&2
      return 1
    fi
  done
}

create_dmg() {
  local staging
  staging="$(mktemp -d)"
  ditto "${APP}" "${staging}/LanScreenShare.app"
  ln -s /Applications "${staging}/Applications"
  hdiutil create -quiet -volname LanScreenShare -srcfolder "${staging}" -format UDZO "${DMG}"
  rm -rf "${staging}"
}

notarize() {
  codesign --force --timestamp --sign "${IDENTITY}" "${DMG}"
  xcrun notarytool submit "${DMG}" --keychain-profile "${NOTARY_PROFILE}" --wait
  xcrun stapler staple "${DMG}"
}

build_app
add_notices
sign
verify_app
create_dmg
if [[ -n "${NOTARY_PROFILE}" ]]; then
  notarize
fi
echo "macOS package ready in ${OUT_DIR}"

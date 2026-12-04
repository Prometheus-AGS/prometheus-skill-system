#!/usr/bin/env bash
# install-openspec.sh — install the pack-pinned standalone OpenSpec CLI.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${PROMETHEUS_COMMAND_DIRECTORY:-${HOME}/.local/bin}"
DRY_RUN=false

while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run) DRY_RUN=true; shift ;;
    --help|-h)
      sed -n '1,3p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
done

PINNED_VERSION="$(node -e 'const fs=require("node:fs"); const p=process.argv[1]; const v=JSON.parse(fs.readFileSync(p,"utf8")).engines.openspec.pinnedVersion; if (!/^[0-9]+\.[0-9]+\.[0-9]+$/.test(v)) process.exit(2); process.stdout.write(v)' "$REPO_ROOT/config/spec-engines.json")"
DEST="${BIN_DIR}/openspec"
RECEIPT="${DEST}.prometheus-receipt.json"

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

installed_version() {
  [ -x "$DEST" ] || return 1
  "$DEST" --version 2>/dev/null
}

valid_install() {
  local version digest
  version="$(installed_version)" || return 1
  [ "$version" = "$PINNED_VERSION" ] || return 1
  [ -f "$RECEIPT" ] || return 1
  digest="$(hash_file "$DEST")" || return 1
  node -e 'const fs=require("node:fs"); const [receiptPath,version,digest]=process.argv.slice(1); const r=JSON.parse(fs.readFileSync(receiptPath,"utf8")); if(r.schemaVersion!==1||r.version!==version||r.binarySha256!==digest||r.archiveSha256Verified!==true)process.exit(1)' "$RECEIPT" "$PINNED_VERSION" "$digest"
}

if valid_install; then
  echo "  ✅ OpenSpec ${PINNED_VERSION} already installed with verified receipt at ${DEST}"
  exit 0
fi

if $DRY_RUN; then
  echo "  → [dry-run] would install standalone OpenSpec ${PINNED_VERSION} at ${DEST}"
  echo "  → [dry-run] upstream installer verifies the detected platform archive against the pinned release SHA256SUMS"
  echo "  → [dry-run] would verify successful version readback and write a binary-hash installation receipt"
  exit 0
fi

mkdir -p "$BIN_DIR"
if ! curl -fsSL https://openspec.dev/cli/install.sh | \
  OPENSPEC_VERSION="v${PINNED_VERSION}" \
  OPENSPEC_INSTALL_DIR="$BIN_DIR" \
  OPENSPEC_INSTALL_NAME=openspec \
  sh; then
  echo "  ❌ OpenSpec ${PINNED_VERSION} installation failed; the existing package-manager installations were not changed" >&2
  exit 1
fi

if ! ACTUAL_VERSION="$(installed_version)"; then
  echo "  ❌ OpenSpec version command failed for ${DEST}" >&2
  exit 1
fi
if [ "$ACTUAL_VERSION" != "$PINNED_VERSION" ]; then
  echo "  ❌ OpenSpec version readback failed: expected ${PINNED_VERSION}, got ${ACTUAL_VERSION}" >&2
  exit 1
fi

BINARY_SHA256="$(hash_file "$DEST")"
node -e 'const fs=require("node:fs"); const [receiptPath,version,binarySha256]=process.argv.slice(1); const temporary=`${receiptPath}.${process.pid}.tmp`; const receipt={schemaVersion:1,version,binarySha256,archiveSha256Verified:true,verificationSource:"official OpenSpec installer and pinned release SHA256SUMS"}; fs.writeFileSync(temporary,JSON.stringify(receipt,null,2)+"\n",{mode:0o600}); fs.renameSync(temporary,receiptPath)' "$RECEIPT" "$ACTUAL_VERSION" "$BINARY_SHA256"

echo "  ✅ OpenSpec ${ACTUAL_VERSION} → ${DEST} (platform archive checksum and binary receipt verified)"
RESOLVED="$(command -v openspec 2>/dev/null || true)"
if [ "$RESOLVED" != "$DEST" ]; then
  echo "  ⚠️  PATH resolves openspec as ${RESOLVED:-unavailable}, not ${DEST}; update PATH for this shell if needed"
fi
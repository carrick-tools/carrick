#!/usr/bin/env bash
# Prove a packed cloud package does what the cloud runner asks of it, installed
# the way the runner image installs it (carrick#5701). Run on linux-arm64, with
# Node 24 and the npm registry reachable.
#
#   npm/cloud/prove.sh <tarball>
#
# The scanner falls back to a source checkout's src/sidecar when no compiler
# engine sits beside it, so a wrong layout could pass in a checkout. The scan
# therefore checks that the running engine is the installed one.
set -euo pipefail

tarball="$(cd "$(dirname "${1:?usage: prove.sh <tarball>}")" && pwd)/$(basename "$1")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "::error::cloud package: $*" >&2; exit 1; }

# What the npm wrapper or a caller could set, and the runner never does.
unset CARRICK_BIN CARRICK_SIDECAR_DIR CARRICK_TSRS_ADDON

version="$(node -p "require('$repo/npm/carrick/package.json').version")"
native="$(node -p "require('$repo/npm/carrick/package.json').dependencies['typescript-native'].split('@').pop()")"
npm install --prefix "$work/home" --no-save --ignore-scripts --omit=optional --no-audit --no-fund \
  "$tarball" "@typescript/typescript-linux-arm64@$native"
carrick="$work/home/node_modules/.bin/carrick"
home="$work/home/node_modules/@carrick-tools/cloud-linux-arm64"

[ ! -e "$work/home/node_modules/carrick" ] || fail "it installs the customer package"
got="$("$carrick" --version)"
[ "$got" = "carrick $version" ] || fail "--version says '$got', want 'carrick $version'"
[ -x "$home/scripts/install-scanned-deps.sh" ] || fail "the install script is missing or not executable"

cp -R "$repo/examples/express-single" "$work/repo"
CARRICK_CLI="$carrick" CARRICK_INSTALL_UNTRUSTED=1 bash "$home/scripts/install-scanned-deps.sh" detect "$work/repo" \
  || fail "the install script cannot ask the scanner for its plan"

CARRICK_INTERNAL_SCAN=1 CARRICK_MOCK_ALL=1 CARRICK_ALLOW_UNPREPARED=1 CARRICK_TYPE_ENGINE=tsrs-all \
  "$carrick" "$work/repo" --verbose >"$work/scan.log" 2>&1 || { cat "$work/scan.log"; fail "the scan failed"; }
engine="$home/sidecar/dist/src/index.js"
grep -E "Found sidecar at|infer engine:" "$work/scan.log" || true
found="$(sed -n 's/.*Found sidecar at: //p' "$work/scan.log" | head -1)"
[ -n "$found" ] && [ "$(realpath "$found")" = "$(realpath "$engine")" ] \
  || { cat "$work/scan.log"; fail "the scan used the compiler engine at '$found', not the installed one"; }
grep -q "infer engine: tsrs" "$work/scan.log" || { cat "$work/scan.log"; fail "the scan log does not say tsrs answered"; }

# The type verdict runs pnpm and TypeScript 7 from the install.
node "$repo/npm/carrick/scripts/verdict-probe.mjs" --sidecar "$home/sidecar"
echo "cloud package ok: $got"

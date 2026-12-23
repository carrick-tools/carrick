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
unset CARRICK_BIN CARRICK_SIDECAR_DIR

tsrs="$(node -p "require('$repo/src/sidecar/package.json').devDependencies.tsrs")"
version="$(node -p "require('$repo/npm/carrick/package.json').version")"
# The judge's compiler is tsrs, and its platform package is a plain dependency
# of the cloud package, so this install needs nothing named by hand.
npm install --prefix "$work/home" --no-save --ignore-scripts --omit=optional --no-audit --no-fund "$tarball"
carrick="$work/home/node_modules/.bin/carrick"
home="$work/home/node_modules/@carrick-tools/cloud-linux-arm64"

[ ! -e "$work/home/node_modules/carrick" ] || fail "it installs the customer package"
# No TypeScript 6 (the engine is one bundle on the compiler layer) and no
# TypeScript 7 (the compiler is tsrs) anywhere in the installed tree, and its size.
node "$repo/scripts/installed-tree.mjs" "$work/home/node_modules" --no-typescript-7 \
  || fail "TypeScript 6 or 7 is in the installed tree"
[ "$(node -p "require('$work/home/node_modules/typescript-native/package.json').name")" = tsrs ] \
  || fail "typescript-native is not tsrs"
got="$("$carrick" --version)"
[ "$got" = "carrick $version" ] || fail "--version says '$got', want 'carrick $version'"
[ -x "$home/scripts/install-scanned-deps.sh" ] || fail "the install script is missing or not executable"

cp -R "$repo/examples/express-single" "$work/repo"
CARRICK_CLI="$carrick" CARRICK_INSTALL_UNTRUSTED=1 bash "$home/scripts/install-scanned-deps.sh" detect "$work/repo" \
  || fail "the install script cannot ask the scanner for its plan"

CARRICK_INTERNAL_SCAN=1 CARRICK_MOCK_ALL=1 CARRICK_ALLOW_UNPREPARED=1 \
  "$carrick" "$work/repo" --verbose >"$work/scan.log" 2>&1 || { cat "$work/scan.log"; fail "the scan failed"; }
engine="$home/sidecar/dist/src/index.js"
grep -E "Found sidecar at|compiler layer:" "$work/scan.log" || true
found="$(sed -n 's/.*Found sidecar at: //p' "$work/scan.log" | head -1)"
[ -n "$found" ] && [ "$(realpath "$found")" = "$(realpath "$engine")" ] \
  || { cat "$work/scan.log"; fail "the scan used the compiler engine at '$found', not the installed one"; }
grep -q "compiler layer: tsrs $tsrs" "$work/scan.log" \
  || { cat "$work/scan.log"; fail "the scan log does not say the compiler layer started tsrs $tsrs"; }
# The walk identity the package states: the layer, over tsrs, on the engine's library files.
[ "$(node -p "JSON.stringify(require('$home/sidecar/walk-compiler.json'))")" = '{"engine":"layer","lang":"7.1","lib":"6.0.2"}' ] \
  || fail "sidecar/walk-compiler.json is $(cat "$home/sidecar/walk-compiler.json")"

# The tools a model reads source with (`carrick __tsq`, the cloud's pair judge):
# one definition, answered from the installed engine's second entry.
tsq="$(printf '%s\n' '{"op":"def","file":"index.ts","quote":"res: Response<User[]>","symbol":"User"}' \
  | "$carrick" __tsq "$work/repo" 2>"$work/tsq.log")" || { cat "$work/tsq.log"; fail "carrick __tsq failed"; }
node -e 'const a = JSON.parse(process.argv[1]); if (!a.ok || !/interface User/.test(a.text)) process.exit(1)' "$tsq" \
  || { cat "$work/tsq.log"; fail "carrick __tsq did not answer the definition: $tsq"; }
grep -q "compiler layer: tsrs $tsrs" "$work/tsq.log" || { cat "$work/tsq.log"; fail "carrick __tsq did not run on tsrs $tsrs"; }

# The type verdict runs pnpm and tsrs from the install, and says so.
node "$repo/npm/carrick/scripts/verdict-probe.mjs" --sidecar "$home/sidecar" --judge "tsrs $tsrs"
echo "cloud package ok: $got"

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

tsrs="$(node -p "require('$repo/src/sidecar/package.json').devDependencies.tsrs")"
version="$(node -p "require('$repo/npm/carrick/package.json').version")"
# The judge's compiler is tsrs, and its platform package is a plain dependency
# of the cloud package, so this install needs nothing named by hand.
npm install --prefix "$work/home" --no-save --ignore-scripts --omit=optional --no-audit --no-fund "$tarball"
carrick="$work/home/node_modules/.bin/carrick"
home="$work/home/node_modules/@carrick-tools/cloud-linux-arm64"

[ ! -e "$work/home/node_modules/carrick" ] || fail "it installs the customer package"
# No TypeScript 7 anywhere in the installed tree: the judge runs on tsrs.
node -e '
const fs = require("fs"), path = require("path");
const bad = [];
const packagesIn = (nm) => fs.readdirSync(nm).flatMap((n) => (n.startsWith("@") ? fs.readdirSync(path.join(nm, n)).map((m) => path.join(nm, n, m)) : n.startsWith(".") ? [] : [path.join(nm, n)]));
const walk = (nm) => {
  for (const dir of packagesIn(nm)) {
    try {
      const p = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
      if ((p.name === "typescript" || p.name.startsWith("@typescript/typescript-")) && /^7\./.test(p.version)) bad.push(p.name + "@" + p.version + " at " + dir);
    } catch {}
    if (fs.existsSync(path.join(dir, "node_modules"))) walk(path.join(dir, "node_modules"));
  }
};
walk(process.argv[1]);
if (bad.length) { console.error(bad.join("\n")); process.exit(1); }
' "$work/home/node_modules" || fail "TypeScript 7 is in the installed tree"
[ "$(node -p "require('$work/home/node_modules/typescript-native/package.json').name")" = tsrs ] \
  || fail "typescript-native is not tsrs"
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

# The type verdict runs pnpm and tsrs from the install, and says so.
node "$repo/npm/carrick/scripts/verdict-probe.mjs" --sidecar "$home/sidecar" --judge "tsrs $tsrs"
echo "cloud package ok: $got"

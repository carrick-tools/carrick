#!/usr/bin/env bash
# Install the packed `carrick` package the way a customer does, and check that
# it finds the scanner's binary for this machine. The release runs it on the
# tarball it is about to publish (carrick#5116): customers' machines upgrade
# themselves, so a package that names no platform package must never reach npm.
# The platform packages have to be on the registry already.
#
#   prove-cli-tarball.sh <tarball>
set -euo pipefail

tarball="$(cd "$(dirname "${1:?usage: prove-cli-tarball.sh <tarball>}")" && pwd)/$(basename "$1")"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
fail() { echo "::error::the packed carrick: $*" >&2; exit 1; }

# Either would hide a missing platform package.
unset CARRICK_BIN CARRICK_SIDECAR_DIR

version="$(node -p 'JSON.parse(process.argv[1]).version' "$(tar -xzOf "$tarball" package/package.json)")"
cd "$work"
echo '{"name":"probe","private":true}' > package.json
npm install --no-audit --no-fund "$tarball"
got="$(./node_modules/.bin/carrick --version)"
[ "$got" = "$version" ] || fail "--version says '$got', want '$version'"
# No TypeScript 6 is installed with it (L9), and what the install weighs.
node "$repo/scripts/installed-tree.mjs" node_modules || fail "TypeScript 6 is in the installed tree"

# The binary answers this, and the npm package only when there is none.
said="$(HOME="$work" ./node_modules/.bin/carrick check nothing.ts 2>&1 || true)"
echo "$said"
grep -q "no local index" <<<"$said" || fail "the scanner's binary did not answer"
echo "carrick@$version installs and runs its binary"

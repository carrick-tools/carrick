#!/usr/bin/env bash
# The Action's linux-x64 tarball (L9-7): the scanner, and beside it in
# sidecar/ the compiler engine bundle with the two packages it runs on
# installed under it: TypeScript 7 (with this platform's executable) and pnpm,
# at the versions src/sidecar/package.json pins. Nothing else, so the Action
# installs nothing and no TypeScript 6 ships. The tarball is single-platform:
# run this on linux-x64. release.yml and release-build.yml both call it.
#
#   scripts/action-tarball.sh <binary> <engine folder> <out folder>
#
# Writes <out>/carrick-action-linux.tar.gz and checks its members.
set -euo pipefail

binary="${1:?usage: action-tarball.sh <binary> <engine folder> <out folder>}"
engine="${2:?usage: action-tarball.sh <binary> <engine folder> <out folder>}"
out="${3:?usage: action-tarball.sh <binary> <engine folder> <out folder>}"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

[ "$(uname -s)-$(uname -m)" = "Linux-x86_64" ] || { echo "the Action tarball is built on linux-x64, not $(uname -s)-$(uname -m)" >&2; exit 1; }

stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/sidecar" "$out"
cp "$binary" "$stage/carrick"
chmod +x "$stage/carrick"
cp -R "$engine/." "$stage/sidecar/"

# The engine's runtime dependencies, exactly as pinned. --no-save keeps the
# bundle's own package.json as it was built.
specs=$(node -e '
  const deps = require(process.argv[1]).dependencies;
  console.log(Object.entries(deps).map(([name, spec]) => `${name}@${spec}`).join(" "));
' "$repo/src/sidecar/package.json")
# shellcheck disable=SC2086 # one word per package
(cd "$stage/sidecar" && npm install --no-save --ignore-scripts --no-audit --no-fund --no-package-lock $specs)
node "$repo/scripts/installed-tree.mjs" "$stage/sidecar/node_modules"

tar -czf "$out/carrick-action-linux.tar.gz" -C "$stage" carrick sidecar

members=$(tar -tzf "$out/carrick-action-linux.tar.gz")
for member in carrick sidecar/walk-compiler.json sidecar/dist/src/index.js sidecar/dist/src/tsq-main.js \
  sidecar/lib/package.json sidecar/node_modules/typescript-native/package.json \
  sidecar/node_modules/@typescript/typescript-linux-x64/package.json sidecar/node_modules/pnpm/package.json; do
  grep -qx "$member" <<< "$members" || { echo "the Action tarball is missing $member" >&2; exit 1; }
done
ls -l "$out/carrick-action-linux.tar.gz"

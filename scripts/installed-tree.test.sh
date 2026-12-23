#!/usr/bin/env bash
# scripts/installed-tree.mjs against made-up installs: it passes one holding
# TypeScript 7 and pnpm, and fails one holding TypeScript 6 or ts-morph at the
# top, nested under another package, or in pnpm's store; with
# --no-typescript-7 it also fails TypeScript 7. Run by CI (ci.yml, "Release
# artifact steps"); build.yml, the release and npm/cloud/prove.sh run the
# script on real installs.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
script="$here/installed-tree.mjs"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0
fail() { echo "FAIL: $*"; failures=$((failures + 1)); }
pass() { echo "ok: $*"; }

# put <node_modules> <path below it> <name> <version>
put() {
  mkdir -p "$1/$2"
  printf '{"name":"%s","version":"%s"}\n' "$3" "$4" > "$1/$2/package.json"
}
clean() {
  rm -rf "$1"
  put "$1" typescript-native typescript 7.1.2
  put "$1" @typescript/typescript-linux-x64 @typescript/typescript-linux-x64 7.1.2
  put "$1" pnpm pnpm 10.34.5
  put "$1" carrick carrick 0.3.237
}
check() { # <expected exit> <what> <node_modules> [flags]
  local want="$1" what="$2" modules="$3"
  shift 3
  local got=0
  node "$script" "$modules" "$@" > "$work/out" 2>&1 || got=$?
  if [ "$got" = "$want" ]; then pass "$what"; else cat "$work/out"; fail "$what: exit $got, want $want"; fi
}

clean "$work/a"
check 0 "TypeScript 7 and pnpm pass" "$work/a"
grep -q "installed: " "$work/out" || fail "no size line"

clean "$work/b"; put "$work/b" typescript typescript 6.0.2
check 1 "typescript@6 at the top fails" "$work/b"
grep -q "typescript@6.0.2 at typescript" "$work/out" || fail "the refusal names the package"

clean "$work/c"; put "$work/c" carrick/node_modules/ts-morph ts-morph 28.0.0
check 1 "ts-morph nested under another package fails" "$work/c"

clean "$work/d"; put "$work/d" .pnpm/@ts-morph+common@0.29.0/node_modules/@ts-morph/common @ts-morph/common 0.29.0
check 1 "@ts-morph/common in pnpm's store fails" "$work/d"

clean "$work/e"
check 1 "--no-typescript-7 fails TypeScript 7" "$work/e" --no-typescript-7

rm -rf "$work/f"; put "$work/f" typescript-native tsrs 7.1.0; put "$work/f" @tsrs/linux-arm64-gnu @tsrs/linux-arm64-gnu 7.1.0
check 0 "--no-typescript-7 passes tsrs" "$work/f" --no-typescript-7

check 2 "a missing folder is a usage error" "$work/none"

if [ "$failures" -gt 0 ]; then echo "$failures failure(s)"; exit 1; fi
echo "installed-tree: all passed"

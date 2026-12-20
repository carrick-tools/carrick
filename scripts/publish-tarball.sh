#!/usr/bin/env bash
# Publish one packed npm tarball and wait until the registry serves it
# (carrick#5701). Safe to run again: a version already on the registry, or
# accepted and still being processed, is not published twice.
#
#   publish-tarball.sh <tarball>
#
# NPM, CURL and SLEEP name the programs (stubs in publish-tarball.test.sh);
# DEADLINE_SECS is how long the wait may take.
set -euo pipefail

NPM="${NPM:-npm}"
CURL="${CURL:-curl}"
SLEEP="${SLEEP:-sleep}"
tarball="${1:?usage: publish-tarball.sh <tarball>}"
# By its full path: npm reads `pack/x.tgz` as a GitHub repository.
tarball="$(cd "$(dirname "$tarball")" && pwd)/$(basename "$tarball")"

# From the tarball itself, so the check asks about exactly what is published.
manifest="$(tar -xzOf "$tarball" package/package.json)"
name="$(node -p 'JSON.parse(process.argv[1]).name' "$manifest")"
version="$(node -p 'JSON.parse(process.argv[1]).version' "$manifest")"

# npm writes gitHead only when it publishes a folder, and the cloud's runner
# pin refuses a package that does not name its commit (0.3.232 had none).
if ! node -e 'process.exit(/^[0-9a-f]{40}$/.test(JSON.parse(process.argv[1]).gitHead ?? "") ? 0 : 1)' "$manifest"; then
  echo "::error::$name@$version names no commit: its package.json needs gitHead before it is packed. Nothing was published."
  exit 1
fi

# The registry itself, not `npm view`, which answers inconsistently while a
# version is being processed.
served() {
  [ "$("$CURL" -sS -o /dev/null -w '%{http_code}' "https://registry.npmjs.org/${name//\//%2F}/$version" || true)" = "200" ]
}

if served; then
  echo "$name@$version is already on the registry, skipping"
  exit 0
fi
# npm refuses a version it has accepted but not served yet with "previously
# staged", and a live one with "previously published".
if out="$("$NPM" publish --access public "$tarball" 2>&1)"; then
  echo "$out"
else
  echo "$out"
  grep -qE "previously (published|staged)" <<<"$out" || exit 1
  echo "::warning::$name@$version was already accepted and is still being processed"
fi

deadline=$(( $(date +%s) + ${DEADLINE_SECS:-2700} ))
delay=5
until served; do
  if [ "$(date +%s)" -ge "$deadline" ]; then
    echo "::error::$name@$version was published but is still not readable. Re-run this job once the registry serves it; it publishes nothing twice."
    exit 1
  fi
  echo "waiting for $name@$version (${delay}s)"
  "$SLEEP" "$delay"
  if [ "$delay" -lt 60 ]; then delay=$(( delay * 2 )); else delay=60; fi
done
echo "$name@$version is readable"

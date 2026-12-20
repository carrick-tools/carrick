#!/usr/bin/env bash
# scripts/publish-tarball.sh with npm, curl and sleep stubbed, then the shape of
# the release workflow around it. Nothing is published.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
failures=0
pass() { echo "ok   $1"; }
fail() { echo "FAIL $1"; failures=$((failures + 1)); }

mkdir -p "$work/package"
echo '{"name":"@carrick-tools/cloud-linux-arm64","version":"9.9.9","gitHead":"0123456789abcdef0123456789abcdef01234567"}' > "$work/package/package.json"
tar -czf "$work/pkg.tgz" -C "$work" package
# A tarball that states no commit: what `npm pack` writes unless the release
# puts gitHead in the manifest first.
mkdir -p "$work/bare/package"
echo '{"name":"carrick","version":"9.9.9"}' > "$work/bare/package/package.json"
tar -czf "$work/bare.tgz" -C "$work/bare" package

# curl answers the next code in codes.txt, the last one for ever after.
cat > "$work/curl" <<'STUB'
#!/usr/bin/env bash
echo "curl ${!#}" >> "$WORK/calls"
head -n 1 "$WORK/codes.txt" | tr -d '\n'
if [ "$(wc -l < "$WORK/codes.txt")" -gt 1 ]; then tail -n +2 "$WORK/codes.txt" > "$WORK/codes.next"; mv "$WORK/codes.next" "$WORK/codes.txt"; fi
STUB
cat > "$work/npm" <<'STUB'
#!/usr/bin/env bash
echo "npm $*" >> "$WORK/calls"
echo "$NPM_SAYS"
exit "$NPM_EXIT"
STUB
printf '#!/usr/bin/env bash\nexit 0\n' > "$work/sleep"
chmod +x "$work/curl" "$work/npm" "$work/sleep"

# run <npm exit> <npm says> <deadline> <code>...
run() {
  local npm_exit="$1" says="$2" deadline="$3"; shift 3
  printf '%s\n' "$@" > "$work/codes.txt"
  : > "$work/calls"
  out="$(WORK="$work" NPM_EXIT="$npm_exit" NPM_SAYS="$says" NPM="$work/npm" CURL="$work/curl" SLEEP="$work/sleep" \
    DEADLINE_SECS="$deadline" bash "$here/publish-tarball.sh" "${tarball:-$work/pkg.tgz}" 2>&1)"
  code=$?
}
published() { grep -c '^npm publish' "$work/calls"; }

run 0 "" 60 200
[ "$code" = 0 ] && [ "$(published)" = 0 ] && pass "a served version is not published again" || fail "served: $code $out"
grep -qF "https://registry.npmjs.org/@carrick-tools%2Fcloud-linux-arm64/9.9.9" "$work/calls" \
  && pass "it asks about the tarball's own name and version" || fail "asked: $(cat "$work/calls")"

run 0 "+ ok" 60 404 404 200
[ "$code" = 0 ] && [ "$(published)" = 1 ] && [[ "$out" == *"is readable"* ]] \
  && pass "a new version is published once and waited for" || fail "new: $code $out"

# npm reads `pack/x.tgz` as the GitHub repository pack/x.tgz and refuses it,
# which is how 0.3.231 published five platform packages and no `carrick`.
mkdir -p "$work/pack" && cp "$work/pkg.tgz" "$work/pack/pkg.tgz"
cd "$work" && tarball=pack/pkg.tgz run 0 "+ ok" 60 404 200
cd "$here"
given="$(sed -n 's/^npm publish .* //p' "$work/calls")"
[ "$code" = 0 ] && [[ "$given" == /*/pack/pkg.tgz ]] && pass "npm is given the tarball by its full path" || fail "path: $code '$given' $out"

run 1 "cannot publish over the previously staged version" 60 404 200
[ "$code" = 0 ] && pass "a version still being processed is waited for" || fail "staged: $code $out"

run 1 "403 Forbidden" 60 404 200
[ "$code" = 1 ] && pass "any other refusal fails" || fail "refused: $code $out"

run 0 "+ ok" 0 404
[ "$code" = 1 ] && [[ "$out" == *"still not readable"* ]] && pass "a version never served fails" || fail "never served: $code $out"

# npm writes gitHead only when it publishes a folder. carrick@0.3.232 went out
# as a tarball without one, and the cloud's runner pin refused the release.
tarball="$work/bare.tgz" run 0 "+ ok" 60 404 200
[ "$code" = 1 ] && [ "$(published)" = 0 ] && [[ "$out" == *"gitHead"* ]] \
  && pass "a tarball that states no commit is not published" || fail "no gitHead: $code $out"

# The workflow: a cloud package that fails to publish must not stop or change
# the customer packages, and the cloud hears of a release only once both
# publish jobs are over.
if python3 - "$here/../.github/workflows/release.yml" <<'PY'
import re, sys
text = open(sys.argv[1]).read()
def job(name):
    m = re.search(rf"\n  {name}:\n(.*?)(?=\n  [a-z][a-z-]*:\n|\Z)", text, re.S)
    return m.group(1) if m else ""
def needs(name):
    m = re.search(r"^    needs: (.*)$", job(name), re.M)
    return re.findall(r"[a-z-]+", m.group(1)) if m else []
problems = []
for name in ("publish", "action-tarball", "wasm-artifact"):
    if not job(name): problems.append(f"no job {name}")
    if "publish-cloud" in needs(name): problems.append(f"{name} waits for the cloud package")
cloud = job("publish-cloud")
if "scripts/publish-tarball.sh" not in cloud: problems.append("publish-cloud does not publish through publish-tarball.sh")
if "./.github/actions/build-cloud-package" not in cloud: problems.append("publish-cloud does not build through build-cloud-package")
if "ref: ${{ needs.target.outputs.sha }}" not in cloud: problems.append("publish-cloud does not build the tag's commit")
# The customer package is installed and run before it can reach npm (carrick#5116).
steps = [job("publish").find(f"scripts/{s}.sh ./pack/carrick-") for s in ("prove-cli-tarball", "publish-tarball")]
if not 0 <= steps[0] < steps[1]: problems.append("publish does not prove the packed carrick before it publishes it")
# The packed carrick states the tag's commit (the cloud's runner pin checks it).
stamp = job("publish").find('npm pkg set "gitHead=$SHA"')
if not 0 <= stamp < job("publish").find("npm pack --pack-destination") or "SHA: ${{ needs.target.outputs.sha }}" not in job("publish"):
    problems.append("publish does not write the tag's commit as gitHead before it packs carrick")
# The customer publish takes every artifact named platform-*.
if "pattern: platform-*" not in job("publish"): problems.append("the customer publish no longer takes platform-*; check this test")
part = re.search(r"name: (\S+)\n\s+path: cloud-parts", job("binaries"))
if not part or part.group(1).startswith("platform-"): problems.append("the cloud package's parts would be published as a customer package")
announce = job("announce-cli")
if not {"publish", "publish-cloud"} <= set(needs("announce-cli")): problems.append("announce-cli does not wait for both publish jobs")
if "!cancelled()" not in announce or "needs.publish.result == 'success'" not in announce:
    problems.append("announce-cli must run after a failed publish-cloud and never after a failed publish")
# Publishing an existing tag skips `cut`, and GitHub then skips every job below
# it whose `if` calls no status function. 0.3.231 was "published" that way: a
# green run in which nothing ran. A job that does call one no longer waits for
# its needs to succeed, so it must say so for each.
names = re.findall(r"^  ([a-z][a-z-]*):$", text[text.index("\njobs:"):], re.M)
def below_cut(name): return any(n == "cut" or below_cut(n) for n in needs(name))
for name in names:
    if not below_cut(name): continue
    m = re.search(r"^    if: (.*)$", job(name), re.M)
    cond = m.group(1) if m else ""
    if not re.search(r"always\(\)|!cancelled\(\)", cond): problems.append(f"{name} is skipped when an existing tag is published")
    for n in needs(name):
        if f"needs.{n}.result" not in cond and (name, n) != ("announce-cli", "publish-cloud") and (name, n) != ("announce-cli", "target"):
            problems.append(f"{name} does not ask whether {n} succeeded")
for p in problems: print(p)
sys.exit(1 if problems else 0)
PY
then pass "workflow: the cloud package publishes beside the customer packages"
else fail "release.yml"
fi

echo
if [ "$failures" -gt 0 ]; then echo "$failures check(s) failed"; exit 1; fi
echo "all publish checks passed"

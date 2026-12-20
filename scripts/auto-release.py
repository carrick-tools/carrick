#!/usr/bin/env python3
"""Decide whether the open release PR may enqueue itself, and do it.

    scripts/auto-release.py [--dry-run]

Reads AUTO_RELEASE_ENABLED, GH_TOKEN and GITHUB_REPOSITORY from the environment
and needs a full-history checkout. Prints one `decision:` line and the reason
for every check; exit 0 on a decision (including hold), exit 2 when the facts
could not be read.

The release PR is enqueued only when all of these hold:
  - AUTO_RELEASE_ENABLED is 'true' (the repo variable; ships unset);
  - the release PR's base tip has commit status `release-check` = success
    (posted by the release check on the replay box);
  - scripts/release-diff-check.py $(git merge-base <base tip> <PR head>) <PR head>
    exits 0 (version-only; PRs merged after the release PR was written are
    not its diff);
  - no PR merged since the last release tag carries the label `release-hold`;
  - a commit since that tag belongs in the release notes. A release PR can be
    open without one: release-please may write the next PR before the tag of
    the last one exists.

--dry-run evaluates everything and enqueues nothing. The decision logic is
`decide`; scripts/auto-release.test.py covers it. Design: release-please opens
the PR, this script only marks it ready and puts it in the merge queue.

    scripts/auto-release.py advance [--dry-run]

Moves the `release` branch (whose push starts release.yml) after the version
PR merged. It takes the newest merged release PR's merge commit and pushes
`release` to it only when all of these hold:
  - scripts/release-cut-check.py says `cut` for that commit (its rules are
    the only answer to "may this be cut"; resume, hold and error move nothing);
  - `release` is an ancestor of it (a fast-forward; GitHub is also told
    force=false, so nothing else can land);
  - AUTO_RELEASE_ENABLED is 'true'.
`release` already at the commit, or nothing to cut, decides `nothing`.
The decision logic is `decide_advance`.
"""
import json
import os
import pathlib
import re
import subprocess
import sys

SCRIPTS = pathlib.Path(__file__).resolve().parent
STATUS_CONTEXT = "release-check"
HOLD_LABEL = "release-hold"
RELEASE_BRANCH = "release-please--branches--main--components--carrick"


def decide(facts):
    """facts -> (action, reasons). action is 'enqueue', 'hold' or 'disabled'.

    reasons lists every check as `ok: ...` or `hold: ...`. When every check
    passes but the variable is not 'true', the action is 'disabled'.
    """
    reasons = []
    if facts.get("pr") is None:
        return "hold", ["hold: no open release PR"]
    status = facts.get("status")
    if status == "success":
        reasons.append(f"ok: {STATUS_CONTEXT} is success on the base tip")
    else:
        reasons.append(f"hold: {STATUS_CONTEXT} on the base tip is {status or 'missing'}")
    code = facts.get("diff_exit")
    if code == 0:
        reasons.append("ok: release diff is version-only")
    elif code == 1:
        reasons.append("hold: release diff is not version-only")
    else:
        reasons.append(f"hold: release diff could not be checked ({facts.get('diff_note') or 'exit ' + str(code)})")
    held = facts.get("held_prs") or []
    if held:
        reasons.append(f"hold: merged since the last tag with {HOLD_LABEL}: " + ", ".join(f"#{n}" for n in held))
    else:
        reasons.append(f"ok: no PR merged since the last tag carries {HOLD_LABEL}")
    shown = facts.get("to_release") or []
    if shown:
        reasons.append(f"ok: {len(shown)} commit(s) to release since the last tag, newest: {shown[0]}")
    else:
        reasons.append("hold: nothing to release since the last tag")
    if any(r.startswith("hold:") for r in reasons):
        return "hold", reasons
    if facts.get("enabled") != "true":
        return "disabled", reasons + ["hold: AUTO_RELEASE_ENABLED is not 'true'"]
    return "enqueue", reasons


def run(*args, check=True):
    r = subprocess.run(args, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"{' '.join(args)}: {r.stderr.strip()}")
    return r


def gh_json(*args):
    return json.loads(run("gh", *args).stdout or "null")


def release_diff(base_tip, head, cwd=None):
    """(exit, note) of release-diff-check.py for the release PR at `head`.

    The diff runs from the commit the PR sits on, not from main's tip: PRs
    merged on main after release-please wrote the PR are not the PR's own diff
    (carrick#5652). The merge queue still builds the PR on main's tip.
    """
    mb = subprocess.run(["git", "merge-base", base_tip, head], capture_output=True, text=True, cwd=cwd)
    if mb.returncode != 0:
        return 2, f"git merge-base {base_tip} {head}: {mb.stderr.strip() or 'no common commit'}"
    diff = subprocess.run(["python3", str(SCRIPTS / "release-diff-check.py"), mb.stdout.strip(), head],
                          capture_output=True, text=True, cwd=cwd)
    note = diff.stderr.strip().splitlines()[-1] if diff.returncode == 2 and diff.stderr.strip() else ""
    return diff.returncode, note


def to_release(tag, tip, cwd=None):
    """The subjects of the commits after `tag` that release-please puts in the notes, newest first."""
    git = lambda *args: subprocess.run(["git", *args], capture_output=True, text=True, cwd=cwd, check=True).stdout
    config = json.loads(git("show", f"{tip}:release-please-config.json"))
    sections = config["packages"]["."]["changelog-sections"]
    shown = {s["type"] for s in sections if not s.get("hidden")}
    subjects = []
    for message in git("log", "--format=%B%x00", f"{tag}..{tip}").split("\0"):
        subject = message.strip().split("\n", 1)[0]
        typed = re.match(r"(\w+)(?:\([^)]*\))?(!?):", subject)
        if typed and (typed[1] in shown or typed[2] or re.search(r"^BREAKING[ -]CHANGE:", message, re.M)):
            subjects.append(subject)
    return subjects


def collect(repo):
    """Read the facts. Raises RuntimeError when GitHub or git cannot answer."""
    prs = gh_json("pr", "list", "-R", repo, "--head", RELEASE_BRANCH, "--state", "open",
                  "--json", "number,id,isDraft,baseRefName,headRefOid")
    if not prs:
        return {"pr": None}
    pr = prs[0]
    base = gh_json("api", f"repos/{repo}/commits/{pr['baseRefName']}")["sha"]
    statuses = gh_json("api", f"repos/{repo}/commits/{base}/statuses?per_page=100")
    # The API lists newest first; the first row for the context is the current one.
    status = next((s["state"] for s in statuses if s["context"] == STATUS_CONTEXT), None)
    run("git", "fetch", "-q", "origin", pr["baseRefName"], f"pull/{pr['number']}/head")
    diff_exit, note = release_diff(base, pr["headRefOid"])
    tag = run("git", "describe", "--tags", "--abbrev=0", "--match", "carrick-v*", base).stdout.strip()
    since = set(run("git", "rev-list", f"{tag}..{base}").stdout.split())
    merged = gh_json("pr", "list", "-R", repo, "--state", "merged", "--label", HOLD_LABEL,
                     "--base", pr["baseRefName"], "--limit", "200", "--json", "number,mergeCommit")
    held = sorted(m["number"] for m in merged if (m.get("mergeCommit") or {}).get("oid") in since)
    return {"pr": pr, "status": status, "diff_exit": diff_exit, "diff_note": note, "held_prs": held,
            "to_release": to_release(tag, base)}


ENQUEUE = """mutation($id: ID!) {
  enqueuePullRequest(input: {pullRequestId: $id}) { mergeQueueEntry { id } }
}"""


# GitHub's refusal text when the release PR's own required checks have not
# finished (`Required status check "CI result" is expected`). It reaches us as
# the stderr text inside the RuntimeError that run() raises.
CHECKS_RUNNING = re.compile(r'Required status check "[^"]*" is expected')


def enqueue(repo, pr):
    if pr["isDraft"]:
        run("gh", "pr", "ready", str(pr["number"]), "-R", repo)
    run("gh", "api", "graphql", "-f", f"query={ENQUEUE}", "-f", f"id={pr['id']}")


def decide_advance(facts):
    """facts -> (action, reasons). action is 'advance', 'hold', 'nothing' or 'disabled'.

    Whether the sha may be cut is release-cut-check.py's answer alone; this
    only adds whether `release` can fast-forward to it.
    """
    cand = facts.get("candidate")
    if cand is None:
        return "nothing", ["ok: no merged release PR"]
    sha = cand["sha"]
    reasons = [f"ok: newest merged release PR is #{cand['number']}, merge commit {sha[:8]}"]
    reasons += [f"  release-cut-check.py: {line}" for line in facts.get("cut_lines") or []]
    cut = facts.get("cut")
    at = facts.get("release_sha")
    if at == sha:
        return "nothing", reasons + [f"ok: release already points at {sha[:8]}"]
    if cut == "cut":
        reasons.append(f"ok: release-cut-check.py says cut on {sha[:8]}")
    elif cut == "nothing":
        return "nothing", reasons + [f"ok: release-cut-check.py says nothing to cut on {sha[:8]}"]
    else:
        reasons.append(f"hold: release-cut-check.py says {cut or 'nothing readable'} on {sha[:8]}, not cut")
    if facts.get("release_is_ancestor"):
        reasons.append(f"ok: release at {(at or '?')[:8]} fast-forwards to {sha[:8]}")
    else:
        reasons.append(f"hold: release at {(at or '?')[:8]} is not an ancestor of {sha[:8]}; "
                       "only a fast-forward moves it, so move it by hand or not at all")
    if any(r.startswith("hold:") for r in reasons):
        return "hold", reasons
    if facts.get("enabled") != "true":
        return "disabled", reasons + ["hold: AUTO_RELEASE_ENABLED is not 'true'"]
    return "advance", reasons


def collect_advance(repo):
    """Read the facts for moving `release`. Raises RuntimeError when GitHub or git cannot answer."""
    # Only what release-cut-check.py and the ancestry check read; `--tags` would
    # also fetch the moving `v1` tag and fail on a clone that holds an old one.
    run("git", "fetch", "-q", "origin", "+refs/heads/main:refs/remotes/origin/main",
        "+refs/heads/release:refs/remotes/origin/release", "+refs/tags/carrick-v*:refs/tags/carrick-v*")
    prs = gh_json("pr", "list", "-R", repo, "--head", RELEASE_BRANCH, "--state", "merged",
                  "--limit", "20", "--json", "number,mergeCommit,mergedAt")
    merged = [p for p in prs or [] if (p.get("mergeCommit") or {}).get("oid") and p.get("mergedAt")]
    if not merged:
        return {"candidate": None}
    newest = max(merged, key=lambda p: p["mergedAt"])
    sha = newest["mergeCommit"]["oid"]
    check = run("python3", str(SCRIPTS / "release-cut-check.py"), "--json", sha, check=False)
    lines = check.stdout.strip().splitlines()
    try:
        cut = json.loads(lines[-1])["decision"]
        lines = lines[:-1]
    except (IndexError, ValueError, KeyError, TypeError):
        cut = None
    at = gh_json("api", f"repos/{repo}/git/ref/heads/release")["object"]["sha"]
    ancestor = run("git", "merge-base", "--is-ancestor", at, sha, check=False).returncode == 0
    return {"candidate": {"number": newest["number"], "sha": sha}, "cut": cut, "cut_lines": lines,
            "release_sha": at, "release_is_ancestor": ancestor}


def advance(repo, sha):
    # force=false: GitHub refuses anything but a fast-forward.
    run("gh", "api", "-X", "PATCH", f"repos/{repo}/git/refs/heads/release",
        "-f", f"sha={sha}", "-F", "force=false")


def main_advance(repo, dry):
    try:
        facts = collect_advance(repo)
    except RuntimeError as e:
        print(f"decision: hold\nhold: could not read the facts: {e}")
        return 2
    facts["enabled"] = os.environ.get("AUTO_RELEASE_ENABLED", "")
    action, reasons = decide_advance(facts)
    print(f"decision: {action}{' (dry run)' if dry else ''}")
    for r in reasons:
        print(r)
    if action == "advance" and not dry:
        sha = facts["candidate"]["sha"]
        try:
            advance(repo, sha)
        except RuntimeError as e:
            print(f"advance failed: {e}")
            return 2
        print(f"release fast-forwarded to {sha}")
    return 0


def main(argv):
    dry = "--dry-run" in argv
    repo = os.environ.get("GITHUB_REPOSITORY", "carrick-tools/carrick")
    if argv[:1] == ["advance"]:
        return main_advance(repo, dry)
    try:
        facts = collect(repo)
    except RuntimeError as e:
        print(f"decision: hold\nhold: could not read the facts: {e}")
        return 2
    facts["enabled"] = os.environ.get("AUTO_RELEASE_ENABLED", "")
    action, reasons = decide(facts)
    print(f"decision: {action}{' (dry run)' if dry else ''}")
    for r in reasons:
        print(r)
    if action == "enqueue" and not dry:
        try:
            enqueue(repo, facts["pr"])
        except RuntimeError as e:
            if CHECKS_RUNNING.search(str(e)):
                print("hold: the release PR's own checks are still running; the next run retries")
                return 0
            print(f"enqueue failed: {e}")
            return 2
        print(f"enqueued #{facts['pr']['number']}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

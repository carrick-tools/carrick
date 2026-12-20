#!/usr/bin/env python3
"""Tests for scripts/auto-release.py `decide`. Run: python3 scripts/auto-release.test.py"""
import importlib.util
import json
import pathlib
import subprocess
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "auto_release", pathlib.Path(__file__).with_name("auto-release.py"))
ar = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ar)

PASS = {"pr": {"number": 1}, "status": "success", "diff_exit": 0, "held_prs": [], "to_release": ["fix: a"],
        "enabled": "true"}


def facts(**kw):
    return {**PASS, **kw}


class Decide(unittest.TestCase):
    def test_all_pass_enqueues(self):
        self.assertEqual(ar.decide(facts())[0], "enqueue")

    def test_status_not_success_holds(self):
        for s in (None, "pending", "failure", "error"):
            action, reasons = ar.decide(facts(status=s))
            self.assertEqual(action, "hold", s)
            self.assertTrue(any("release-check" in r for r in reasons))

    def test_diff_not_version_only_holds(self):
        action, reasons = ar.decide(facts(diff_exit=1))
        self.assertEqual(action, "hold")
        self.assertTrue(any("not version-only" in r for r in reasons))

    def test_release_hold_pr_holds(self):
        action, reasons = ar.decide(facts(held_prs=[7, 9]))
        self.assertEqual(action, "hold")
        self.assertTrue(any("#7, #9" in r for r in reasons))

    def test_nothing_to_release_holds(self):
        # 20 Dec 2026: a 0.3.232 PR written before the 0.3.231 tag existed was enqueued over one chore commit.
        for none in ([], None):
            action, reasons = ar.decide(facts(to_release=none))
            self.assertEqual(action, "hold")
            self.assertTrue(any("nothing to release" in r for r in reasons))

    def test_diff_exit_2_holds_with_reason(self):
        action, reasons = ar.decide(facts(diff_exit=2, diff_note="unknown revision"))
        self.assertEqual(action, "hold")
        self.assertTrue(any("could not be checked (unknown revision)" in r for r in reasons))

    def test_variable_unset_is_no_action_even_when_all_pass(self):
        for v in ("", None, "false", "True"):
            self.assertEqual(ar.decide(facts(enabled=v))[0], "disabled", v)

    def test_no_release_pr_holds(self):
        self.assertEqual(ar.decide({"pr": None, "enabled": "true"})[0], "hold")


MERGE = "a" * 40
BEHIND = "b" * 40
ADVANCE = {"candidate": {"number": 5, "sha": MERGE}, "cut": "cut",
           "cut_lines": ["decision: cut", "ok: aaaaaaaa is on main"],
           "release_sha": BEHIND, "release_is_ancestor": True, "enabled": "true"}


def advance_facts(**kw):
    return {**ADVANCE, **kw}


class DecideAdvance(unittest.TestCase):
    def test_cut_and_release_behind_fast_forwards(self):
        action, reasons = ar.decide_advance(advance_facts())
        self.assertEqual(action, "advance")
        self.assertTrue(any("fast-forwards" in r for r in reasons))

    def test_cut_check_not_cut_moves_nothing(self):
        for d in ("hold", "error", "resume", "nothing", None):
            action, reasons = ar.decide_advance(advance_facts(cut=d))
            self.assertIn(action, ("hold", "nothing"), d)
            self.assertTrue(any("release-cut-check.py" in r for r in reasons), d)

    def test_cut_check_hold_holds(self):
        self.assertEqual(ar.decide_advance(advance_facts(cut="hold"))[0], "hold")

    def test_release_not_an_ancestor_holds_with_reason(self):
        action, reasons = ar.decide_advance(advance_facts(release_is_ancestor=False))
        self.assertEqual(action, "hold")
        self.assertTrue(any(r.startswith("hold:") and "not an ancestor" in r for r in reasons))

    def test_release_already_there_is_nothing(self):
        self.assertEqual(ar.decide_advance(advance_facts(release_sha=MERGE))[0], "nothing")

    def test_no_merged_release_pr_is_nothing(self):
        self.assertEqual(ar.decide_advance(advance_facts(candidate=None))[0], "nothing")

    def test_variable_off_is_disabled_with_facts(self):
        for v in ("", None, "false", "True"):
            action, reasons = ar.decide_advance(advance_facts(enabled=v))
            self.assertEqual(action, "disabled", v)
            self.assertTrue(any("fast-forwards" in r for r in reasons))
            self.assertTrue(any("cut" in r and r.startswith("ok:") for r in reasons))
            self.assertIn("hold: AUTO_RELEASE_ENABLED is not 'true'", reasons)


def git(cwd, *args):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True,
                          text=True).stdout.strip()


def write(root, files):
    for path, text in files.items():
        p = pathlib.Path(root, path)
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)


class ReleaseDiff(unittest.TestCase):
    """The release PR is checked against the commit it sits on, not main's tip."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        r = self.root = self.tmp.name
        git(r, "init", "-q", "-b", "main")
        git(r, "config", "user.email", "t@example.com")
        git(r, "config", "user.name", "t")
        write(r, {
            "release-please-config.json": json.dumps({"packages": {".": {"extra-files": []}}}),
            ".release-please-manifest.json": json.dumps({".": "1.0.0"}),
            "CHANGELOG.md": "# Changelog\n",
            "Cargo.toml": '[package]\nname = "x"\nversion = "1.0.0"\n',
            "tests/fixtures/pr-seeds/seeds.json": "[]\n",
        })
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "base")
        git(r, "checkout", "-q", "-b", "release-pr")
        write(r, {
            ".release-please-manifest.json": json.dumps({".": "1.0.1"}),
            "CHANGELOG.md": "# Changelog\n\n## 1.0.1\n",
            "Cargo.toml": '[package]\nname = "x"\nversion = "1.0.1"\n',
        })
        git(r, "commit", "-q", "-am", "chore(main): release 1.0.1")
        self.head = git(r, "rev-parse", "HEAD")
        git(r, "checkout", "-q", "main")

    def tearDown(self):
        self.tmp.cleanup()

    def test_pr_on_main_tip_is_version_only(self):
        tip = git(self.root, "rev-parse", "main")
        self.assertEqual(ar.release_diff(tip, self.head, cwd=self.root)[0], 0)

    def test_pr_one_commit_behind_main_decides_as_a_clean_one(self):
        # A seed-only PR merged after release-please wrote the release PR.
        write(self.root, {"tests/fixtures/pr-seeds/seeds.json": "[1]\n"})
        git(self.root, "commit", "-q", "-am", "test(seeds): one more seed")
        tip = git(self.root, "rev-parse", "main")
        code, _ = ar.release_diff(tip, self.head, cwd=self.root)
        self.assertEqual(code, 0)
        self.assertEqual(ar.decide(facts(diff_exit=code))[0], "enqueue")

    def test_pr_that_changes_more_than_versions_still_holds(self):
        git(self.root, "checkout", "-q", "release-pr")
        write(self.root, {"src.rs": "fn main() {}\n"})
        git(self.root, "add", "-A")
        git(self.root, "commit", "-q", "-m", "stray")
        head = git(self.root, "rev-parse", "HEAD")
        self.assertEqual(ar.release_diff(git(self.root, "rev-parse", "main"), head, cwd=self.root)[0], 1)


class ToRelease(unittest.TestCase):
    """The commits since the tag that release-please would put in the notes."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        r = self.root = self.tmp.name
        git(r, "init", "-q", "-b", "main")
        git(r, "config", "user.email", "t@example.com")
        git(r, "config", "user.name", "t")
        config = pathlib.Path(__file__).resolve().parent.parent / "release-please-config.json"
        write(r, {"release-please-config.json": config.read_text()})
        git(r, "add", "-A")
        git(r, "commit", "-q", "-m", "feat: the release")
        git(r, "tag", "carrick-v1.0.0")

    def tearDown(self):
        self.tmp.cleanup()

    def after(self, *messages):
        for message in messages:
            git(self.root, "commit", "-q", "--allow-empty", "-m", message)
        return ar.to_release("carrick-v1.0.0", "main", cwd=self.root)

    def test_hidden_and_unlisted_types_release_nothing(self):
        self.assertEqual(self.after("chore(ci): a", "ci: b", "test(seeds): c", "no type"), [])

    def test_a_shown_type_is_released(self):
        self.assertEqual(self.after("chore: a", "fix(scanner): b", "feat: c"), ["feat: c", "fix(scanner): b"])

    def test_a_breaking_change_is_released_whatever_its_type(self):
        self.assertEqual(self.after("chore!: a", "test: b\n\nBREAKING CHANGE: c"), ["test: b", "chore!: a"])


class EnqueueRefusal(unittest.TestCase):
    """GitHub refusing the enqueue while the release PR's own checks run is a hold."""

    def run_main(self, error):
        import contextlib
        import io
        import os
        saved = (ar.collect, ar.enqueue, os.environ.get("AUTO_RELEASE_ENABLED"))

        def refuse(repo, pr):
            raise RuntimeError(error)
        ar.collect = lambda repo: {**PASS, "pr": {"number": 1, "id": "x", "isDraft": False}}
        ar.enqueue = refuse
        os.environ["AUTO_RELEASE_ENABLED"] = "true"
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                code = ar.main([])
        finally:
            ar.collect, ar.enqueue = saved[0], saved[1]
            if saved[2] is None:
                del os.environ["AUTO_RELEASE_ENABLED"]
            else:
                os.environ["AUTO_RELEASE_ENABLED"] = saved[2]
        return code, out.getvalue()

    def test_checks_still_running_is_a_hold_with_exit_0(self):
        code, out = self.run_main(
            'gh api graphql: Required status check "CI result" is expected.')
        self.assertEqual(code, 0)
        self.assertIn("hold: the release PR's own checks are still running; the next run retries", out)
        self.assertNotIn("enqueue failed", out)

    def test_any_other_refusal_stays_exit_2(self):
        code, out = self.run_main("gh api graphql: Pull request is not mergeable")
        self.assertEqual(code, 2)
        self.assertIn("enqueue failed", out)


class Workflow(unittest.TestCase):
    def workflow_text(self):
        return pathlib.Path(__file__).with_name("..").joinpath(
            ".github", "workflows", "auto-release.yml").resolve().read_text()

    def test_runs_after_the_inherit_workflow_completes(self):
        # The merge commit's status is posted with GITHUB_TOKEN, which starts no
        # `status` run; workflow_run fires whatever token the first workflow used.
        import re
        inherit = pathlib.Path(__file__).with_name("..").joinpath(
            ".github", "workflows", "release-check-inherit.yml").resolve().read_text()
        name = re.search(r"^name:\s*(.+?)\s*$", inherit, re.M).group(1).strip("\"'")
        text = self.workflow_text()
        self.assertRegex(text, r"(?m)^  workflow_run:\n    workflows: \[\"%s\"\]\n    types: \[completed\]" % re.escape(name))
        self.assertIn("github.event_name == 'workflow_run'", text)
        self.assertIn("github.event.workflow_run.conclusion == 'success'", text)
        job_if = text.split("  decide:", 1)[1].split("runs-on:", 1)[0]
        self.assertIn("vars.AUTO_RELEASE_ENABLED == 'true'", job_if)
        self.assertIn("workflow_run", job_if)

    def test_decide_step_uses_release_token(self):
        # A readied or enqueued PR made with the default token fires no
        # merge_group CI; the release token does.
        text = pathlib.Path(__file__).with_name("..").joinpath(
            ".github", "workflows", "auto-release.yml").resolve().read_text()
        step = text.split("- name: Decide and enqueue", 1)[1]
        line = next(l for l in step.splitlines() if l.strip().startswith("GH_TOKEN:"))
        self.assertIn("secrets.RELEASE_PLEASE_TOKEN", line)

    def test_advance_step_uses_release_token(self):
        # A push to `release` made with the default token starts no release.yml.
        text = pathlib.Path(__file__).with_name("..").joinpath(
            ".github", "workflows", "auto-release.yml").resolve().read_text()
        step = text.split("- name: Advance release", 1)[1]
        line = next(l for l in step.splitlines() if l.strip().startswith("GH_TOKEN:"))
        self.assertIn("secrets.RELEASE_PLEASE_TOKEN", line)
        self.assertIn("scripts/auto-release.py advance", step)


if __name__ == "__main__":
    unittest.main()

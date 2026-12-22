# SPDX-License-Identifier: GPL-3.0-or-later
"""tools/precheck.py runs what CI runs, and notices when CI gains a step."""

import contextlib
import importlib.util
import io
import json
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location("precheck", ROOT / "tools" / "precheck.py")
precheck = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(precheck)


class Precheck(unittest.TestCase):
    def test_it_runs_every_step_of_the_real_workflow(self):
        self.assertEqual(precheck.drift(), [])

    def test_a_step_added_to_the_workflow_is_named(self):
        text = precheck.WORKFLOW.read_text(encoding="utf-8") + "\n      - name: New\n        run: python tools/new.py\n"
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / "checks.yml"
            path.write_text(text, encoding="utf-8")
            saved = precheck.WORKFLOW
            precheck.WORKFLOW = path
            try:
                self.assertEqual(precheck.drift(), ["python tools/new.py"])
            finally:
                precheck.WORKFLOW = saved

    def test_blank_and_comment_lines_do_not_end_a_block(self):
        text = ("jobs:\n  a:\n    steps:\n      - run: |\n          first\n\n"
                "          # a note\n          second\n      - name: B\n        run: third\n")
        self.assertEqual(precheck.ci_commands(text), ["first", "second", "third"])

    def test_every_block_style_is_read(self):
        text = ("steps:\n  - run: |-\n      one\n  - run: >\n      two and\n      more\n"
                "  - run: >-\n      three\n")
        self.assertEqual(precheck.ci_commands(text), ["one", "two and more", "three"])

    def test_a_key_after_a_block_is_not_a_command(self):
        text = "steps:\n  - run: |\n      one\n    shell: bash\n  - run: two\n"
        self.assertEqual(precheck.ci_commands(text), ["one", "two"])

    def test_a_hung_step_fails(self):
        saved = precheck.STEPS, precheck.TIMEOUT
        precheck.STEPS = [("hangs", ["python", "-c", "import time; time.sleep(30)"])]
        precheck.TIMEOUT = 1
        try:
            self.assertEqual(precheck.main([]), 1)
        finally:
            precheck.STEPS, precheck.TIMEOUT = saved

    def test_a_failing_step_exits_one(self):
        saved = precheck.STEPS
        precheck.STEPS = [("always fails", ["python", "-c", "raise SystemExit(3)"])]
        try:
            self.assertEqual(precheck.main([]), 1)
        finally:
            precheck.STEPS = saved

    def test_an_unknown_argument_is_refused(self):
        self.assertEqual(precheck.main(["--chek"]), 2)


    def test_a_missing_program_fails_its_step_and_the_rest_still_run(self):
        steps, precheck.STEPS = precheck.STEPS, [
            ("not installed", ["no-such-program-here"]),
            ("runs anyway", ["python", "-c", ""]),
        ]
        out = io.StringIO()
        try:
            with contextlib.redirect_stdout(out):
                self.assertEqual(precheck.main([]), 1)
        finally:
            precheck.STEPS = steps
        self.assertIn("no-such-program-here is not installed", out.getvalue())
        self.assertRegex(out.getvalue(), r"runs anyway +ok")


class SiteTests(unittest.TestCase):
    """The site's own suites run here, on site/, from CI and from precheck.py."""

    def test_ci_and_precheck_run_them(self):
        self.assertIn("node tools/site-tests/run.js", precheck.ci_commands())
        self.assertIn(["node", "tools/site-tests/run.js"], [c for _, c in precheck.STEPS])

    def test_they_read_site_and_know_veilvoice_is_not_here(self):
        node = shutil.which("node")
        if node is None:
            raise RuntimeError("the site's suites run in Node, and node is not on PATH")
        out = subprocess.run([node, "-e", "process.stdout.write(JSON.stringify(require(process.argv[1])))",
                              str(ROOT / "tools" / "site-tests" / "where.js")],
                             capture_output=True, text=True, timeout=60, check=True)
        where = json.loads(out.stdout)
        self.assertEqual(where["SITE_DIR"], "site")
        self.assertFalse(where["VEILVOICE"])
        self.assertEqual(pathlib.Path(where["ROOT"]), ROOT)

    def test_no_suite_names_the_build_trees_folder_itself(self):
        # In this repository the site is site/; only where.js may say website/.
        for suite in sorted((ROOT / "tools" / "site-tests").glob("*.js")):
            if suite.name == "where.js":
                continue
            code = "\n".join(line for line in suite.read_text(encoding="utf-8").splitlines()
                             if not line.lstrip().startswith(("//", "*", "/*")))
            with self.subTest(suite=suite.name):
                self.assertNotRegex(code, r'path\.join\([^)]*"website"')
                self.assertNotRegex(code, r'read\("website/')

    @unittest.skipUnless(shutil.which("node"), "node is not installed")
    def test_the_build_tree_counts_as_veilvoice_without_its_audit(self):
        """A missing docs/AUDIT.md has to fail the build, not skip its checks."""
        with tempfile.TemporaryDirectory() as folder:
            root = pathlib.Path(folder)
            (root / "website").mkdir()
            (root / "website" / "index.html").write_text("", encoding="utf-8")
            (root / "tools" / "site-tests").mkdir(parents=True)
            where = shutil.copy(ROOT / "tools" / "site-tests" / "where.js", root / "tools" / "site-tests")
            told = subprocess.run(["node", "-p", "JSON.stringify(require(process.argv[1]))", where],
                                  capture_output=True, text=True, check=True).stdout
        self.assertEqual(json.loads(told)["VEILVOICE"], True)
        self.assertEqual(json.loads(told)["SITE_DIR"], "website")


if __name__ == "__main__":
    unittest.main()

# SPDX-License-Identifier: GPL-3.0-or-later
"""tools/precheck.py runs what CI runs, and notices when CI gains a step."""

import importlib.util
import pathlib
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


if __name__ == "__main__":
    unittest.main()

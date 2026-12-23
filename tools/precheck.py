#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Run what CI's checks workflow runs, here, before a push.

Every step runs, in the same order as .github/workflows/checks.yml, even after
one fails; the exit code is 1 if any failed and 2 for an argument it does not
know.

    python3 tools/precheck.py           # every step
    python3 tools/precheck.py --list    # the steps, without running them
    python3 tools/precheck.py --drift   # fail if checks.yml runs a step not here
"""

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github" / "workflows" / "checks.yml"

STEPS = [
    ("unit tests", ["python", "-m", "unittest", "discover", "-s", "tests", "-v"]),
    ("every page loads with the security headers", ["python", "hosting/local/serve.py", "--check"]),
    ("the site's test suites", ["node", "tools/site-tests/run.js"]),
    ("no old website address (self-test)", ["python", "tools/old_address.py", "--self-test"]),
    ("no old website address", ["python", "tools/old_address.py"]),
    ("the wiki publisher (self-test)", ["python", "tools/docs/publish_wiki.py", "--self-test"]),
    ("the link reader (self-test)", ["python", "tools/md_links.py", "--self-test"]),
    ("every link between the Markdown files leads somewhere", ["python", "tools/md_links.py"]),
    ("the runner label check (self-test)", ["python", "tools/runner_images.py", "--self-test"]),
    ("every workflow names its runner image", ["python", "tools/runner_images.py"]),
    ("this list matches checks.yml", ["python", "tools/precheck.py", "--drift"]),
]


BLOCK_STYLES = ("|", "|-", "|+", ">", ">-", ">+")
TIMEOUT = 1800  # seconds: a hung step fails instead of stopping the check


def ci_commands(text=None) -> list:
    """Every command the checks workflow runs, one a line.

    A literal block (run: |) gives one command a line; a folded block
    (run: >) is one command. Blank and comment lines inside a block do not end
    it: only a line indented no deeper than the run key does.
    """
    if text is None:
        text = WORKFLOW.read_text(encoding="utf-8")
    found = []
    block_indent, folded, parts = None, False, []
    for line in text.splitlines():
        stripped = line.strip()
        indent = len(line) - len(line.lstrip())
        if block_indent is not None:
            if not stripped or stripped.startswith("#"):
                continue
            if indent > block_indent:
                (parts if folded else found).append(stripped)
                continue
            if folded and parts:
                found.append(" ".join(parts))
            block_indent, folded, parts = None, False, []
        key = stripped[2:].lstrip() if stripped.startswith("- ") else stripped
        if key.startswith("run:"):
            value = key[len("run:"):].strip()
            if value in BLOCK_STYLES:
                # The block is everything indented deeper than the run key
                # itself, which sits two further in than a "- " before it.
                key_indent = indent + (len(stripped) - len(key))
                block_indent, folded = key_indent, value.startswith(">")
            elif value:
                found.append(value)
    if folded and parts:
        found.append(" ".join(parts))
    return found


def drift() -> list:
    here = {" ".join(command) for _, command in STEPS}
    return [command for command in ci_commands() if command not in here]


def main(args: list) -> int:
    if args == ["--list"]:
        for name, command in STEPS:
            print(f"{name}: {' '.join(command)}")
        return 0
    if args == ["--drift"]:
        missing = drift()
        for command in missing:
            print(f"checks.yml runs this and tools/precheck.py does not: {command}")
        if not missing:
            print("tools/precheck.py runs every step checks.yml runs")
        return 1 if missing else 0
    if args:
        print("usage: python3 tools/precheck.py [--list | --drift]", file=sys.stderr)
        return 2
    failed = []
    for name, command in STEPS:
        command = [sys.executable if part == "python" else part for part in command]
        try:
            result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            failed.append(name)
            print(f"  {name:<44} FAILED (no answer after {TIMEOUT} s)")
            continue
        except FileNotFoundError:
            failed.append(name)
            print(f"  {name:<44} FAILED ({command[0]} is not installed)")
            continue
        if result.returncode == 0:
            print(f"  {name:<44} ok")
        else:
            failed.append(name)
            print(f"  {name:<44} FAILED")
            print("\n".join("      " + line for line in (result.stdout + result.stderr).strip().splitlines()[-20:]))
    if failed:
        print(f"{len(failed)} step(s) failed: {', '.join(failed)}")
        return 1
    print("every step passed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

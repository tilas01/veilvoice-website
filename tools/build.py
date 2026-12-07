#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the website from this repository and a checkout of VeilVoice.

    python3 tools/build.py --from ../veilvoice                 # build from VeilVoice's main
    python3 tools/build.py --from ../veilvoice --ref v0.1.24   # from a release
    python3 tools/build.py --from ../veilvoice --check         # fail if site/ is out of date
    python3 tools/build.py --from ../veilvoice --worktree      # include uncommitted work, to try a change

Most of the site describes VeilVoice: the reference pages come from its Rust
sources, the wiki from its documents, the releases page from its changelog,
the pictures from its assets. So the build needs both repositories. It never
changes the VeilVoice checkout:

1. It unpacks VeilVoice at the chosen commit into a temporary folder, through
   `git archive`, so uncommitted work there never reaches the site.
2. It lays this repository's parts over the top: site/ becomes website/, the
   site's own generators and tests go where they expect to be under tools/,
   and the palette, signing key and fingerprint from VeilVoice's
   shared-assets/ are copied into the site, so there is one copy of each.
3. It runs every generator in the order VeilVoice's own tools/verify.py used
   when the site lived there, then the site's test suites against the result.
4. It copies the finished website/ back into site/, adding the Search Console
   tag to the home page and keeping the 404 page out of the sitemap, and the pages about the
   site's own source back into docs/source/ and assets/sources/.

Standard library only, plus node for the test suites.
"""

import argparse
import io
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)

import importlib.util  # noqa: E402

_spec = importlib.util.spec_from_file_location("import_site", os.path.join(HERE, "import-site.py"))
importer = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(importer)

# This repository's parts, and where each goes in the build tree.
OVERLAY = {
    "site": "website",
    "tools/site": "tools/site",
    "tools/site-tests": "tools/site-tests",
    "tools/search-index": "tools/search-index",
    "tools/docs/sources.py": "tools/docs/sources.py",
    "tools/shots/attrs.py": "tools/shots/attrs.py",
    "docs/source": "docs/source",
    "assets/sources": "assets/sources",
}

# What comes back out, besides website/.
RESULTS = {"docs/source": "docs/source", "assets/sources": "assets/sources"}

# VeilVoice's shared files and their place in the site.
SHARED = {
    "shared-assets/palette.css": "website/css/themes.css",
    "shared-assets/veilvoice-signing-key.asc": "website/assets/veilvoice-signing-key.asc",
    "shared-assets/fingerprint.txt": "website/assets/fingerprint.txt",
}

# The generators, in dependency order. Copied from VeilVoice's tools/verify.py
# as it stood when the site moved, less the two that only concern VeilVoice
# (the measured test counts and its workflow hardening).
GENERATORS = [
    ("artwork", ["assets/generate.py"]),
    ("icons for browsers and search results", ["tools/site/icons.py"]),
    ("release cards", ["tools/release/card.py"]),
    ("screenshot borders", ["tools/shots/crop.py"]),
    ("screenshot height", ["tools/shots/fit.py"]),
    ("screenshot corners", ["tools/shots/round.py"]),
    ("screenshot sizes on the pages", ["tools/shots/attrs.py"]),
    ("terminal drawings", ["tools/shots/terminal.py"]),
    ("documentation", ["tools/docs/generate.py"]),
    ("every command, and its place in the window", ["tools/docs/commands.py"]),
    ("the developer guide", ["tools/docs/developers.py"]),
    ("per-program guides", ["tools/docs/guides.py"]),
    ("wiki landing and documents", ["tools/docs/wiki.py"]),
    ("demonstration data", ["tools/site/demo.py"]),
    ("website source pages", ["tools/docs/sources.py"]),
    ("the How it works picture", ["tools/docs/how_it_works.py"]),
    ("the wiki on the website", ["tools/site/wiki_site.py"]),
    ("section pages", ["tools/site/split.py"]),
    ("roadmap page", ["tools/site/roadmap.py"]),
    ("questions page", ["tools/site/faq.py"]),
    ("releases page", ["tools/site/releases.py"]),
    ("the IPS and website pages", ["tools/site/repos.py"]),
    ("short addresses", ["tools/site/aliases.py"]),
    ("addresses and the sitemap", ["tools/site/seo.py"]),
    ("per-file graphs", ["tools/graphs/generate.py"]),
    ("search index", ["tools/search-index/generate.py"]),
]


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], check=True, capture_output=True).stdout


def unpack(repo, ref, into):
    archive = git(repo, "archive", "--format=tar", ref)
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(into, filter="data")


def copy_worktree(repo, into):
    """The checkout as it is on disk, for trying a change before committing it.
    Only files git knows about or would add are taken, never build output."""
    listed = subprocess.run(
        ["git", "-C", repo, "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        check=True, capture_output=True).stdout.decode("utf-8").split("\0")
    for rel in filter(None, listed):
        source = os.path.join(repo, rel)
        if os.path.isfile(source):
            target = os.path.join(into, rel)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            shutil.copy2(source, target)


def place(source, target):
    if os.path.isdir(source):
        if os.path.isdir(target):
            shutil.rmtree(target)
        shutil.copytree(source, target, ignore=shutil.ignore_patterns("__pycache__"))
    elif os.path.isfile(source):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        shutil.copy2(source, target)


def overlay(tree):
    for ours, theirs in OVERLAY.items():
        place(os.path.join(ROOT, *ours.split("/")), os.path.join(tree, *theirs.split("/")))
    for shared, inside in SHARED.items():
        source = os.path.join(tree, *shared.split("/"))
        if os.path.isfile(source):
            place(source, os.path.join(tree, *inside.split("/")))


def generate(tree):
    # The generators decide what to write by what is in the tree, and they
    # stage nothing: a plain folder is enough. git is set up only because some
    # of them read `git ls-files` to know what the repository holds.
    subprocess.run(["git", "init", "-q"], cwd=tree, check=True)
    subprocess.run(["git", "add", "-A"], cwd=tree, check=True)
    for label, command in GENERATORS:
        script = os.path.join(tree, command[0])
        if not os.path.isfile(script):
            print(f"  skipped {label}: {command[0]} is not in this checkout")
            continue
        done = subprocess.run([sys.executable, *command], cwd=tree, capture_output=True, text=True)
        if done.returncode != 0:
            sys.stderr.write(done.stdout[-3000:] + done.stderr[-3000:])
            sys.exit(f"error: the {label} step failed")
        subprocess.run(["git", "add", "-A"], cwd=tree, check=True)
        print(f"  {label}")


# The counts the front page states, and where each comes from. VeilVoice's
# tools/measured/generate.py measures the first four by running its tests and
# reading its tree; the suite count is this repository's own.
FRONT_PAGE = [
    (r"(\d+) tests, and \d+ more suites", "Tests, measured by running them"),
    (r"in any of the (\d+) crates", "Crates in the workspace"),
    (r"(\d+) defects found and fixed across", "Findings written up in the audit"),
    (r"\d+ defects found and fixed across ([a-z-]+) audit rounds", "Audit rounds, as the verdict states them"),
    (r"\d+ tests, and (\d+) more suites", None),
]


def front_page_numbers(tree):
    """Write VeilVoice's measured numbers into the front page.

    They used to be written by VeilVoice's own tools when the site lived
    there. The measurements still come from that repository, in
    docs/MEASURED.md, so the page can never state a number nobody measured.
    """
    measured_path = os.path.join(tree, "docs", "MEASURED.md")
    if not os.path.isfile(measured_path):
        return
    with open(measured_path, encoding="utf-8") as handle:
        measured = handle.read()
    with open(os.path.join(tree, "tools", "site-tests", "run.js"), encoding="utf-8") as handle:
        runner = handle.read()
    listed = re.search(r"const SUITES\s*=\s*\[(.*?)\]", runner, re.S)
    suites = str(len(re.findall(r'require\("\./[^"]+\.test\.js"\)', listed.group(1)))) if listed else None
    page = os.path.join(tree, "website", "index.html")
    with open(page, encoding="utf-8") as handle:
        html = handle.read()
    for pattern, label in FRONT_PAGE:
        if label is None:
            value = suites
        else:
            row = re.search(r"\|\s*" + re.escape(label) + r"\s*\|\s*([^|]+?)\s*\|", measured)
            value = row.group(1) if row else None
        match = re.search(pattern, html)
        if value and match:
            html = html[:match.start(1)] + value + html[match.end(1):]
    with open(page, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(html)
    print("  the front page's numbers, from docs/MEASURED.md")


def test(tree):
    runner = os.path.join(tree, "tools", "site-tests", "run.js")
    done = subprocess.run(["node", runner], cwd=tree, capture_output=True, text=True)
    failing = [l for l in done.stdout.splitlines()
               if l.startswith("FAIL") or " FAIL " in l or "gone:" in l or "broken:" in l]
    if done.returncode != 0:
        sys.stderr.write("\n".join(failing[:40]) + "\n")
        sys.exit("error: the site's test suites failed on the built site")
    print("  every site test suite passed")


def collect(tree, into):
    """The finished site and the source pages, written where they belong."""
    built = os.path.join(tree, "website")
    # The generators write this site's own address (tools/site/seo.py), and
    # VeilVoice's documents name it too, so no address is rewritten here: a
    # sentence about the old address has to keep saying the old address.
    index = os.path.join(built, "index.html")
    with open(index, encoding="utf-8") as handle:
        page = handle.read()
    with open(index, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(importer.add_verification(page))
    sitemap = os.path.join(built, "sitemap.xml")
    if os.path.isfile(sitemap):
        with open(sitemap, encoding="utf-8") as handle:
            xml = handle.read()
        with open(sitemap, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(importer.clean_sitemap(xml))
    with open(os.path.join(built, "index.html"), encoding="utf-8") as handle:
        if importer.VERIFICATION not in handle.read():
            sys.exit("error: the home page would be written without the Search Console tag")
    place(built, os.path.join(into, "site"))
    for theirs, ours in RESULTS.items():
        place(os.path.join(tree, *theirs.split("/")), os.path.join(into, *ours.split("/")))
    # The wiki pages about the site's own source, which live here; the rest of
    # the wiki belongs to VeilVoice.
    wiki = os.path.join(into, "wiki")
    os.makedirs(wiki, exist_ok=True)
    for name in os.listdir(wiki):
        if name.startswith("Source-"):
            os.remove(os.path.join(wiki, name))
    for name in sorted(os.listdir(os.path.join(tree, "wiki"))):
        if name.startswith("Source-"):
            place(os.path.join(tree, "wiki", name), os.path.join(wiki, name))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--from", dest="repo", required=True, help="a checkout of tilas01/veilvoice")
    parser.add_argument("--ref", default="HEAD", help="the commit or tag to build from (default: HEAD)")
    parser.add_argument("--check", action="store_true", help="fail if site/ differs from a fresh build")
    parser.add_argument("--worktree", action="store_true",
                        help="use the checkout as it is on disk, uncommitted work included")
    parser.add_argument("--skip-tests", action="store_true", help="for a quick look only")
    args = parser.parse_args()

    repo = os.path.abspath(args.repo)
    with tempfile.TemporaryDirectory() as work:
        tree = os.path.join(work, "veilvoice")
        os.makedirs(tree)
        if args.worktree:
            copy_worktree(repo, tree)
        else:
            unpack(repo, args.ref, tree)
        overlay(tree)
        print("building the site from", "the working tree" if args.worktree else args.ref)
        generate(tree)
        front_page_numbers(tree)
        if not args.skip_tests:
            test(tree)
        if args.check:
            out = os.path.join(work, "out")
            collect(tree, out)
            if not importer.same_tree(os.path.join(out, "site"), os.path.join(ROOT, "site")):
                sys.exit("error: site/ is not what a fresh build makes; run tools/build.py")
            print("site/ matches a fresh build")
            return
        collect(tree, ROOT)
    print("site/ is built")


if __name__ == "__main__":
    main()

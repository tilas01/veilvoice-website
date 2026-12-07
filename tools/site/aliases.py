#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Short addresses that are easy to type and send the reader to the right page.

    python tools/site/aliases.py           # write the forwarding pages
    python tools/site/aliases.py --check   # fail if any is out of date

Each repository of the project can be reached by typing its name after the
domain, and a few shorter names work too:

    veilvoice.dev/veilvoice, veilvoice.dev/homepage      -> the home page
    veilvoice.dev/website-source,
    veilvoice.dev/veilvoice-website                      -> veilvoice.dev/website/
    veilvoice.dev/integrity-protection-service,
    veilvoice.dev/veilvoice-integrity-protection-service -> veilvoice.dev/ips/

veilvoice.dev/website/ and veilvoice.dev/ips/ are real pages, written by
tools/site/repos.py. Everything else here is a page that only forwards.

# How a forwarding page works

GitHub Pages cannot answer with a server redirect, so each alias is a small
HTML page at `<alias>/index.html`:

- A refresh tag with a delay of zero sends the reader on with JavaScript
  switched off. Search engines read it as a permanent move.
- A canonical link names the destination, so it is the page that is listed.
- js/forward.js, when scripts run, does the same move with location.replace,
  which keeps the query string and the #fragment and leaves no extra step in
  the back button's history. It is a file rather than an inline script so the
  page keeps to the site's Content-Security-Policy, which allows scripts from
  the site itself only.

The destinations are relative, so a copy of the site hosted somewhere else
forwards within that copy rather than to veilvoice.dev. Only the canonical
link names this site's own address. tools/site/seo.py leaves these pages
alone and keeps them out of the sitemap.
"""

import html
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
SITE = os.path.join(ROOT, "website")

_spec = importlib.util.spec_from_file_location("seo", os.path.join(HERE, "seo.py"))
seo = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(seo)

# Alias -> destination, as a path from the root of the site. "" is the home page.
ALIASES = {
    "veilvoice": "",
    "homepage": "",
    "website-source": "website/",
    "veilvoice-website": "website/",
    "integrity-protection-service": "ips/",
    "veilvoice-integrity-protection-service": "ips/",
}

# What each destination is called in the forwarding page's title.
TITLES = {"": "Home", "website/": "The website", "ips/": "VeilVoice IPS"}

PAGE = """<!doctype html>
<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- Written by tools/site/aliases.py. Edit that, not this. -->
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="refresh" content="0; url={relative}">
<link rel="canonical" href="{canonical}">
<link rel="icon" href="../favicon.ico">
<title>{title} &middot; VeilVoice</title>
<script src="../js/forward.js" data-to="{relative}"></script>
</head>
<body>
<p>This address leads to <a href="{relative}">{shown}</a>.</p>
</body>
</html>
"""


def page(destination):
    relative = "../" + destination if destination else "../"
    shown = seo.BASE.split("://", 1)[1] + destination
    title = TITLES[destination]
    return PAGE.format(
        relative=html.escape(relative, quote=True),
        canonical=html.escape(seo.BASE + destination, quote=True),
        title=title,
        shown=html.escape(shown),
    )


def build():
    return {"website/%s/index.html" % alias: page(target) for alias, target in ALIASES.items()}


def main():
    check = "--check" in sys.argv
    stale = []
    for relative, text in sorted(build().items()):
        path = os.path.join(ROOT, *relative.split("/"))
        try:
            with open(path, encoding="utf-8") as handle:
                current = handle.read()
        except OSError:
            current = None
        if current == text:
            continue
        if check:
            stale.append(relative)
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
    if stale:
        print("these are out of date; run tools/site/aliases.py:")
        print("\n".join("  " + line for line in stale))
        return 1
    print("  %d short addresses forward to their pages" % len(ALIASES))
    return 0


if __name__ == "__main__":
    sys.exit(main())

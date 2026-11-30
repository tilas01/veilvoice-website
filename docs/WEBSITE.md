<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# How the website is made

The VeilVoice website is static files: HTML, CSS and a little JavaScript, with no framework, no build step in the browser and nothing loaded from anyone else's server. This page explains where each part comes from and how to change it.

## Two editions

**The ordinary site** is `site/`. It uses JavaScript for the things that need it: the download checker, the live repository panel, search and the recorded terminal demonstrations. Everything else reads the same with scripts switched off.

**The no-JavaScript edition** is `site/nojs/`. It is a supported edition, not a fallback: `site/nojs/search.html` carries the whole text of the site, so your browser's own find-in-page can search it. The **JavaScript** switch in the header moves between the two.

## Where the pages come from

Most of the site describes VeilVoice, so most of it is generated from [tilas01/veilvoice](https://github.com/tilas01/veilvoice):

```mermaid
flowchart LR
  subgraph veilvoice["tilas01/veilvoice"]
    rust["Rust sources and doc comments"]
    docs["docs/, wiki/, CHANGELOG.md, ROADMAP.md"]
    shared["shared-assets/: pictures, palette, signing key"]
  end
  subgraph website["tilas01/veilvoice-website"]
    source["site/: the pages, styles and scripts"]
    tools["tools/: the generators"]
    build["tools/build.py"]
    out["site/: the finished website"]
  end
  rust --> build
  docs --> build
  shared --> build
  source --> build
  tools --> build
  build --> out
  subgraph chart_key ["Key"]
    direction LR
    key_box["Box: a part of the build"]
    key_arrow["Arrow: what feeds what"]
  end
```

`tools/build.py` unpacks VeilVoice at a chosen commit into a temporary folder, lays this repository's pages and generators over it, runs every generator in dependency order, runs the site's test suites against the result and copies the finished site back into `site/`. It never changes your VeilVoice checkout.

| Generator | What it writes |
| --- | --- |
| VeilVoice's `tools/docs/generate.py` | The reference pages under `site/reference/`, one per crate and per source file |
| `tools/docs/sources.py` | Pages explaining the site's own JavaScript and CSS, under `site/reference/source/` |
| `tools/site/wiki_site.py` | The wiki again, as pages of this site under `site/wiki/` |
| `tools/site/split.py` | The section pages (`what.html`, `download.html` and the rest), cut from `index.html` |
| `tools/site/roadmap.py` | `roadmap.html`, around the pictures VeilVoice draws from `ROADMAP.md` |
| `tools/site/releases.py` | `releases.html`, from VeilVoice's `CHANGELOG.md` |
| `tools/site/faq.py` | `faq.html`, from VeilVoice's `docs/FAQ.md` |
| `tools/site/demo.py` | `site/js/demo-data.js`, from the recorded terminal sessions |
| `tools/site/seo.py` | Every page's canonical address and preview tags, `sitemap.xml` and `robots.txt` |
| `tools/search-index/generate.py` | `site/search-index.json` and `site/nojs/search.html` |

To change what the site says about VeilVoice, change it in tilas01/veilvoice and rebuild. To change how the site looks or works, change `site/` or `tools/` here.

## Building it

You need Python 3.12 or later, node 22 and a clone of VeilVoice beside this one.

```bash
python3 tools/build.py --from ../veilvoice                # build from VeilVoice's main
python3 tools/build.py --from ../veilvoice --ref v0.1.24  # from a release
python3 tools/build.py --from ../veilvoice --check        # confirm site/ is up to date
python3 tools/build.py --from ../veilvoice --worktree     # include uncommitted VeilVoice work
```

Then `python3 hosting/local/serve.py` serves the result at <http://localhost:8000>, with the same security headers as the real server.

## What every build guarantees

- The home page keeps the Google Search Console verification tag. The build refuses to write a home page without it, and the tests fail if it goes.
- Every page names this site's address in its canonical link, and the sitemap lists every page except the 404 page.
- Every site test suite passes against the built pages before they are copied into `site/`.

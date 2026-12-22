<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<div align="center">
  <a href="https://veilvoice.dev/"><img src="https://github.com/tilas01/veilvoice-website/raw/main/assets/icon-animated.gif" width="128" height="128" alt="VeilVoice website icon"></a>
  <h1>VeilVoice website</h1>
  <p><strong>The source of veilvoice.dev, with a no-JavaScript edition that works with scripts switched off.</strong></p>
  <p><a href="https://veilvoice.dev/">veilvoice.dev</a></p>
</div>

[![VeilVoice website: veilvoice.dev](assets/banner.gif)](https://veilvoice.dev/)

The source code of the VeilVoice website. It has two editions: the full one, which uses a little JavaScript for the live demos, the download checker and search, and a no-JavaScript edition built from plain HTML and CSS that works with scripts switched off. A small Python toolkit builds the site from the VeilVoice sources, serves it on your own computer, and holds the nginx setup for running it on a server.

[![checks](https://github.com/tilas01/veilvoice-website/actions/workflows/checks.yml/badge.svg)](https://github.com/tilas01/veilvoice-website/actions/workflows/checks.yml)
[![CodeQL](https://github.com/tilas01/veilvoice-website/actions/workflows/codeql.yml/badge.svg)](https://github.com/tilas01/veilvoice-website/actions/workflows/codeql.yml)
[![zizmor](https://github.com/tilas01/veilvoice-website/actions/workflows/zizmor.yml/badge.svg)](https://github.com/tilas01/veilvoice-website/actions/workflows/zizmor.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/tilas01/veilvoice-website/badge)](https://scorecard.dev/viewer/?uri=github.com/tilas01/veilvoice-website)
[![Licence: GPL-3.0-or-later](https://img.shields.io/badge/licence-GPL--3.0--or--later-blue)](LICENSE)

**The website:** [veilvoice.dev](https://veilvoice.dev/)

## Part of VeilVoice

[VeilVoice](https://github.com/tilas01/veilvoice) removes the voiceprint from a recording and keeps the words. Pitch, formants, timbre and accent are destroyed on your own machine, fully offline, so the speech can still be transcribed but not traced back to a voice. It is written in Rust with no `unsafe` code.

This repository holds only the website, so you can read, check or host it without downloading the whole program. The project lives in:

- [tilas01/veilvoice](https://github.com/tilas01/veilvoice): the program, its releases, the manual and the roadmap.
- **tilas01/veilvoice-website**: this repository, the website.
- **VeilVoice IPS** (Integrity Protection Service): an optional companion that watches for tampering. Its repository is being set up, and this list will link to it once it is public.

## How it works

```mermaid
flowchart LR
  vv["tilas01/veilvoice: the program, its docs and shared pictures"] --> build["tools/build.py"]
  pages["site/ and tools/ in this repository"] --> build
  build --> site["the finished website in site/"]
  site --> web["published at veilvoice.dev"]
  subgraph chart_key ["Key"]
    direction LR
    key_box["Box: a part of the build"]
    key_arrow["Arrow: what feeds what"]
  end
```

The pages that describe VeilVoice are generated from its own sources, so the site always matches the program. [docs/WEBSITE.md](docs/WEBSITE.md) explains each page.

## What is in here

| Folder | What it holds |
| --- | --- |
| [`site/`](site) | The website itself, ready to serve. Every page, picture and script. |
| [`tools/build.py`](tools/build.py) | Builds the site from these pages and a checkout of VeilVoice. |
| [`tools/`](tools) | The generators: the section pages, the releases, roadmap and questions pages, the wiki, the search index and the addresses. |
| [`docs/WEBSITE.md`](docs/WEBSITE.md) | How the site is made, page by page. |
| [`hosting/local/`](hosting/local) | A small server for reading the site on your own computer. |
| [`hosting/veilvoice-host/`](hosting/veilvoice-host) | A program that serves the latest signed release from your computer or a VPS, with a window, a menu and command-line options. |
| [`hosting/nginx/`](hosting/nginx) | The configuration for serving the site from your own server with nginx. |
| [`tests/`](tests) | Checks run on every change. |

Only `site/` is published. Most pages describe VeilVoice, so they are generated from its sources: to change what a page says about the program, change it in tilas01/veilvoice and rebuild. To change how the site looks or works, change `site/` or `tools/` here. [docs/WEBSITE.md](docs/WEBSITE.md) has the details.

## Reading it on your own computer

You need Python 3.12 or later and nothing else.

```bash
git clone https://github.com/tilas01/veilvoice-website.git
cd veilvoice-website
python3 hosting/local/serve.py
```

Open the address it prints, normally <http://localhost:8000>. The server listens on your own computer only, so nothing else can reach it. It sends the same security headers as the real server, so a page that would break there breaks here first.

`python3 hosting/local/serve.py --check` fetches every page once and reports any that fail.

### With veilvoice-host

[`veilvoice-host`](hosting/veilvoice-host) does the same job, but it only serves a release I have signed. Before it starts, it asks to run `git fetch`, brings `main` up to date, and checks that the newest release tag and the commit it serves are both signed by the VeilVoice key. If either check fails, it refuses to start and tells you why.

```bash
cargo build --release --locked
./target/release/veilvoice-host start
```

It serves at <http://127.0.0.1:8720> and turns itself off after four hours without a visitor. Run it with no arguments for a menu, or double-click `veilvoice-host-window` on Windows for a window. [Its README](hosting/veilvoice-host/README.md) covers every option, sharing with your network and VPS mode.

## Hosting it on a server

[`hosting/nginx/veilvoice.conf`](hosting/nginx/veilvoice.conf) serves `site/` over HTTPS behind Cloudflare, with a strict Content-Security-Policy, HSTS and the other security headers in [`veilvoice-headers.conf`](hosting/nginx/veilvoice-headers.conf). It keeps no access log, so the server holds no record of who visited. Replace `your.domain` with your domain and follow the comments at the top of each file.

`veilvoice-host` can do this instead of nginx, with the same headers and no access log. It only serves a signed release and can print a locked-down systemd service for itself. [Its README](hosting/veilvoice-host/README.md#on-a-vps) has the steps.

## Building the site

You need Python 3.12 or later, node 22 and a clone of [VeilVoice](https://github.com/tilas01/veilvoice) beside this one.

```bash
python3 tools/build.py --from ../veilvoice                # from VeilVoice's main
python3 tools/build.py --from ../veilvoice --ref v0.1.24  # from a release
python3 tools/build.py --from ../veilvoice --check        # confirm site/ is up to date
```

It reads VeilVoice through git, so uncommitted work never reaches the site, and it changes nothing in that checkout. Every generator runs, then every site test suite, and only then is `site/` replaced. Every link points at this website's address, the 404 page stays out of the sitemap and the home page keeps the Google Search Console tag.

Before I push, `python3 tools/precheck.py` runs every step of the checks workflow here and exits non-zero if any failed. The workflow fails if it gains a step the script does not run.

## The Search Console tag

The home page carries a `google-site-verification` tag. Google uses it to confirm that this site is mine, and drops the site from Search Console the moment it disappears. It must stay on the home page for good. The build adds it, the tests fail without it, and the publishing workflow refuses to publish a home page that lacks it.

## How this repository is kept safe

- **Every commit is signed** with my key, as tilas01.
- **CodeQL** scans the scripts and workflows, and `tools/repo/sarif_summary.py` lists each finding in the run's log as well as the Security tab.
- **zizmor** checks every workflow change. It is installed only if its hash matches the pinned one.
- **OpenSSF Scorecard** compares the repository's settings with good practice.
- **Dependabot** proposes updates to the pinned actions, to zizmor and to the Rust crates veilvoice-host uses, each held back for seven days after release. Nothing merges by itself.

## Reporting a problem

- **Something wrong on the website**, such as a broken page or a dead link: [open an issue here](https://github.com/tilas01/veilvoice-website/issues).
- **Something wrong with the program**: [open an issue on tilas01/veilvoice](https://github.com/tilas01/veilvoice/issues).
- **A security problem with either**: report it privately, as [SECURITY.md](SECURITY.md) explains. Please don't open a public issue for it.

## Licence

GPL-3.0-or-later, copyright tilas01, the same as VeilVoice. The full text is in [LICENSE](LICENSE).

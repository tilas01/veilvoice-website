// SPDX-License-Identifier: GPL-3.0-or-later
//
// Where the site is, for every suite.
//
// These suites run in two places. In tilas01/veilvoice-website on its own, the
// site is site/ and VeilVoice's own files aren't there. In the tree
// tools/build.py lays out, this repository's site becomes website/ beside a
// checkout of VeilVoice, with its docs, shared assets and capture scripts.
//
// A check that reads one of VeilVoice's own files only runs where VeilVoice is
// there, so it still runs on every build of the site and never fails here for
// a file this repository doesn't hold. The layout decides that, not whether
// one of those files exists: a file missing from VeilVoice has to fail the build.

"use strict";

const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(__dirname, "..", "..");
const SITE_DIR = fs.existsSync(path.join(ROOT, "website", "index.html")) ? "website" : "site";
const VEILVOICE = SITE_DIR === "website";

module.exports = { ROOT, SITE_DIR, VEILVOICE };

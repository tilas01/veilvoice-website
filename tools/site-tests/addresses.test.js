// SPDX-License-Identifier: GPL-3.0-or-later
//
// Every page says where it lives, and a crawler is told it may read the site.
//
// # The defect this exists to stop coming back
//
// `og:image` was `assets/banner.png` on every page: a relative URL, typed by
// hand. The crawlers that read these tags do not resolve relative URLs against
// the page, so every link to this site, in every chat application and every
// social network, showed no picture at all. Nothing on the page looked wrong,
// which is why it survived: the tag was there, it was spelled correctly, and
// it named a file that exists.
//
// There was no `og:url` and no canonical link either, so a page reachable at
// more than one address is more than one page as far as an index is concerned,
// and two of them, `404.html` and `wiki.html`, carried no tags at all.
//
// # Why this is here as well as `tools/site/seo.py --check`
//
// That check asks "is each page exactly what the generator would write". This
// one asks "is what the generator writes correct". They fail differently: a
// generator that starts emitting relative image URLs passes the first check on
// every page and fails this one on every page.

"use strict";

const { SITE_DIR } = require("./where.js");
const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(__dirname, "..", "..");
const SITE = path.join(ROOT, SITE_DIR);

function read(rel) {
  return fs.readFileSync(path.join(ROOT, rel), "utf8");
}

// A page that only forwards to another (tools/site/aliases.py) has no header,
// no previews and no place in the sitemap: it is gone before it is seen.
// addresses.test.js checks those pages on their own terms.
const FORWARDS = /<meta\s+http-equiv="refresh"/i;

/** Every page that only forwards to another, relative to `website/`. */
function forwarding(dir = SITE, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name < b.name ? -1 : 1)) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) { forwarding(full, out); }
    else if (entry.name.endsWith(".html") && FORWARDS.test(fs.readFileSync(full, "utf8"))) {
      out.push(path.relative(SITE, full).replace(/\\/g, "/"));
    }
  }
  return out;
}

/** Every page of the site, relative to `website/`, sorted. */
function pages(dir = SITE, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name < b.name ? -1 : 1)) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) { pages(full, out); }
    else if (entry.name.endsWith(".html") && !FORWARDS.test(fs.readFileSync(full, "utf8"))) {
      out.push(path.relative(SITE, full).replace(/\\/g, "/"));
    }
  }
  return out;
}

function run() {
  let failures = 0;
  const fail = (why) => { failures += 1; console.log(`FAIL ${why}`); };
  const pass = (what) => console.log(`  ok  ${what}`);

  const all = pages();

  // robots.txt: readable, and it says where the sitemap is.
  let robots = null;
  try { robots = read(SITE_DIR + "/robots.txt"); } catch (e) { /* reported below */ }
  if (robots === null) {
    fail(SITE_DIR + "/robots.txt is missing, so a crawler is told nothing at all");
  } else if (!/^\s*User-agent:\s*\*/m.test(robots) || !/^\s*Allow:\s*\/\s*$/m.test(robots)) {
    fail(SITE_DIR + "/robots.txt does not allow every crawler to read the whole site");
  } else if (!/^Sitemap:\s*https:\/\/\S+\/sitemap\.xml\s*$/m.test(robots)) {
    fail(SITE_DIR + "/robots.txt names no sitemap, so a crawler has to guess at the pages");
  } else {
    pass("robots.txt allows the whole site and names the sitemap");
  }

  // The sitemap lists every page, and nothing that is not one.
  let sitemap = null;
  try { sitemap = read(SITE_DIR + "/sitemap.xml"); } catch (e) { /* reported below */ }
  if (sitemap === null) {
    fail(SITE_DIR + "/sitemap.xml is missing");
  } else {
    const listed = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(m => m[1]);
    const base = listed.length ? listed[0].replace(/[^/]*$/, "") : "";
    const tails = new Set(listed.map(url => url.slice(base.length) || "index.html"));
    // A page whose canonical is another page (the no-JavaScript front page)
    // is that page's second edition and is rightly left out.
    const own = rel => {
      const m = read(SITE_DIR + "/" + rel).match(/<link rel="canonical" href="([^"]*)"/);
      const tail = m ? m[1].slice(base.length) : null;
      return tail === null || tail === rel || tail + "index.html" === rel || (tail === "" && rel === "index.html");
    };
    // The not-found page is taken out of the published sitemap on purpose
    // (tools/import-site.py), so it may be there or not.
    const missing = all.filter(rel => rel !== "404.html" && own(rel) && !tails.has(rel) &&
                                      !tails.has(rel.replace(/index\.html$/, "")));
    const doubled = all.filter(rel => !own(rel) && (tails.has(rel) || tails.has(rel.replace(/index\.html$/, ""))));
    if (doubled.length) {
      fail(`${doubled.length} page(s) name another page as canonical but are still in the ` +
           `sitemap: ${doubled.slice(0, 5).join(", ")}`);
    }
    if (!listed.length) {
      fail(SITE_DIR + "/sitemap.xml lists no pages");
    } else if (missing.length) {
      fail(`${missing.length} page(s) are not in the sitemap, so nothing points a ` +
           `crawler at them: ${missing.slice(0, 5).join(", ")}` +
           (missing.length > 5 ? ", ..." : ""));
    } else {
      pass(`the sitemap lists all ${all.length} pages`);
    }
  }

  // Each page: one canonical, one og:url, and an absolute preview picture.
  const noCanonical = [];
  const manyCanonical = [];
  const relativeImage = [];
  const noTitle = [];
  for (const rel of all) {
    const html = read(SITE_DIR + "/" + rel);
    const canonical = [...html.matchAll(/<link rel="canonical" href="([^"]*)"/g)];
    if (!canonical.length) { noCanonical.push(rel); }
    else if (canonical.length > 1) { manyCanonical.push(rel); }
    else if (!/^https:\/\//.test(canonical[0][1])) { relativeImage.push(`${rel} (canonical)`); }

    for (const m of html.matchAll(/<meta (?:property|name)="(?:og:image|twitter:image|og:url)" content="([^"]*)"/g)) {
      if (!/^https:\/\//.test(m[1])) { relativeImage.push(`${rel}: ${m[1]}`); }
    }
    if (!/<meta property="og:title" content="[^"]+"/.test(html)) { noTitle.push(rel); }
  }

  if (noCanonical.length) {
    fail(`${noCanonical.length} page(s) have no canonical link, so an index cannot ` +
         `tell which address is the page's own: ${noCanonical.slice(0, 5).join(", ")}`);
  } else if (manyCanonical.length) {
    fail(`${manyCanonical.length} page(s) declare more than one canonical address: ` +
         manyCanonical.slice(0, 5).join(", "));
  } else {
    pass(`all ${all.length} pages name one canonical address`);
  }

  if (relativeImage.length) {
    fail(`${relativeImage.length} address(es) are relative. A crawler reading these ` +
         `tags does not resolve them against the page, so the link preview has no ` +
         `picture: ${relativeImage.slice(0, 5).join("; ")}`);
  } else {
    pass("every address and preview picture is absolute");
  }

  if (noTitle.length) {
    fail(`${noTitle.length} page(s) carry no og:title, so a link to them shows the ` +
         `URL: ${noTitle.slice(0, 5).join(", ")}`);
  } else {
    pass("every page carries a preview title");
  }

  // A forwarding page names a listed page as canonical, and is not listed itself.
  const listedUrls = new Set(sitemap ? [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map(m => m[1]) : []);
  const badForward = [];
  const shortcuts = forwarding();
  for (const rel of shortcuts) {
    const html = read(SITE_DIR + "/" + rel);
    const canonical = [...html.matchAll(/<link rel="canonical" href="([^"]*)"/g)].map(m => m[1]);
    const own = [...listedUrls].some(url => url.endsWith("/" + rel.replace(/index\.html$/, "")));
    if (canonical.length !== 1) { badForward.push(`${rel}: ${canonical.length} canonical links`); }
    else if (!listedUrls.has(canonical[0])) { badForward.push(`${rel}: forwards to ${canonical[0]}, which the sitemap does not list`); }
    if (own) { badForward.push(`${rel}: is in the sitemap, but only forwards`); }
  }
  if (badForward.length) {
    fail(`forwarding pages that would mislead a crawler: ${badForward.slice(0, 5).join("; ")}`);
  } else {
    pass(`all ${shortcuts.length} short addresses name their destination as canonical and stay out of the sitemap`);
  }

  // The site's name in search results, from the front page's WebSite data.
  const named = /<script type="application\/ld\+json">(\{[^<]*\})<\/script>/.exec(read(SITE_DIR + "/index.html"));
  let site = null;
  try { site = named ? JSON.parse(named[1]) : null; } catch (e) { site = null; }
  if (!site || site["@type"] !== "WebSite" || site.name !== "VeilVoice") {
    fail("the front page carries no readable WebSite data naming VeilVoice, so Google guesses the site's name");
  } else {
    pass("the front page names the site VeilVoice for search results");
  }

  // The icon search results show: linked from the home page, and there.
  const home = read(SITE_DIR + "/index.html");
  const icons = [...home.matchAll(/<link rel="icon" href="([^"]+)"[^>]*>/g)].map(m => m[1]);
  const absent = icons.filter(href => !fs.existsSync(path.join(SITE, href)));
  if (!icons.length) {
    fail("the home page links no icon, so search results show a blank globe");
  } else if (absent.length) {
    fail(`the home page links icons that are not on the site: ${absent.join(", ")}`);
  } else if (!fs.existsSync(path.join(SITE, "favicon.ico"))) {
    fail(SITE_DIR + "/favicon.ico is missing, and browsers ask for it at the root");
  } else {
    pass(`the home page links ${icons.length} icons, and favicon.ico is at the root`);
  }

  return failures;
}

module.exports = { name: "every page says where it lives", run };

if (require.main === module) { process.exit(run() === 0 ? 0 : 1); }

# SPDX-License-Identifier: GPL-3.0-or-later
"""Checks for the site and the tools that build and serve it.

    python3 -m unittest discover -s tests

Standard library only, so they run anywhere Python 3.12 or later does.
"""

import importlib.util
import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# The exact tag Google Search Console verified. It must never leave the home
# page, so this checks the whole tag rather than only its name.
VERIFICATION = (
    '<meta name="google-site-verification" '
    'content="PrXwNiHGNWIM2txx_q0gUkifC33DUK5qk3cMkXYangc" />'
)


def load(relative, name):
    spec = importlib.util.spec_from_file_location(name, ROOT / relative)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


importer = load("tools/import-site.py", "import_site")
serve = load("hosting/local/serve.py", "serve")


class SearchConsoleTag(unittest.TestCase):
    def test_the_home_page_carries_the_tag(self):
        html = (ROOT / "site" / "index.html").read_text(encoding="utf-8")
        head = html.split("</head>", 1)[0]
        self.assertIn(VERIFICATION, head)

    def test_the_importer_writes_the_same_tag(self):
        self.assertEqual(importer.VERIFICATION, VERIFICATION)

    def test_the_tag_goes_in_after_the_viewport_line(self):
        page = '<head>\n<meta name="viewport" content="x">\n<title>t</title>\n</head>'
        out = importer.add_verification(page)
        self.assertLess(out.index("viewport"), out.index(VERIFICATION))
        self.assertLess(out.index(VERIFICATION), out.index("<title>"))

    def test_adding_it_twice_changes_nothing(self):
        page = importer.add_verification('<meta name="viewport" content="x">')
        self.assertEqual(importer.add_verification(page), page)


class Sitemap(unittest.TestCase):
    def test_the_not_found_page_is_left_out(self):
        xml = ("<urlset>\n  <url><loc>https://x/404.html</loc></url>\n"
               "  <url><loc>https://x/faq.html</loc></url>\n</urlset>\n")
        out = importer.clean_sitemap(xml)
        self.assertNotIn("404.html", out)
        self.assertIn("faq.html", out)

    def test_the_published_sitemap_lists_the_home_page_and_not_404(self):
        xml = (ROOT / "site" / "sitemap.xml").read_text(encoding="utf-8")
        self.assertIn("<loc>https://veilvoice.dev/</loc>", xml)
        self.assertNotIn("404.html", xml)

    def test_robots_names_the_sitemap(self):
        robots = (ROOT / "site" / "robots.txt").read_text(encoding="utf-8")
        self.assertIn("Sitemap: https://veilvoice.dev/sitemap.xml", robots)
        self.assertNotIn("github.io", robots)


class NewAddress(unittest.TestCase):
    def moved(self, text):
        return importer.OLD.sub(importer._moved, text)

    def test_links_move(self):
        self.assertEqual(
            self.moved('href="https://tilas01.github.io/veilvoice/faq.html"'),
            'href="https://veilvoice.dev/faq.html"',
        )

    def test_the_bare_address_moves(self):
        self.assertEqual(self.moved("https://tilas01.github.io/veilvoice"),
                         "https://veilvoice.dev")

    def test_the_second_old_address_moves_too(self):
        self.assertEqual(
            self.moved('href="https://tilas01.github.io/veilvoice-website/wiki.html#a"'),
            'href="https://veilvoice.dev/wiki.html#a"',
        )

    def test_link_text_without_a_scheme_moves(self):
        self.assertEqual(self.moved("[tilas01.github.io/veilvoice](x)"),
                         "[veilvoice.dev](x)")

    def test_the_new_address_is_left_alone(self):
        text = "https://veilvoice.dev/ and veilvoice.dev"
        self.assertEqual(self.moved(text), text)

    def test_the_source_repository_is_left_alone(self):
        text = "https://github.com/tilas01/veilvoice"
        self.assertEqual(self.moved(text), text)


aliases = load("tools/site/aliases.py", "aliases")


class ShortAddresses(unittest.TestCase):
    """veilvoice.dev/<repository name> reaches that repository's page."""

    def test_every_alias_is_published_and_forwards(self):
        for alias, target in aliases.ALIASES.items():
            page = (ROOT / "site" / alias / "index.html").read_text(encoding="utf-8")
            with self.subTest(alias=alias):
                self.assertIn('http-equiv="refresh"', page)
                self.assertIn('<link rel="canonical" href="https://veilvoice.dev/%s">' % target, page)
                self.assertIn('src="../js/forward.js"', page)

    def test_the_long_names_reach_the_same_pages(self):
        self.assertEqual(aliases.ALIASES["integrity-protection-service"], "ips/")
        self.assertEqual(aliases.ALIASES["veilvoice-integrity-protection-service"], "ips/")
        self.assertEqual(aliases.ALIASES["website-source"], "website/")
        self.assertEqual(aliases.ALIASES["veilvoice-website"], "website/")
        self.assertEqual(aliases.ALIASES["veilvoice"], "")
        self.assertEqual(aliases.ALIASES["homepage"], "")

    def test_the_destinations_are_real_listed_pages(self):
        xml = (ROOT / "site" / "sitemap.xml").read_text(encoding="utf-8")
        for target in set(aliases.ALIASES.values()):
            self.assertIn("<loc>https://veilvoice.dev/%s</loc>" % target, xml)
        for alias in aliases.ALIASES:
            self.assertNotIn("veilvoice.dev/%s/</loc>" % alias, xml)


class Icons(unittest.TestCase):
    """The icon Google shows beside the site in search results."""

    def test_the_home_page_links_the_icons(self):
        head = (ROOT / "site" / "index.html").read_text(encoding="utf-8").split("</head>", 1)[0]
        self.assertIn('<link rel="icon" href="favicon.ico">', head)
        self.assertIn('<link rel="icon" href="assets/icon-192.png" type="image/png" sizes="192x192">', head)

    def test_the_ico_holds_a_48_pixel_image(self):
        blob = (ROOT / "site" / "favicon.ico").read_bytes()
        count = int.from_bytes(blob[4:6], "little")
        sides = {blob[6 + 16 * i] or 256 for i in range(count)}
        self.assertIn(48, sides)

    def test_the_large_icon_is_a_multiple_of_48(self):
        blob = (ROOT / "site" / "assets" / "icon-192.png").read_bytes()
        width = int.from_bytes(blob[16:20], "big")
        height = int.from_bytes(blob[20:24], "big")
        self.assertEqual(width, height)
        self.assertEqual(width % 48, 0)


old_address = load("tools/old_address.py", "old_address")


class OldAddress(unittest.TestCase):
    """No file, in any folder, names the old GitHub Pages address.

    tools/old_address.py is the same file as tilas01/veilvoice's
    tools/audit/old_address.py, so the rule is one rule in every repository."""

    def test_the_reader_finds_every_form(self):
        self.assertEqual(old_address.self_test(), 0)

    def test_no_file_names_the_old_address(self):
        self.assertEqual(old_address.scan(old_address.root()), [])


class LocalServer(unittest.TestCase):
    def test_it_sends_the_real_servers_policy(self):
        names = {name.lower(): value for name, value in serve.security_headers()}
        self.assertIn("content-security-policy", names)
        self.assertIn("script-src 'self'", names["content-security-policy"])
        self.assertIn("frame-ancestors 'none'", names["content-security-policy"])
        self.assertIn("x-content-type-options", names)

    def test_it_drops_what_only_works_over_https(self):
        names = {name.lower(): value for name, value in serve.security_headers()}
        self.assertNotIn("strict-transport-security", names)
        self.assertNotIn("upgrade-insecure-requests", names["content-security-policy"])


class RedesignDraft(unittest.TestCase):
    """My redesign draft in drafts/redesign: every choice toggles, with or without scripts."""

    DIR = ROOT / "drafts" / "redesign"

    @classmethod
    def setUpClass(cls):
        cls.build = load("drafts/redesign/build.py", "redesign_build")
        cls.js = (cls.DIR / "index.html").read_text(encoding="utf-8")
        cls.nojs = (cls.DIR / "nojs.html").read_text(encoding="utf-8")

    def test_the_committed_pages_match_the_generator(self):
        self.assertEqual(self.build.page(script=True), self.js)
        self.assertEqual(self.build.page(script=False), self.nojs)

    def test_every_choice_has_exactly_one_default(self):
        groups = ["palette"] + [g for g, _, _ in self.build.GLOBAL + self.build.SECTIONS]
        for page in (self.js, self.nojs):
            for group in groups:
                inputs = re.findall(rf'<input type="radio" form="picks" name="{group}"[^>]*>', page)
                self.assertGreater(len(inputs), 1, group)
                self.assertEqual(sum(" checked" in i for i in inputs), 1, group)

    def test_every_section_can_be_left_out(self):
        for group, _, options in self.build.SECTIONS:
            self.assertEqual(options[-1][0], "off", group)

    def test_the_no_javascript_page_has_no_script(self):
        self.assertNotIn("<script", self.nojs.lower())

    def test_the_export_works_without_javascript(self):
        # The picks live in one GET form, so Export puts them in the address bar.
        for page in (self.js, self.nojs):
            self.assertIn('<form id="picks" class="picker" method="get"', page)
            self.assertIn('id="export"', page)

    def test_nothing_is_loaded_from_another_server(self):
        for page in (self.js, self.nojs):
            self.assertIsNone(re.search(r"""<(script|link|img|iframe|source|video|audio)[^>]+(src|href|srcset|poster)\s*=\s*["']?(https?:)?//""", page))
            self.assertNotIn("@import", page)
            self.assertIsNone(re.search(r"""url\(\s*["']?(https?:)?//""", page))

    def test_code_is_set_in_jetbrains_mono(self):
        for page in (self.js, self.nojs):
            self.assertIn('--mono:"JetBrains Mono"', page)
            self.assertIn("code,pre,kbd,samp,.mono{font-family:var(--mono)}", page)

    def test_jetbrains_mono_is_served_from_here(self):
        # Every weight the draft uses comes from fonts/, under the OFL that ships beside it.
        fonts = self.DIR / "fonts"
        self.assertIn("SIL Open Font License, Version 1.1", (fonts / "OFL.txt").read_text(encoding="utf-8"))
        rules = self.build.BASE_CSS.replace(self.build.FONT_CSS, "")
        used = {int(w) for w in re.findall(r"font-weight:(\d+)", rules)} | {400, 700}
        for page in (self.js, self.nojs):
            faces = re.findall(r'@font-face\{font-family:"JetBrains Mono";src:url\("fonts/([\w-]+\.woff2)"\) format\("woff2"\);font-weight:(\d+);font-display:swap\}', page)
            self.assertEqual({int(w) for _, w in faces}, used)
            for name, _ in faces:
                self.assertTrue((fonts / name).is_file(), name)

    def test_a_bad_palette_is_refused(self):
        good = {t: "#123456" for t in self.build.TOKENS} | {"name": "Fine"}
        self.build.check_palettes({"fine-1": good})
        for key, change in (("Bad Key", {}), ("x\"y", {}), ("ok", {"bg": "red"}),
                            ("ok", {"fg": "#12345"}), ("ok", {"accent": "#12345g;x"}),
                            ("ok", {"light": "yes"})):
            with self.assertRaises(ValueError, msg=(key, change)):
                self.build.check_palettes({key: good | change})

    def test_light_palettes_ask_for_light_controls(self):
        palettes = json.loads((self.DIR / "palettes.json").read_text(encoding="utf-8"))
        css = self.build.palette_css(palettes)
        for key, p in palettes.items():
            scheme = "light" if p.get("light") else "dark"
            self.assertRegex(css, rf"#palette-{key}:checked\)\{{[^}}]*color-scheme:{scheme}\}}")
        self.assertTrue(palettes["tokyo-night-light"]["light"])
        self.assertTrue(palettes["paper"]["light"])

    def test_the_draft_carries_no_artwork(self):
        images = [p for p in self.DIR.rglob("*") if p.suffix.lower() in {".svg", ".png", ".gif", ".jpg", ".jpeg", ".webp", ".avif"}]
        self.assertEqual(images, [])
        for page in (self.js, self.nojs):
            self.assertNotIn('class="art"', page)

    def test_the_palette_set_is_the_agreed_one(self):
        palettes = json.loads((self.DIR / "palettes.json").read_text(encoding="utf-8"))
        self.assertEqual(list(palettes), [
            "dusk", "dusk-amber", "dusk-violet", "dusk-teal", "ink-amber", "ink", "veil", "ember", "mist",
            "tokyo-night", "tokyo-night-storm", "tokyo-night-light", "gruvbox", "dracula", "nord",
            "catppuccin", "everforest", "solarized", "rose-pine", "paper"])

    def test_the_house_style_holds(self):
        for page in (self.js, self.nojs, (self.DIR / "build.py").read_text(encoding="utf-8")):
            self.assertNotIn("\u2014", page)
            self.assertIsNone(re.search(r"&mdash;|&#0*8212;|&#[xX]0*2014;|\\2014", page))
        self.assertIn('<html lang="en-GB">', self.js)

    def test_every_existing_palette_stays_an_option(self):
        themes = (ROOT / "site" / "css" / "themes.css").read_text(encoding="utf-8")
        existing = set(re.findall(r'data-theme="([a-z-]+)"', themes))
        drafts = set(json.loads((self.DIR / "palettes.json").read_text(encoding="utf-8")))
        self.assertTrue(existing <= drafts, existing - drafts)


# Number words as the site writes them, up to 999.
_UNITS = ("zero one two three four five six seven eight nine ten eleven twelve thirteen "
          "fourteen fifteen sixteen seventeen eighteen nineteen").split()
_TENS = "twenty thirty forty fifty sixty seventy eighty ninety".split()
_ORDINALS = {"first": "one", "second": "two", "third": "three", "fifth": "five",
             "eighth": "eight", "ninth": "nine", "twelfth": "twelve"}


def number(text):
    """'357', 'forty-three' or 'Nine' as an int; None if it isn't a number."""
    text = text.lower().strip()
    if text.isdigit():
        return int(text)
    total = 0
    for part in text.replace(" and ", " ").replace("-", " ").split():
        if part in _UNITS:
            total += _UNITS.index(part)
        elif part in _TENS:
            total += 20 + 10 * _TENS.index(part)
        elif part == "hundred":
            total = (total or 1) * 100
        else:
            return None
    return total


def ordinal(word):
    """'forty-third' as 43."""
    *head, last = word.lower().split("-")
    last = _ORDINALS.get(last) or (last[:-4] + "y" if last.endswith("ieth") else last[:-2])
    return number("-".join([*head, last]))


def visible_text(path):
    html = (ROOT / "site" / path).read_text(encoding="utf-8")
    html = re.sub(r"<(script|style)\b.*?</\1>", " ", html, flags=re.S)
    return " ".join(re.sub(r"<[^>]+>", " ", html).replace("&nbsp;", " ").split())


class StatedCountsMatchTheSources(unittest.TestCase):
    """The site's pages state the audit's totals and the number of platforms in
    words. Both went stale once (the questions page kept saying nine rounds and
    eighty-three defects for weeks), so each is checked against where it comes
    from: the audit published on the site, and the verification guide's list of
    platforms that get a signed archive."""

    # Every way a page states the audit's running total. History pages (the
    # roadmap, the releases, the audit itself) quote older totals on purpose.
    TOTALS = (
        r"\*?\*?([0-9a-z-]+) defects\*?\*? (?:have been )?found and fixed across ([a-z-]+) audit rounds",
        r"\b([A-Za-z-]+) rounds, ([a-z0-9-]+) defects found and fixed",
    )
    PAGES = ("index.html", "faq.html", "wiki/Doc-FAQ.html", "wiki/Doc-README.html", "nojs/index.html")
    # These two state a total today, so finding none means the wording moved
    # and the patterns above need to follow. The others only have to be right
    # if they ever state one again.
    STATES_A_TOTAL = ("index.html", "wiki/Doc-README.html")

    def audit(self):
        text = visible_text("wiki/Doc-AUDIT.html")
        findings = max(int(n) for n in re.findall(r"\bF-(\d+)\b", text))
        rounds = max(filter(None, (ordinal(w) for w in re.findall(r"\b[Tt]he ([a-z]+(?:-[a-z]+)?) round\b", text))))
        return findings, rounds

    def test_number_words(self):
        self.assertEqual(number("forty-three"), 43)
        self.assertEqual(number("Eighty-three"), 83)
        self.assertEqual(number("357"), 357)
        self.assertEqual(ordinal("forty-third"), 43)
        self.assertEqual(ordinal("twentieth"), 20)
        self.assertEqual(ordinal("ninth"), 9)

    def test_every_stated_audit_total_matches_the_audit(self):
        findings, rounds = self.audit()
        for page in self.PAGES:
            text = visible_text(page)
            found = 0
            for i, pattern in enumerate(self.TOTALS):
                for match in re.finditer(pattern, text):
                    found += 1
                    defects, stated_rounds = match.groups() if i == 0 else match.groups()[::-1]
                    self.assertEqual((number(defects), number(stated_rounds)), (findings, rounds),
                                     f"{page}: '{match.group(0)}'")
            if page in self.STATES_A_TOTAL:
                self.assertGreater(found, 0, f"{page} states no audit total these patterns can read")

    def test_every_stated_platform_count_matches_the_guide(self):
        guide = re.search(r"\b([A-Za-z]+) platforms get a signed archive", visible_text("wiki/Doc-GUIDE-VERIFY.html"))
        self.assertIsNotNone(guide)
        platforms = number(guide.group(1))
        for page in ("index.html", "download.html", "faq.html"):
            found = 0
            for match in re.finditer(r"\b([A-Za-z0-9-]+) platforms\b", visible_text(page)):
                stated = number(match.group(1))
                if stated is not None:
                    found += 1
                    self.assertEqual(stated, platforms, f"{page}: '{match.group(0)}'")
            self.assertGreater(found, 0, f"{page} states no platform count")


if __name__ == "__main__":
    unittest.main()

# SPDX-License-Identifier: GPL-3.0-or-later
"""Build my website redesign draft: one page where every choice is toggled in place.

    python3 drafts/redesign/build.py

Writes index.html (with a small script for copying my picks) and nojs.html (the
same page with no script at all). Both work without JavaScript: the toggles are
radio buttons and the page reacts to them through CSS alone. Standard library only.
"""

import html
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOKENS = ["bg", "bg-soft", "bg-inset", "border", "fg", "muted",
          "accent", "accent-2", "cyan", "ok", "warn", "err"]

# Every choice on the page: (group id, label, [(value, label), ...]).
# The first option is the default. A section's last option is always "off",
# which is my "don't include".
GLOBAL = [
    ("font", "Heading font", [("mono", "JetBrains Mono"), ("sans", "System sans"), ("serif", "Serif")]),
    ("density", "Spacing", [("comfortable", "Comfortable"), ("compact", "Compact")]),
    ("corners", "Corners", [("round", "Rounded"), ("square", "Square")]),
    ("nav", "Navigation", [("top", "Top bar"), ("side", "Side rail"), ("off", "Don't include")]),
]
SECTIONS = [
    ("hero", "Opening", [("split", "Split with a terminal"), ("centred", "Centred"), ("terminal", "Terminal first"), ("off", "Don't include")]),
    ("how", "What happens to a recording", [("flow", "Flow diagram"), ("steps", "Numbered steps"), ("off", "Don't include")]),
    ("features", "What it does", [("cards", "Cards"), ("list", "Plain list"), ("off", "Don't include")]),
    ("demo", "Terminal demo", [("on", "Show"), ("off", "Don't include")]),
    ("download", "Download", [("buttons", "Big buttons"), ("table", "Table by platform"), ("off", "Don't include")]),
    ("verify", "Verify a download", [("full", "Hash and signature"), ("short", "Commands only"), ("off", "Don't include")]),
    ("security", "Why it cannot be undone", [("table", "Table"), ("cards", "Three cards"), ("off", "Don't include")]),
    ("roadmap", "Roadmap teaser", [("on", "Show"), ("off", "Don't include")]),
    ("faq", "Questions", [("open", "Expanded"), ("folded", "Folded"), ("off", "Don't include")]),
    ("footer", "Footer", [("full", "Full"), ("slim", "Slim"), ("off", "Don't include")]),
]


def radios(group, options, legend):
    out = [f'<fieldset class="pick"><legend>{html.escape(legend)}</legend>']
    for i, (value, label) in enumerate(options):
        checked = " checked" if i == 0 else ""
        out.append(f'<label><input type="radio" form="picks" name="{group}" value="{value}" '
                   f'id="{group}-{value}"{checked}> {html.escape(label)}</label>')
    out.append("</fieldset>")
    return "".join(out)


KEY = re.compile(r"[a-z][a-z0-9-]*")
COLOUR = re.compile(r"#[0-9a-f]{6}")


def check_palettes(palettes):
    """Refuse a palette whose key or colours could break out of the CSS or HTML they go into."""
    for key, p in palettes.items():
        if not KEY.fullmatch(key):
            raise ValueError(f"palette key {key!r} must be lower-case letters, digits and hyphens")
        for token in TOKENS:
            if not COLOUR.fullmatch(str(p.get(token, ""))):
                raise ValueError(f"palette {key}: {token} must be a #rrggbb colour, not {p.get(token)!r}")
        if not isinstance(p.get("light", False), bool):
            raise ValueError(f"palette {key}: light must be true or false")


def palette_css(palettes):
    rules, first = [], True
    for key, p in palettes.items():
        body = ";".join(f"--{t}:{p[t]}" for t in TOKENS)
        scheme = "light" if p.get("light") else "dark"
        selector = f'body:has(#palette-{key}:checked)'
        if first:
            selector = "body, " + selector
            first = False
        rules.append(f"{selector}{{{body};color-scheme:{scheme}}}")
    return "\n".join(rules)


def choice_css():
    rules = []
    for group, _, options in GLOBAL + SECTIONS:
        values = [v for v, _ in options]
        for v in values:
            # Each variant of a section is a block with data-v; only the chosen one shows.
            rules.append(f'body:has(#{group}-{v}:checked) [data-g="{group}"] > [data-v]:not([data-v="{v}"]){{display:none}}')
        if "off" in values:
            rules.append(f'body:has(#{group}-off:checked) [data-g="{group}"]{{opacity:.55}}')
    rules += [
        'body:has(#font-sans:checked){--head:system-ui,"Segoe UI",sans-serif}',
        'body:has(#font-serif:checked){--head:Georgia,"Times New Roman",serif}',
        'body:has(#density-compact:checked){--gap:14px;--pad:18px}',
        'body:has(#corners-square:checked){--r:0px}',
        'body:has(#nav-side:checked) .shell{grid-template-columns:200px 1fr}',
        'body:has(#nav-side:checked) .topnav{display:none}',
        'body:not(:has(#nav-side:checked)) .sidenav{display:none}',
        'body:has(#nav-off:checked) .topnav, body:has(#nav-off:checked) .sidenav{display:none}',
    ]
    return "\n".join(rules)


# JetBrains Mono 2.304, self-hosted from fonts/ under the OFL (fonts/OFL.txt), so
# nothing is fetched from another server. One face per weight the CSS below uses.
FONT_WEIGHTS = {400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold"}
FONT_CSS = "\n".join(
    f'@font-face{{font-family:"JetBrains Mono";src:url("fonts/JetBrainsMono-{name}.woff2") format("woff2");'
    f"font-weight:{weight};font-display:swap}}"
    for weight, name in FONT_WEIGHTS.items()
)

BASE_CSS = FONT_CSS + """
:root{--mono:"JetBrains Mono","JetBrainsMono Nerd Font",ui-monospace,"Cascadia Code",Consolas,monospace;--head:var(--mono);--gap:28px;--pad:32px;--r:10px}
*{box-sizing:border-box}html{scroll-behavior:smooth}
body{margin:0;background:var(--bg);color:var(--fg);font:16px/1.6 system-ui,"Segoe UI",sans-serif}
code,pre,kbd,samp,.mono{font-family:var(--mono)}
h1,h2,h3{font-family:var(--head);line-height:1.2;margin:0 0 .5em}
a{color:var(--accent)}a:hover{color:var(--accent-2)}
.picker{position:sticky;top:0;z-index:5;background:var(--bg-inset);border-bottom:1px solid var(--border);padding:8px 16px;display:flex;flex-wrap:wrap;gap:8px 20px;align-items:center;font-size:13px}
.picker strong{font-family:var(--mono);color:var(--accent)}
.pick{border:0;margin:0;padding:0;display:inline-flex;flex-wrap:wrap;gap:4px 10px;align-items:center}
.pick legend{float:left;color:var(--muted);margin-right:6px;font-size:12px;text-transform:uppercase;letter-spacing:.05em}
.pick label{cursor:pointer;white-space:nowrap}
.pick input{accent-color:var(--accent)}
.picker select{font:inherit;background:var(--bg-soft);color:var(--fg);border:1px solid var(--border);border-radius:6px}
.export{margin-left:auto;display:flex;gap:8px}
button,.btn{font:inherit;cursor:pointer;border:1px solid var(--border);background:var(--bg-soft);color:var(--fg);padding:8px 14px;border-radius:var(--r);text-decoration:none;display:inline-block}
.primary{background:var(--accent);border-color:var(--accent);color:var(--bg-inset);font-weight:600}
.shell{display:grid;grid-template-columns:1fr}
.topnav{display:flex;gap:18px;padding:14px var(--pad);border-bottom:1px solid var(--border);align-items:center;font-family:var(--mono)}
.topnav .brand,.sidenav .brand{color:var(--fg);font-weight:700;text-decoration:none;margin-right:auto}
.sidenav{position:sticky;top:48px;align-self:start;padding:var(--pad) 16px;display:flex;flex-direction:column;gap:8px;font-family:var(--mono);border-right:1px solid var(--border);min-height:80vh}
main{min-width:0}
.sec{padding:var(--pad);border-bottom:1px solid var(--border)}
.bar{display:flex;flex-wrap:wrap;gap:6px 16px;align-items:center;font-size:12px;background:var(--bg-inset);border:1px dashed var(--border);border-radius:var(--r);padding:6px 10px;margin-bottom:var(--gap);color:var(--muted)}
.bar b{font-family:var(--mono);color:var(--fg)}
.offnote{display:none;color:var(--muted);font-style:italic}
.lede{font-size:1.15em;color:var(--muted);max-width:62ch}
.grid2{display:grid;grid-template-columns:1.3fr 1fr;gap:var(--gap);align-items:center}
.centre{text-align:center;max-width:760px;margin:0 auto}
pre{background:var(--bg-inset);border:1px solid var(--border);border-radius:var(--r);padding:14px 16px;overflow:auto;font-size:14px}
.c-ok{color:var(--ok)}.c-warn{color:var(--warn)}.c-err{color:var(--err)}.c-cy{color:var(--cyan)}.c-ac{color:var(--accent)}.c-ac2{color:var(--accent-2)}.c-mut{color:var(--muted)}
.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:var(--gap)}
.card{background:var(--bg-soft);border:1px solid var(--border);border-radius:var(--r);padding:18px}
.card h3{font-size:1.05em;color:var(--accent)}
.flow{display:flex;flex-wrap:wrap;gap:12px;align-items:stretch}
.flow .card{flex:1 1 180px}.flow .arrow{align-self:center;color:var(--accent);font-family:var(--mono)}
table{border-collapse:collapse;width:100%}th,td{text-align:left;padding:8px 10px;border-bottom:1px solid var(--border);vertical-align:top}th{color:var(--muted);font-weight:500}
.row{display:flex;flex-wrap:wrap;gap:10px}
details{background:var(--bg-soft);border:1px solid var(--border);border-radius:var(--r);padding:10px 14px;margin:8px 0}summary{cursor:pointer;font-weight:600}
footer .cols{display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:var(--gap)}
.tag{font-family:var(--mono);font-size:12px;color:var(--bg-inset);background:var(--accent-2);padding:2px 8px;border-radius:999px}
.exported{width:100%;font-family:var(--mono);font-size:12px;background:var(--bg-soft);color:var(--fg);border:1px solid var(--border);border-radius:6px;padding:6px}
.visually-hidden{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0)}
@media(max-width:820px){.grid2{grid-template-columns:1fr}.shell{grid-template-columns:1fr!important}.sidenav{display:none!important}}
"""


def offnote_css():
    return "\n".join(f'body:has(#{g}-off:checked) [data-g="{g}"] .offnote{{display:block}}'
                     for g, _, opts in GLOBAL + SECTIONS if any(v == "off" for v, _ in opts))


def section(group, title, options, variants):
    bar = (f'<div class="bar"><b>{html.escape(title)}</b>'
           + radios(group, options, "Layout").replace('class="pick"', 'class="pick inline"')
           + '<span class="offnote">Not included. Pick a layout to bring it back.</span></div>')
    body = "".join(f'<div data-v="{v}">{variants[v]}</div>' for v, _ in options if v in variants)
    return f'<section class="sec" id="{group}" data-g="{group}">{bar}{body}</section>'


def page(script):
    palettes = json.loads((HERE / "palettes.json").read_text(encoding="utf-8"))
    check_palettes(palettes)
    term = ('<pre><span class="c-mut">$</span> veilvoice anonymise <span class="c-ac">interview.m4a</span> '
            '<span class="c-cy">-o</span> clean.wav\n'
            '<span class="c-ok">done</span>  voiceprint destroyed, words unchanged\n'
            '<span class="c-mut">        offline, on this machine, nothing sent anywhere</span></pre>')
    cta = '<p class="row"><a class="btn primary" href="#download">Download</a><a class="btn" href="#verify">Verify a download</a><a class="btn" href="https://github.com/tilas01/veilvoice">Source</a></p>'
    lede = ('<p class="lede">VeilVoice destroys the biometric voiceprint in a recording: pitch, formants, '
            'timbre, micro-timing and the melody of an accent. Neither software nor a person can trace it '
            'back to the speaker, and the words stay clean enough to transcribe. It runs fully offline on '
            'your own machine, and I write it in Rust with no unsafe code.</p>')
    h1 = '<h1>Keep the words.<br>Lose the voiceprint.</h1>'
    hero = section("hero", "Opening", SECTIONS[0][2], {
        "split": f'<div class="grid2"><div><span class="tag">GPL-3.0-or-later</span>{h1}{lede}{cta}</div><div>{term}</div></div>',
        "centred": f'<div class="centre">{h1}{lede}{cta}</div>',
        "terminal": f'<div class="grid2"><div>{term}</div><div>{h1}{lede}{cta}</div></div>',
    })
    how = section("how", "What happens to a recording", SECTIONS[1][2], {
        "flow": '<h2>What happens to your recording</h2><div class="flow">'
                '<div class="card"><h3>interview.wav</h3><p>Your voiceprint is present. The words are yours.</p></div><span class="arrow">&rarr;</span>'
                '<div class="card"><h3>VeilVoice</h3><p>Phase is discarded and the voice is normalised and modulated, on your machine, offline.</p></div><span class="arrow">&rarr;</span>'
                '<div class="card"><h3>interview-veiled.wav</h3><p>The voiceprint is destroyed. The same words, in a voice that is not yours.</p></div></div>',
        "steps": '<h2>What happens to your recording</h2><ol><li>You give VeilVoice a recording.</li><li>On your own machine, with no network, it throws away what identifies the voice.</li><li>You get the same words back in a voice that cannot be traced to you.</li></ol>',
    })
    feats = [("Fully offline", "There is no network code in the dependency graph, and CI fails the build if an HTTP client appears."),
             ("No unsafe code", "Every crate forbids unsafe Rust, and CI checks that it stays that way."),
             ("Reproducible", "Every binary is built twice in separate directories and checked byte for byte before it ships."),
             ("Signed", "Each release has a SHA-256 for every file and an OpenPGP signature over the list.")]
    features = section("features", "What it does", SECTIONS[2][2], {
        "cards": '<h2>What it actually does</h2><div class="cards">' + "".join(f'<div class="card"><h3>{t}</h3><p>{d}</p></div>' for t, d in feats) + '</div>',
        "list": '<h2>What it actually does</h2><ul>' + "".join(f'<li><strong>{t}:</strong> {d}</li>' for t, d in feats) + '</ul>',
    })
    demo = section("demo", "Terminal demo", SECTIONS[3][2], {"on": '<h2>What it looks like</h2>' + term})
    plats = [("Windows", "x86_64, aarch64"), ("macOS", "Apple silicon, Intel"), ("Linux", "x86_64, aarch64, AppImage"), ("BSD", "FreeBSD, OpenBSD")]
    download = section("download", "Download", SECTIONS[4][2], {
        "buttons": '<h2>Download</h2><p>The latest release and every file in it are on the releases page. Always verify before you run it.</p><p class="row">' + "".join(f'<a class="btn" href="https://github.com/tilas01/veilvoice/releases/latest">{p}</a>' for p, _ in plats) + '</p>',
        "table": '<h2>Download</h2><table><tr><th>System</th><th>Builds</th><th></th></tr>' + "".join(f'<tr><td>{p}</td><td class="mono">{b}</td><td><a href="https://github.com/tilas01/veilvoice/releases/latest">Latest release</a></td></tr>' for p, b in plats) + '</table>',
    })
    cmds = '<pre>gpg --import veilvoice-signing-key.asc\ngpg --verify SHA256SUMS.asc SHA256SUMS\nsha256sum -c SHA256SUMS --ignore-missing</pre>'
    verify = section("verify", "Verify a download", SECTIONS[5][2], {
        "full": '<h2>Verify a download</h2><p>A hash proves the file matches a list. The signature proves the list came from me. Browsers cannot check OpenPGP, so this part runs on your own machine:</p>' + cmds,
        "short": '<h2>Verify a download</h2>' + cmds,
    })
    mech = [("Phase discard", "Every frame's measured phase is thrown away and a synthetic one generated, so the exact waveform and the speaker's micro-timing are never stored."),
            ("Many-to-one normalisation", "Pitch register, vocal-tract length and spectral tilt collapse onto one canonical value, so a whole population maps to the same output."),
            ("CSPRNG modulation", "What remains is changed by a cryptographically secure random stream that is never kept.")]
    security = section("security", "Why it cannot be undone", SECTIONS[6][2], {
        "table": '<h2>Why it cannot be undone</h2><table><tr><th>Mechanism</th><th>What it destroys</th></tr>' + "".join(f'<tr><td>{a}</td><td>{b}</td></tr>' for a, b in mech) + '</table>',
        "cards": '<h2>Why it cannot be undone</h2><div class="cards">' + "".join(f'<div class="card"><h3>{a}</h3><p>{b}</p></div>' for a, b in mech) + '</div>',
    })
    roadmap = section("roadmap", "Roadmap teaser", SECTIONS[7][2], {"on": '<h2>What is coming</h2><p>Every item on my roadmap is one feature: written, tested, documented and merged. <a href="https://veilvoice.dev/roadmap.html">Read the roadmap</a>.</p>'})
    qa = [("Does anything leave my machine?", "No. VeilVoice has no network code at all."), ("Can the original voice be recovered?", "No. Three separate steps each lose information for good."), ("Is the speech still usable?", "Yes. The words stay clean enough to transcribe.")]
    faq = section("faq", "Questions", SECTIONS[8][2], {
        "open": '<h2>Questions</h2>' + "".join(f'<details open><summary>{q}</summary><p>{a}</p></details>' for q, a in qa),
        "folded": '<h2>Questions</h2>' + "".join(f'<details><summary>{q}</summary><p>{a}</p></details>' for q, a in qa),
    })
    footer = section("footer", "Footer", SECTIONS[9][2], {
        "full": '<footer class="cols"><div><strong class="mono">VeilVoice</strong><p class="c-mut">Irreversible voice de-identification. GPL-3.0-or-later.</p></div><div><a href="https://github.com/tilas01/veilvoice">Program</a><br><a href="https://github.com/tilas01/veilvoice-website">Website source</a><br><a href="https://github.com/tilas01/veilvoice-integrity-protection-service">VeilVoice IPS</a></div><div><a href="https://veilvoice.dev/faq.html">FAQ</a><br><a href="https://veilvoice.dev/wiki.html">Wiki</a><br><a href="https://veilvoice.dev/releases.html">Releases</a></div></footer>',
        "slim": '<footer class="c-mut">VeilVoice, GPL-3.0-or-later. <a href="https://github.com/tilas01/veilvoice">Source</a></footer>',
    })
    links = '<a class="brand" href="#hero">VeilVoice</a><a href="#features">What it does</a><a href="#download">Download</a><a href="#verify">Verify</a><a href="#faq">Questions</a>'
    pal_opts = "".join(f'<label><input type="radio" form="picks" name="palette" value="{k}" id="palette-{k}"{" checked" if i == 0 else ""}> {html.escape(p["name"])}</label>'
                       for i, (k, p) in enumerate(palettes.items()))
    picker = ('<form id="picks" class="picker" method="get" action="">'
              '<strong>Redesign draft</strong>'
              f'<fieldset class="pick"><legend>Palette</legend>{pal_opts}</fieldset>'
              + "".join(radios(g, o, l) for g, l, o in GLOBAL)
              + '<span class="export"><button type="submit" class="primary" id="export">Export selections</button></span>'
              + ('<noscript><span class="c-mut">Without JavaScript, Export puts my picks in the address bar to copy.</span></noscript>' if script else
                 '<span class="c-mut">Export puts my picks in the address bar to copy.</span>')
              + '</form>')
    nav_block = f'<div data-g="nav"><nav class="topnav" aria-label="Main">{links}</nav></div>'
    side = f'<nav class="sidenav" aria-label="Main">{links}</nav>'
    css = BASE_CSS + palette_css(palettes) + "\n" + choice_css() + "\n" + offnote_css()
    js = ""
    if script:
        js = """<script>
document.getElementById('picks').addEventListener('submit', async (event) => {
  event.preventDefault();
  const picks = {};
  for (const input of document.querySelectorAll('input[type=radio][form=picks]:checked')) {
    picks[input.name] = input.value;
  }
  const text = JSON.stringify(picks, null, 2);
  const button = document.getElementById('export');
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = 'Copied';
  } catch (_) {
    const box = document.createElement('textarea');
    box.className = 'exported';
    box.value = text;
    button.after(box);
    box.select();
    button.textContent = 'Copy from the box';
  }
  setTimeout(() => { button.textContent = 'Export selections'; }, 2500);
});
</script>"""
    return f"""<!doctype html>
<html lang="en-GB">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex">
<title>VeilVoice website redesign draft</title>
<style>{css}</style>
</head>
<body>
{picker}
<div class="shell">{side}<main>{nav_block}{hero}{how}{features}{demo}{download}{verify}{security}{roadmap}{faq}{footer}</main></div>
{js}
</body>
</html>
"""


def main():
    (HERE / "index.html").write_text(page(script=True), encoding="utf-8")
    (HERE / "nojs.html").write_text(page(script=False), encoding="utf-8")


if __name__ == "__main__":
    main()

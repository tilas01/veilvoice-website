// SPDX-License-Identifier: GPL-3.0-or-later
//
// Sends the reader on from a short address, such as /homepage or
// /integrity-protection-service, to the page it stands for.
//
// The page's refresh tag already does this with scripts off, but a refresh
// cannot carry the query string or the #fragment, so a link to one heading
// would land at the top of the page. This keeps both. location.replace leaves
// the short address out of the back button's history, so going back does not
// bounce the reader forward again. tools/site/aliases.py writes the pages.
//
// In plain words
//
// Some addresses on this site are shortcuts, like veilvoice.dev/homepage or
// veilvoice.dev/veilvoice-website. This sends you straight on to the page the
// shortcut stands for, and if the link pointed at one part of a page, you
// land on that part.

(function () {
  "use strict";
  var self = document.currentScript;
  var to = self && self.getAttribute("data-to");
  if (!to) return;
  var target = new URL(to, location.href);
  target.search = location.search;
  target.hash = location.hash;
  location.replace(target.href);
})();

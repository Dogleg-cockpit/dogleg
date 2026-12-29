// Plain ES5 for iOS 9 Safari. Loaded first by both pages.
//
// Which version of Dogleg this browser shows: the full one at / or the light
// one at /ipad.html. It asks what the browser can do and never what device it
// is, since an iPad can call itself a Mac. The player's own choice is kept in
// this browser and goes first, unless the browser cannot draw the full version.
(function () {
  "use strict";
  var KEY = "dd.version";
  // The newest things the full version's styles and scripts rely on.
  function able() {
    try {
      return (
        "noModule" in document.createElement("script") &&
        CSS.supports("container-type", "inline-size") &&
        CSS.supports("selector(:has(a))")
      );
    } catch (e) {
      return false;
    }
  }
  function chosen() {
    try {
      return localStorage.getItem(KEY);
    } catch (e) {
      return null;
    }
  }
  // What a page or a control needs of the build. The server says in /build.js
  // which parts it has; a build that does not say has them all.
  var NEEDS = {
    atlas: ["tables"],
    planner: ["tables"],
    blueprints: ["tables"],
    handins: ["tables"],
    crafting: ["tables"],
    outfit: ["tables"],
    load: ["tables"],
    rocks: ["tables"],
    parts: ["tables"],
    fits: ["tables"],
    scan: ["screen"],
    reader: ["screen", "tables"],
    models: ["archive"],
    // The game's own key list, beside the player's changes.
    defaults: ["archive"],
    keys: ["keys"],
  };
  function offers(name) {
    var parts = window.DoglegBuild || {},
      needs = NEEDS[name] || [];
    // A guest's display has the cockpit. The server refuses it the rest.
    if (window.DoglegGuest) return name === "cockpit";
    for (var i = 0; i < needs.length; i++)
      if (parts[needs[i]] === false) return false;
    return true;
  }
  // The tray's QR code opens #pair=12345678. The part after # never leaves the
  // browser by itself. It is taken out of the address and the history at once.
  var code = (/^#pair=(\d{8})$/.exec(location.hash) || [])[1] || "";
  // The build this page is of. The server writes it into the start page.
  // Without it, it is the build of the first frame, as it was before.
  var MARK = /<meta name="dd-ui" content="(\d+)"/,
    own = document.querySelector('meta[name="dd-ui"]'),
    asking = false;
  own = (own && Number(own.getAttribute("content"))) || 0;
  function stale(ui) {
    if (!own) own = ui;
    return !!ui && ui !== own;
  }
  // One load for each step from a build to the next, kept for this tab: a
  // page that cannot get the new files must not load itself over and over.
  function tried(step) {
    try {
      if (sessionStorage.getItem("dd.ui") === step) return true;
    } catch (e) {}
    return window.name === "dd.ui=" + step;
  }
  function note(step) {
    try {
      sessionStorage.setItem("dd.ui", step);
    } catch (e) {
      window.name = "dd.ui=" + step;
    }
  }
  // Loads the page anew for the build `ui` that a frame named. It asks the
  // server for the start page first: a server that is away, or one that still
  // sends this build, leaves the page as it is, to ask again later. `before`
  // runs last and can still say no with false.
  function renew(ui, before) {
    var step = own + ">" + ui,
      x;
    if (asking || !stale(ui) || tried(step)) return;
    asking = true;
    x = new XMLHttpRequest();
    x.open("GET", location.pathname, true);
    x.timeout = 4000;
    x.onerror = x.ontimeout = function () {
      asking = false;
    };
    x.onload = function () {
      asking = false;
      if (x.status !== 200) return;
      if (Number((MARK.exec(x.responseText) || [])[1] || 0) === own) return;
      if (before && before() === false) return;
      note(step);
      location.reload();
    };
    x.send(null);
  }
  window.DoglegVersion = {
    // The pairing code this page was opened with, or nothing.
    code: code,
    // The public copy has a page about itself, with its contact address and
    // license. scripts/release.mjs turns this on.
    about: true,
    able: able,
    // Whether this build has the page or control of that name.
    offers: offers,
    // Whether a frame's `ui` names another build than this page's.
    stale: stale,
    // Loads the page anew for that build, once the server has it.
    renew: renew,
    // which: "full" or "light". Remembers it and goes there.
    pick: function (which) {
      try {
        localStorage.setItem(KEY, which);
      } catch (e) {}
      location.href = which === "full" ? "/" : "/ipad.html";
    },
  };
  if (
    !/\/ipad\.html$/.test(location.pathname) &&
    (!able() || chosen() === "light")
  )
    location.replace("/ipad.html" + location.hash);
  else if (code) {
    try {
      history.replaceState(null, "", location.pathname + location.search);
    } catch (e) {}
  }
})();

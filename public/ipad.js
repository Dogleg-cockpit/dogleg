// Plain ES5 for iOS 9 Safari. Poll a coalesced snapshot to bound work on older tablets.
(function () {
  "use strict";
  var dash = "—",
    timer,
    failures = 0;
  function el(id) {
    return document.getElementById(id);
  }
  function put(id, value) {
    var v = value == null || value === "" ? dash : String(value);
    if (el(id).textContent !== v) el(id).textContent = v;
  }
  // Text that may be empty, written only when it changed.
  function say(id, text) {
    if (el(id).textContent !== text) el(id).textContent = text;
  }
  function show(id, visible) {
    if (visible) el(id).removeAttribute("hidden");
    else el(id).setAttribute("hidden", "hidden");
  }
  function num(n, unit, places) {
    return typeof n === "number" ? n.toFixed(places || 0) + (unit || "") : dash;
  }
  function pct(n) {
    return typeof n === "number" ? num(n * 100, "%") : dash;
  }
  // Minutes and seconds to arrival, with hours for the long hauls.
  function clock(s) {
    if (typeof s !== "number" || s < 0) return dash;
    var n = Math.round(s),
      h = Math.floor(n / 3600),
      m = Math.floor((n % 3600) / 60),
      sec = n % 60;
    return (
      (h ? h + ":" + (m < 10 ? "0" : "") : "") +
      m +
      ":" +
      (sec < 10 ? "0" : "") +
      sec
    );
  }
  // The units the ship's own HUD uses: m, km, Mm and Gm.
  function far(m) {
    if (typeof m !== "number" || m < 0) return dash;
    if (m < 1e3) return m.toFixed(0) + " m";
    if (m < 1e6) return (m / 1e3).toFixed(1) + " km";
    if (m < 1e9) return (m / 1e6).toFixed(1) + " Mm";
    return (m / 1e9).toFixed(2) + " Gm";
  }
  function grouped(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  function state(n) {
    return n == null ? dash : n ? "On" : "Off";
  }
  function deploy(n) {
    return ["", "Retracted", "Deploying", "Deployed", "Retracting"][n] || dash;
  }
  // How a system tile is lit: on, off, or moving between the two.
  function lit(text) {
    return (
      {
        On: " on",
        Deployed: " on",
        Deploying: " moving",
        Retracting: " moving",
      }[text] || ""
    );
  }
  function css(node, name) {
    if (node.className !== name) node.className = name;
  }
  // The level under a vital sign, amber and red as it runs low.
  function level(id, n) {
    var bar = el(id),
      known = typeof n === "number",
      width = known ? Math.round(Math.min(1, Math.max(0, n)) * 100) + "%" : "0";
    if (bar.style.width !== width) bar.style.width = width;
    css(bar, known && n < 0.3 ? "bad" : known && n < 0.6 ? "warn" : "");
  }
  function tile(parent, id, label, kind) {
    var node = document.createElement("span"),
      b = document.createElement("b");
    node.className = kind;
    node.appendChild(document.createTextNode(label));
    b.id = id;
    node.appendChild(b);
    el(parent).appendChild(node);
  }
  var labels = ["Gear", "VTOL", "Lights", "Coupled", "G-safe", "Landed"],
    i;
  for (i = 0; i < labels.length; i++)
    tile("systems", "s" + i, labels[i], "tile");
  var lastCount = -1,
    shieldsDown = false;
  // The build a frame named when it is not this page's own: see `renew`.
  var newer = 0;
  var designer = /^\?edit=(1|laptop)(&|$)/.test(location.search),
    laptop = /^\?edit=laptop(&|$)/.test(location.search),
    alerts = window.AlertStrip(el("warnings"), function () {
      renderDeck.cancelPress();
    });
  if (designer) {
    document.title = "Dogleg · iPad layout editor";
    if (laptop) {
      document.title = "Dogleg · Laptop buttons";
      document.querySelector("#workspace h1").textContent =
        "Laptop button editor";
    }
    document.body.className = "designer";
    show("workspace", true);

    el("device").value = "Gaming PC";
    put("source", "EDITOR");
    put("status", "Gameplay disabled");
  }
  // The flight log: the same rules as on the laptop, from /callouts.js.
  var flightLog = window.DoglegCallouts(12),
    ticker = null,
    jumpStart = 0;
  // After the switch is turned on: did the iPad really play the first line?
  // The small print is what to read out when it did not.
  var noteTimer;
  function soundNote(played, detail) {
    var box = el("sound-note"),
      row;
    box.textContent = "";
    box.className = played ? "" : "bad";
    box.style.top =
      document.querySelector(".title").getBoundingClientRect().bottom +
      window.pageYOffset +
      "px";
    row = piece(box, "div", "check-head", "");
    piece(row, "b", "", played ? "Sound on" : "The iPad did not play a sound");
    piece(row, "small", "", "Tap to close");
    piece(
      box,
      "p",
      "",
      played
        ? "The iPad just played \u201cSound on\u201d. Heard nothing? Turn its volume up and check for headphones or Bluetooth."
        : "Safari did not start the sound. Turn the speaker button off and on again."
    );
    piece(box, "small", "", detail);
    show("sound-note", true);
    clearTimeout(noteTimer);
    noteTimer = setTimeout(
      function () {
        show("sound-note", false);
      },
      played ? 12000 : 60000
    );
    box.onclick = function () {
      show("sound-note", false);
    };
  }
  // The flight log out loud, switched on and off on this device alone.
  var sound = designer
    ? null
    : window.DoglegSound.create(function (state) {
        var button = el("sound");
        button.setAttribute(
          "aria-label",
          { off: "Sound off", on: "Sound on", wait: "Tap for sound" }[state]
        );
        // Words only when a tap is needed. The rest of the row needs the room.
        button.lastElementChild.textContent =
          state === "wait" ? "Tap for sound" : "";
        css(button, state);
        button.setAttribute("aria-pressed", String(state !== "off"));
        show("sound", true);
        if (state === "off") show("sound-note", false);
      }, soundNote);
  if (sound) el("sound").onclick = sound.toggle;
  // The count to leave quantum travel cuts in on any other line.
  var exitCall = designer
    ? null
    : window.DoglegExit(function (line) {
        if (sound) sound.hear([{ say: line, tone: "danger" }]);
      });
  function drawLog() {
    var box = el("log"),
      k,
      row,
      time,
      text;
    box.textContent = "";
    for (k = 0; k < flightLog.log.length && k < 4; k++) {
      row = document.createElement("div");
      row.className = "entry " + flightLog.log[k].tone;
      time = document.createElement("small");
      time.textContent = flightLog.time(flightLog.log[k]);
      text = document.createElement("span");
      text.textContent = flightLog.log[k].text;
      row.appendChild(time);
      row.appendChild(text);
      box.appendChild(row);
    }
  }
  // Red for a missile, an impact or a failing hull, amber for low shields
  // or something close. Drawn at the edge of the screen.
  function threat(d, foot) {
    var w = d.warnings || {},
      on = function (n) {
        return n >= 3 && n <= 6;
      };
    if (foot)
      return typeof d.vitalHealth === "number" && d.vitalHealth < 0.3
        ? "red"
        : typeof d.oxygen === "number" && d.oxygen < 0.8
          ? "amber"
          : "";
    if (on(w.missile) || on(w.hit)) return "red";
    if (typeof d.health === "number" && d.health < 0.3) return "red";
    if (
      typeof d.shield === "number" &&
      d.shield < 0.25 &&
      !(d.quiet && d.quiet.shield)
    )
      return "amber";
    return on(w.proximity) ? "amber" : "";
  }
  var renderDeck = window.DoglegDeck(el("deck"), !laptop, designer),
    instruments = false,
    combined = true,
    walking = false;
  try {
    combined = localStorage.getItem("dd.combined") !== "off";
  } catch (ignore) {}
  // A long ship name gets smaller until it fits beside the buttons, to a
  // floor. Past the floor it is cut short, as before. `again` starts over
  // from the full size, after the room changed.
  var fitted = "",
    fitTurn = 0,
    fitFull = 0;
  function fitShip(again) {
    var h = el("ship"),
      same = h.textContent === fitted;
    // A button that comes or goes takes room too, so it looks now and then
    // without being asked. That look only ever makes the name smaller.
    if (!again && same && ++fitTurn % 8) return;
    if (again || !same) {
      h.style.fontSize = "";
      fitFull = 0;
    }
    fitted = h.textContent;
    if (!h.clientWidth || h.scrollWidth <= h.clientWidth) return;
    var now = parseFloat(window.getComputedStyle(h).fontSize);
    if (!fitFull) fitFull = now;
    var least = fitFull * 0.68,
      next = Math.floor((now * h.clientWidth * 10) / h.scrollWidth) / 10;
    h.style.fontSize = Math.max(least, next) + "px";
    // The space between letters does not shrink with them.
    for (var i = 0; i < 12 && next > least; i++) {
      if (h.scrollWidth <= h.clientWidth) break;
      next -= 0.4;
      h.style.fontSize = Math.max(least, next) + "px";
    }
  }
  function layout() {
    var compact =
      combined && !instruments && !laptop && window.innerWidth >= 760;
    document.body.classList.toggle("mixed", compact);
    show("density", !instruments && window.innerWidth >= 760);
    put("density", combined ? "Larger keys" : "Combined");
    el("density").setAttribute("aria-pressed", String(!combined));
    show("instruments", !designer && (instruments || (compact && !walking)));
    show("vitals", !designer && compact && walking);
    show("surroundings", !designer && compact && walking);
    show("deck", !instruments);
    put("switch-view", instruments ? "Controls" : "Instruments");
    renderDeck.reflow();
    fitShip(true);
  }
  // The page's own letters arrive a moment after the page and are wider than
  // the ones the browser starts with, so the name is measured again then,
  // instead of standing cut off until the next look.
  function refit() {
    fitShip(true);
  }
  window.addEventListener("load", refit);
  [300, 900, 2000, 4000].forEach(function (ms) {
    setTimeout(refit, ms);
  });
  if (document.fonts && document.fonts.ready && document.fonts.ready.then)
    document.fonts.ready.then(refit);
  el("density").onclick = function () {
    combined = !combined;
    try {
      localStorage.setItem("dd.combined", combined ? "on" : "off");
    } catch (ignore) {}
    layout();
  };
  window.addEventListener("resize", layout);
  layout();
  el("brief-toggle").onclick = function () {
    // With a tool open over it, the first tap goes back to the mission.
    var covered = !!closeTool && !el("brief").hasAttribute("hidden");
    openTool("");
    if (covered) return;
    var open = el("brief").hasAttribute("hidden");
    show("brief", open);
    contracts();
    this.setAttribute("aria-expanded", String(open));
    closeKey();
  };
  // Close stands in the header's right corner whenever a page, the mission
  // or the list of pages is open, so that it is in the same place for all of
  // them. It closes what is on top: the list, then the page, then the
  // mission, which stays as it was under a page.
  var listed = false;
  function closeKey() {
    var open = listed || !!tool || !el("brief").hasAttribute("hidden");
    show("close-page", open);
    // With the list of pages up, the header stands over the shade behind it
    // and a tap anywhere on it takes the list down, as one on the shade does.
    css(
      document.querySelector("header"),
      listed ? "closing listing" : open ? "closing" : ""
    );
  }
  document.querySelector("header").onclick = function (e) {
    if (listed && (e.target || e.srcElement) === this) menu.close();
  };
  el("close-page").onclick = function () {
    if (listed) {
      menu.close();
      return;
    }
    if (tool) {
      openTool("");
      return;
    }
    show("brief", false);
    el("brief-toggle").setAttribute("aria-expanded", "false");
    closeKey();
  };
  // Built when opened and taken down when closed, so it costs nothing in flight.
  var closeTool = null,
    tool = "";
  function inRuns(name) {
    return ["runs", "career", "atlas", "ships", "planner"].indexOf(name) >= 0;
  }
  function inPrices(name) {
    return ["prices", "shops", "outfit", "load"].indexOf(name) >= 0;
  }
  // In quantum travel one button switches between the cockpit and the star
  // map. It stays while the map is open, so there is always a way back.
  var traveling = false;
  function mapKey() {
    var open = tool === "atlas",
      shown = !designer && (traveling || open) && DoglegVersion.offers("atlas");
    show("map-toggle", shown);
    put("map-toggle", open ? "Cockpit" : "Star map");
    // The row is full, so the key size gives up its place meanwhile.
    css(el("density"), shown ? "spare" : "");
  }
  function openTool(name) {
    if (closeTool) closeTool();
    closeTool = null;
    if (tool) show(tool, false);
    tool = name;
    if (name) {
      // The way out is in the header, so the header comes into view.
      if (window.pageYOffset) window.scrollTo(0, 0);
      var top = document.querySelector(".title").getBoundingClientRect().bottom,
        box = el(name);
      box.style.top = top + window.pageYOffset + "px";
      box.style.height = window.innerHeight - top - 26 + "px";
      show(name, true);
      closeTool =
        name === "mining"
          ? window.DoglegMining.build(box)
          : (name === "inventory"
              ? window.DoglegInventory
              : name === "prices"
                ? window.DoglegPrices
                : name === "shops"
                  ? window.DoglegShops
                  : name === "outfit"
                    ? window.DoglegOutfit
                    : name === "load"
                      ? window.DoglegLoad
                      : name === "crafting"
                        ? window.DoglegCrafting
                        : name === "handins"
                          ? window.DoglegHandins
                          : name === "runs"
                            ? window.DoglegRuns
                            : name === "career"
                              ? window.DoglegCareer
                              : name === "ships"
                                ? window.DoglegShips
                                : name === "planner"
                                  ? window.DoglegPlanner
                                  : name === "earnings"
                                    ? window.DoglegEarnings
                                    : name === "atlas"
                                      ? window.DoglegAtlas
                                      : window.DoglegBlueprints
            ).build(box, function () {
              openTool("");
            });
    }
    renderDeck.cancelPress();
    mapKey();
    el("mining-toggle").setAttribute(
      "aria-expanded",
      String(name === "mining")
    );
    el("blueprints-toggle").setAttribute(
      "aria-expanded",
      String(name === "blueprints")
    );
    el("inventory-toggle").setAttribute(
      "aria-expanded",
      String(name === "inventory")
    );
    el("crafting-toggle").setAttribute(
      "aria-expanded",
      String(name === "crafting")
    );
    el("handins-toggle").setAttribute(
      "aria-expanded",
      String(name === "handins")
    );
    el("prices-toggle").setAttribute("aria-expanded", String(inPrices(name)));
    // Career, the star map, the Hangar and the plan open from Mission runs, so that button stays lit.
    el("runs-toggle").setAttribute("aria-expanded", String(inRuns(name)));
    closeKey();
  }
  // A build without the tables has no blueprints, crafting or hand-ins, and a
  // guest's display has none of these pages.
  [
    "brief",
    "mining",
    "blueprints",
    "inventory",
    "crafting",
    "handins",
    "runs",
    "prices",
  ].forEach(function (name) {
    if (!DoglegVersion.offers(name)) show(name + "-toggle", false);
  });
  // The balance, which also opens the list of pages.
  if (!DoglegVersion.offers("earnings"))
    document.querySelector(".wallet").style.display = "none";
  window.DoglegShips.open = function () {
    openTool("ships");
  };
  // Opens from Prices, since the top row has no room for another button.
  window.DoglegShops.open = function () {
    openTool("shops");
  };
  if (DoglegVersion.offers("outfit"))
    window.DoglegOutfit.open = function () {
      openTool("outfit");
    };
  if (DoglegVersion.offers("load"))
    window.DoglegLoad.open = function () {
      openTool("load");
    };
  window.DoglegCareer.open = function () {
    openTool("career");
  };
  // The star map opens from Career.
  if (DoglegVersion.offers("atlas"))
    window.DoglegAtlas.open = function () {
      openTool("atlas");
    };
  window.DoglegPlanner.go = openTool;
  el("map-toggle").onclick = function () {
    openTool(tool === "atlas" ? "" : "atlas");
  };
  var menu = window.DoglegMenu(
    el("menu"),
    el("menu-back"),
    function (name) {
      var brief = name === "brief";
      openTool(brief ? "" : name);
      if (name && !brief) return;
      show("brief", brief);
      if (brief) contracts();
      el("brief-toggle").setAttribute("aria-expanded", String(brief));
      closeKey();
    },
    function (open) {
      listed = open;
      closeKey();
    }
  );
  // A new build is loaded by the page itself, and never under a finger. In the
  // cockpit that is a few seconds after the last touch. With a page, the
  // mission, a question or the list of pages open, or a field being typed
  // in, it waits until that is closed, or for ten minutes without a touch,
  // and then the page or the mission opens again. Where something was typed,
  // it waits for the close however long that takes. A key edit is never lost.
  var touched = Date.now(),
    typed = null;
  function where() {
    return tool || (el("brief").hasAttribute("hidden") ? "" : "brief");
  }
  function touch(e) {
    touched = Date.now();
    if (e.type === "input") typed = where();
  }
  [
    "touchstart",
    "touchmove",
    "touchend",
    "mousedown",
    "keydown",
    "input",
    "scroll",
  ].forEach(function (name) {
    document.addEventListener(name, touch, true);
  });
  function renew() {
    if (!newer || designer || renderDeck.editing()) return;
    var at = document.activeElement,
      place = where(),
      open =
        !!place ||
        listed ||
        !el("asked").hasAttribute("hidden") ||
        (!!at && /^(INPUT|TEXTAREA)$/.test(at.tagName)),
      was = touched;
    if (open && typed === place) return;
    if (Date.now() - touched < (open ? 600000 : 4000)) return;
    DoglegVersion.renew(newer, function () {
      // Touched while the gaming PC was asked: later, then.
      if (touched !== was || where() !== place || renderDeck.editing())
        return false;
      try {
        sessionStorage.setItem("dd.open", place);
      } catch (e) {}
      renderDeck.cancelPress();
    });
  }
  setInterval(renew, 1000);
  // What was open when the page loaded itself anew comes back with the first
  // frame.
  var again = "";
  try {
    again = sessionStorage.getItem("dd.open") || "";
    sessionStorage.removeItem("dd.open");
  } catch (e) {}
  function comeBack() {
    var name = again;
    again = "";
    if (!name || designer) return;
    if (name === "brief") {
      if (el("brief").hasAttribute("hidden")) el("brief-toggle").click();
    } else if (/^[a-z]+$/.test(name) && el(name) && DoglegVersion.offers(name))
      openTool(name);
  }
  el("mining-toggle").onclick = function () {
    openTool(tool === "mining" ? "" : "mining");
  };
  el("blueprints-toggle").onclick = function () {
    openTool(tool === "blueprints" ? "" : "blueprints");
  };
  el("inventory-toggle").onclick = function () {
    openTool(tool === "inventory" ? "" : "inventory");
  };
  el("crafting-toggle").onclick = function () {
    openTool(tool === "crafting" ? "" : "crafting");
  };
  el("handins-toggle").onclick = function () {
    openTool(tool === "handins" ? "" : "handins");
  };
  el("prices-toggle").onclick = function () {
    openTool(inPrices(tool) ? "" : "prices");
  };
  el("runs-toggle").onclick = function () {
    openTool(inRuns(tool) ? "" : "runs");
  };
  el("switch-view").onclick = function () {
    instruments = !instruments;
    layout();
    renderDeck({ status: "View changed" });
  };
  // The check on taking the seat. The gaming PC decides when it goes, and a
  // tap puts it away sooner.
  var asked = null,
    checked = 0,
    checkText = "";
  // Puts a card under the row of buttons. Measuring the page costs the old
  // iPad a layout, so it is done only for a card that shows, and nothing is
  // written that is there already.
  function under(box) {
    var top =
      document.querySelector(".title").getBoundingClientRect().bottom +
      window.pageYOffset +
      "px";
    if (box.style.top !== top) box.style.top = top;
  }
  function preflight(card) {
    var box = el("preflight"),
      open = !!card && card.id !== checked && !tool,
      text = open ? JSON.stringify(card) : "",
      row,
      cell,
      n;
    show("preflight", open);
    // Below the buttons. The first frame comes before the page is laid out.
    if (open) under(box);
    if (!open || text === checkText) {
      checkText = text;
      return;
    }
    checkText = text;
    box.className = card.issues ? "issues" : "";
    box.textContent = "";
    row = piece(box, "div", "check-head", "");
    piece(row, "b", "", "Pre-flight · " + card.ship);
    var unknown = false;
    for (n = 0; n < card.items.length; n++)
      if (card.items[n].tone === "unknown") unknown = true;
    piece(
      row,
      "em",
      "",
      card.issues
        ? card.issues + " to check"
        : unknown
          ? "Nothing found"
          : "Ready"
    );
    piece(row, "small", "", "Tap to close");
    row = piece(box, "div", "check-items", "");
    for (n = 0; n < card.items.length; n++) {
      cell = piece(row, "span", card.items[n].tone, "");
      piece(cell, "small", "", card.items[n].name);
      piece(cell, "strong", "", card.items[n].value);
      if (card.items[n].note) piece(cell, "i", "", card.items[n].note);
    }
    box.onclick = function () {
      checked = card.id;
      show("preflight", false);
    };
  }
  // A death, or the gaming PC short of memory. A tap closes each one, and a
  // memory warning comes back once when it turns urgent.
  var closedDeath = 0,
    closedMemory = 0,
    closedGear = "",
    noticeText = "";
  // A reload must not bring back a closed one.
  try {
    closedDeath = Number(sessionStorage.getItem("dd.death")) || 0;
    closedGear = sessionStorage.getItem("dd.gear") || "";
  } catch (e) {}
  function gb(mb) {
    return (mb / 1024).toFixed(1) + " GB";
  }
  function notice(f) {
    var box = el("notice"),
      m = f.memory,
      death = f.death,
      gear = f.gear,
      row;
    if (!m) closedMemory = 0;
    if (death && death.id === closedDeath) death = null;
    if (m && m.level <= closedMemory) m = null;
    if (gear && gear.id === closedGear) gear = null;
    var title = "",
      text = "",
      small = "";
    if (death) {
      title = death.title;
      text = death.detail;
      small =
        (death.place ? death.place + " \u00b7 " : "") + (death.basis || "");
    } else if (gear) {
      title = gear.title;
      text = gear.text;
      small = gear.note;
    } else if (m) {
      title =
        m.level > 1
          ? "The PC is almost out of memory"
          : "Memory is running low";
      text =
        gb(m.free) +
        " free of " +
        gb(m.total) +
        (typeof m.game === "number"
          ? " \u00b7 the game holds " + gb(m.game)
          : "");
      small = "Restart the game at the next safe place.";
    }
    show("notice", !!title);
    if (title) under(box);
    if (title + text + small === noticeText) return;
    noticeText = title + text + small;
    box.className = death || (!gear && m && m.level > 1) ? "bad" : "";
    box.textContent = "";
    row = piece(box, "div", "check-head", "");
    piece(row, "b", "", title);
    piece(row, "small", "", "Tap to close");
    piece(box, "p", "", text);
    if (small) piece(box, "small", "", small);
    box.onclick = function () {
      if (death) {
        closedDeath = death.id;
        try {
          sessionStorage.setItem("dd.death", String(death.id));
        } catch (e) {}
      } else if (gear) {
        closedGear = gear.id;
        try {
          sessionStorage.setItem("dd.gear", gear.id);
        } catch (e) {}
      } else if (m) closedMemory = m.level;
      show("notice", false);
    };
  }
  // Fuel as time and distance, short enough to sit beside its level.
  function lasting(s) {
    var m = Math.round(s / 60);
    return m < 60 ? m + " min" : Math.floor(m / 60) + " h";
  }
  function fuelLeft(r) {
    r = r || {};
    say("h2-left", r.h2s ? "\u2248 " + lasting(r.h2s) : "");
    say(
      "qt-left",
      typeof r.after === "number"
        ? "\u2248 " + Math.max(0, Math.round(r.after * 100)) + "% there"
        : typeof r.then === "number"
          ? r.then < 0
            ? "Too little"
            : "\u2248 " + Math.round(r.then * 100) + "% after"
          : typeof r.jumps === "number"
            ? "\u2248 " + r.jumps + (r.jumps === 1 ? " jump" : " jumps")
            : typeof r.far === "number"
              ? "\u2248 " + Math.round(r.far) + " Gm"
              : ""
    );
  }
  function draw(f) {
    if (!instruments) renderDeck(f);
    var d = f.data || {},
      faces = d.faces || [],
      names = ["Front", "Back", "Left", "Right"],
      values = [
        deploy(d.gear),
        deploy(d.vtol),
        state(d.lights),
        state(d.coupled),
        state(d.safe),
        state(d.landed),
      ],
      j;
    if (designer) return;
    // The gaming PC marks its page files and names the mark in every frame.
    // Another mark than this page's own means that the page runs old files,
    // and `renew` loads the new ones at a quiet moment.
    if (f.ui) newer = DoglegVersion.stale(f.ui) ? f.ui : 0;
    alerts(f);
    preflight(d.preflight);
    notice(f);
    fuelLeft(d.range);
    if (exitCall) exitCall.feed(f.data && f.data.exit, f.sequence);
    var fresh = flightLog.feed(f.data || null),
      rank = { info: 0, good: 1, warn: 2, danger: 3 },
      top = fresh[0];
    for (j = 1; j < fresh.length; j++)
      if (rank[fresh[j].tone] > rank[top.tone]) top = fresh[j];
    if (top) {
      ticker = {
        text: top.text,
        tone: top.tone,
        until: Date.now() + (top.tone === "danger" ? 6000 : 4500),
      };
      drawLog();
      if (sound) sound.hear(fresh);
    }
    var calling = !!ticker && ticker.until > Date.now(),
      edge = f.data
        ? threat(d, d.movement === "On foot" || d.movement === "EVA")
        : "";
    show("threat", !!edge);
    css(el("threat"), edge);
    if (asked) asked(!!d.ship && d.landed === false && edge === "red");
    put("status", f.status);
    put("source", f.mock ? "SIMULATION" : "LIVE");
    css(el("source"), f.mock ? "sim" : "");
    put("balance", typeof d.balance === "number" ? grouped(d.balance) : null);
    // NAV mode and quantum travel switch the shields off. Show the route
    // instead: each part is what the game sends and is left out or dashed
    // when it sends nothing, as it does with no target set.
    var down = !!(d.quiet && d.quiet.shield),
      jump =
        ["", "Drive off", "Ready", "Spooling", "Traveling", "Cooldown"][
          d.jumpState
        ] || dash,
      route = [
        d.dest || d.aim
          ? "To " + (d.dest || d.aim)
          : "Quantum " + jump.toLowerCase(),
      ];
    // Quantum speeds run to nine digits in m/s, which the tile cannot hold.
    // The laptop switches to km/s at the same speed.
    var fast = typeof d.speed === "number" && d.speed >= 1e4,
      places = fast && d.speed < 1e6 ? 1 : 0;
    if (typeof d.eta === "number") route.push(clock(d.eta));
    if (typeof d.distance === "number") route.push(far(d.distance));
    var foot = d.movement === "On foot" || d.movement === "EVA";
    if (foot !== walking) {
      walking = foot;
      if (foot) instruments = false;
      layout();
    }
    if (foot) {
      put("v-health", pct(d.vitalHealth));
      put("v-air", pct(d.oxygen));
      put("v-water", pct(d.hydration));
      put("v-food", pct(d.nutrition));
      put("v-pulse", num(d.pulse, " bpm"));
      level("vb-health", d.vitalHealth);
      level("vb-air", d.oxygen);
      level("vb-water", d.hydration);
      level("vb-food", d.nutrition);
      put(
        "e-air",
        d.breathable == null
          ? null
          : d.breathable
            ? "Breathable"
            : "Unbreathable"
      );
      css(
        el("e-air").parentNode,
        d.breathable == null ? "" : d.breathable ? "ok" : "warn"
      );
      put("e-temp", num(d.ambient, " °C", 1));
      put("e-pressure", num(d.pressure, " atm", 2));
      put("e-gravity", num(d.gravity, " G", 2));
      put(
        "e-zone",
        d.armistice == null
          ? null
          : d.armistice
            ? "Armistice"
            : d.jurisdiction || "No armistice"
      );
      css(el("e-zone").parentNode, d.armistice ? "ok" : "");
    }
    if (traveling !== (d.jumpState === 4)) {
      traveling = !traveling;
      mapKey();
    }
    // With no game to read, say so where the ship's name goes.
    var away = !f.data || f.status === "Menu" || f.status === "Loading";
    put("ship", away ? "Standby" : foot ? d.movement : d.ship || "No vehicle");
    fitShip();
    put("contract", d.mission || "No tracked mission reported");
    trackedTitle = plain(d.mission);
    put("objective", d.objective);
    var info = [];
    if (d.giver) info.push(d.giver);
    if (d.progress) info.push(d.progress + " objectives");
    if (d.remaining != null)
      info.push(
        Math.floor(d.remaining / 60) +
          ":" +
          ("0" + (d.remaining % 60)).slice(-2) +
          " left"
      );
    put("contract-info", info.join("  ·  "));
    show("objective", !!d.objective);
    show("contract-info", !!info.length);
    put("where", d.location);
    show("switch-view", !foot || instruments);
    // The newest flight log line takes this spot for a few seconds.
    css(el("place"), calling ? "callout " + ticker.tone : "");
    // The row of buttons leaves little room, so a line takes the name's too.
    css(el("place").parentNode, calling ? "title calling" : "title");
    // A place cut down to a letter or two says nothing. The footer has it.
    el("place").style.visibility =
      !calling && el("place").clientWidth < 56 ? "hidden" : "";
    put(
      "place",
      calling
        ? ticker.text
        : away
          ? {
              Disconnected: "Star Citizen is not running",
              Menu: "At the main menu",
              Loading: "Loading into the verse",
              Connecting: "Reaching the game",
            }[f.status] || f.status
          : instruments || document.body.classList.contains("mixed")
            ? d.location
            : foot
              ? "Health " + pct(d.vitalHealth) + " · O₂ " + pct(d.oxygen)
              : (fast
                  ? num(d.speed / 1000, " km/s", places)
                  : num(d.speed, " m/s")) +
                " · " +
                (down ? route.join(" · ") : "Shield " + pct(d.shield)) +
                " · Boost " +
                pct(d.boost)
    );
    var reading = !fast
      ? num(d.speed)
      : d.speed >= 1e6
        ? grouped(d.speed / 1000)
        : num(d.speed / 1000, "", places);
    put("speed", reading);
    css(el("speed").parentNode, reading.length > 5 ? "speed long" : "speed");
    put("speed-unit", fast ? "km/s" : "m/s");
    put("heading", num(d.heading, "°"));
    put("altitude", num(d.altitude, " m"));
    put("climb", num(d.climb, " m/s", 1));
    put("g", num(d.g, " G", 1));
    put("mode", ["", "NAV", "SCM", "Stealth"][d.mode] || dash);
    if (down !== shieldsDown) {
      shieldsDown = down;
      el("faces").parentNode.className = down ? "shields-off" : "";
      put("shield-title", down ? "Quantum" : "Shield array");
    }
    if (down) {
      put(
        "shield",
        jump +
          (d.jumpState === 3 && typeof d.spool === "number"
            ? " " + pct(d.spool)
            : "")
      );
      // The game leaves out most far stops. A name from the star map is
      // worked out by the distance.
      put(
        "dest",
        d.dest ||
          (d.aim
            ? "Likely " + d.aim
            : d.jumpState >= 3 && d.jumpState <= 5
              ? "Not named by the game"
              : null)
      );
      put("eta", clock(d.eta));
      put("distance", far(d.distance));
      put("shield-note", "Off · " + d.quiet.shield);
      // The game reports what is left, so the bar measures from the longest
      // distance seen on this jump.
      if (d.jumpState === 4 && typeof d.distance === "number")
        jumpStart = Math.max(jumpStart, d.distance);
      else if (d.jumpState !== 5) jumpStart = 0;
      var gone =
        d.jumpState === 5
          ? 100
          : d.jumpState === 4 && jumpStart > 0 && typeof d.distance === "number"
            ? Math.round(
                Math.min(1, Math.max(0, 1 - d.distance / jumpStart)) * 100
              )
            : d.jumpState === 3 && typeof d.spool === "number"
              ? Math.round(Math.min(1, Math.max(0, d.spool)) * 100)
              : 0;
      if (el("jump-fill").style.width !== gone + "%")
        el("jump-fill").style.width = gone + "%";
      css(el("jump-fill"), d.jumpState === 3 ? "spool" : "");
    } else put("shield", pct(d.shield));
    if (faces.length !== lastCount) {
      el("faces").textContent = "";
      lastCount = faces.length;
      if (lastCount === 2 || lastCount === 4) {
        for (j = 0; j < lastCount; j++)
          tile("faces", "f" + j, names[j], names[j].toLowerCase());
      } else
        tile("faces", "f0", lastCount === 1 ? "Bubble" : "Faces", "bubble");
    }
    if (lastCount === 2 || lastCount === 4) {
      for (j = 0; j < lastCount; j++) put("f" + j, pct(faces[j]));
    } else put("f0", lastCount === 1 ? pct(faces[0]) : dash);
    put("health", pct(d.health));
    var meters = ["health", "boost", "h2", "qt"];
    for (j = 0; j < meters.length; j++) {
      var fraction = d[meters[j]],
        row = el(meters[j]).parentNode;
      // Three layers: the cell cuts, the level, then the track.
      var full =
        typeof fraction === "number"
          ? Math.round(Math.min(1, Math.max(0, fraction)) * 100) + "%"
          : "0";
      if (row.getAttribute("data-full") !== full) {
        row.setAttribute("data-full", full);
        row.style.backgroundSize = "100% 4px, " + full + " 4px, 100% 4px";
      }
    }
    put("boost", pct(d.boost));
    // The game reads the tank as empty while the engines are off. The gaming
    // PC drops that zero and says why.
    put(
      "h2",
      d.h2 == null && d.quiet && d.quiet.h2 === "engines off"
        ? "OFF"
        : pct(d.h2)
    );
    put("qt", pct(d.qt));
    for (j = 0; j < values.length; j++) {
      put("s" + j, values[j]);
      css(el("s" + j).parentNode, "tile" + lit(values[j]));
    }
    put("ready", d.ready);
    put("decoy", d.decoy);
    put("noise", d.noise);
    put("mission", d.mission || "No tracked mission");
    // One status line in one place on every view, and the same line as on
    // the laptop: where the pilot is, then shard, frame rates, ping, link
    // time and the clock.
    el("status-bar").setAttribute(
      "data-frame",
      f.sequence == null ? "" : f.sequence
    );
    put(
      "sb-state",
      !f.data
        ? f.status
        : foot
          ? d.movement
          : d.landed == null
            ? d.identity === "log"
              ? "No vehicle readings from the game"
              : d.movement || f.status
            : d.landed
              ? "Landed"
              : "Airborne"
    );
    var place = d.location ? " · " + d.location : "";
    if (el("sb-place").textContent !== place)
      el("sb-place").textContent = place;
    // LIVE sends no shard name, only an id such as pub_use1b_10000001_030.
    // Region and shard number are the parts worth reading. The # keeps the
    // number from reading as a count of players. Any other id
    // shows as it is.
    var parts = /^pub_([a-z0-9]+)_\d+_(\d+)$/i.exec(d.shard || "");
    put(
      "sb-shard",
      d.shardName ||
        (parts ? parts[1].toUpperCase() + " #" + parts[2] : d.shard)
    );
    // Only while the game's debug text shows them, and a little after.
    show("sb-players-box", !!d.crowd);
    if (d.crowd)
      put(
        "sb-players",
        d.crowd.server + " server · " + d.crowd.shard + " shard"
      );
    put("sb-fps", num(d.fps));
    put("sb-server", num(d.server, "", 1));
    put("sb-ping", num(d.ping, " ms"));
    put("sb-session", clock(f.session));
  }
  function request(url, body, done) {
    var x = new XMLHttpRequest();
    x.open(body === null ? "GET" : "POST", url, true);
    x.timeout = 4000;
    x.onload = function () {
      done(x.status, x.responseText);
    };
    x.onerror = x.ontimeout = function () {
      done(0, "");
    };
    if (body !== null) x.setRequestHeader("Content-Type", "application/json");
    x.send(body);
  }
  asked = designer
    ? null
    : window.DoglegAsked(
        el("asked"),
        document.querySelector(".wallet"),
        request,
        function (box) {
          // On a page scrolled down, the top of what is in view.
          box.style.top =
            Math.max(
              0,
              document.querySelector(".title").getBoundingClientRect().bottom
            ) +
            window.pageYOffset +
            "px";
        },
        function (picked) {
          // A key held down must not stay down under the list.
          renderDeck.cancelPress();
          menu(
            tool || (el("brief").hasAttribute("hidden") ? "" : "brief"),
            picked
          );
        }
      );
  var marker = el("incident"),
    markLabel = "Mark Incident",
    markTimer;
  marker.onclick = function () {
    if (marker.disabled) return;
    marker.disabled = true;
    request("/api/recorder", JSON.stringify({ op: "mark" }), function (code) {
      put("incident", code === 200 ? "✓ Marked" : "No mark");
      clearTimeout(markTimer);
      markTimer = setTimeout(function () {
        put("incident", markLabel);
        marker.disabled = false;
      }, 1300);
    });
  };
  function recorderStatus() {
    if (!el("dashboard").hasAttribute("hidden") && !document.hidden)
      request(
        "/api/recorder",
        JSON.stringify({ op: "status" }),
        function (code, body) {
          // "ended" marks the last sample of a flight that just closed, so a
          // crash or death can still be marked for three minutes.
          var mark = null;
          try {
            mark = code === 200 ? JSON.parse(body).mark : null;
          } catch (ignore) {}
          markLabel = mark === "ended" ? "Mark flight end" : "Mark Incident";
          if (!marker.disabled) put("incident", markLabel);
          show("incident", !!mark);
        }
      );
  }
  if (!designer) setInterval(recorderStatus, 2000);
  if (designer) show("mining-toggle", false);
  else
    window.DoglegMining.watch(function (ready) {
      var button = el("mining-toggle");
      button.textContent = "Mining";
      css(button, ready ? "asks" : "");
      if (ready) piece(button, "u", "", String(ready));
    });
  // Accepted contracts from the game log. Text only, so a title can never add
  // markup to the page.
  var contractText = "",
    contractTimer,
    trackedTitle = "",
    ends = {
      done: "Complete",
      failed: "Failed",
      withdrawn: "Withdrawn",
      expired: "Expired",
      abandoned: "Abandoned",
      dropped: "Dropped at logout",
      ended: "Ended",
    },
    contractTurn = 0,
    contractProblem = "";
  function plain(s) {
    return String(s || "")
      .replace(/<[^>]*>|\[[^\]]*\]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9]/g, "");
  }
  function piece(parent, kind, name, text) {
    var e = document.createElement(kind);
    e.className = name;
    e.textContent = text;
    parent.appendChild(e);
    return e;
  }
  // Abandoned, or still held. The server sends the new list back.
  function markContract(parent, label, key, held) {
    var b = piece(parent, "button", "", label);
    b.type = "button";
    b.onclick = function () {
      var all = el("contracts").getElementsByTagName("button"),
        n;
      for (n = 0; n < all.length; n++) all[n].disabled = true;
      contractTurn++;
      request(
        "/api/contracts",
        JSON.stringify({ key: key, held: held }),
        function (code) {
          contractTurn++;
          contractProblem =
            code === 200
              ? ""
              : {
                  403: "Pair this display for controls to change missions.",
                  404: "The game has already closed this mission.",
                }[code] || "Not saved. Check the connection.";
          contractText = "";
          contracts();
        }
      );
    };
  }
  function drawContracts(board) {
    var box = el("contracts"),
      list = ((board && board.active) || []).slice(),
      ended = (board && board.recent) || [],
      i,
      j;
    box.textContent = "";
    if (contractProblem) piece(box, "p", "doubt", contractProblem);
    // The tracked contract leads.
    list.sort(function (a, b) {
      return (
        (plain(b.title) === trackedTitle ? 1 : 0) -
        (plain(a.title) === trackedTitle ? 1 : 0)
      );
    });
    for (i = 0; i < list.length; i++) {
      var c = list[i],
        mine = !!trackedTitle && plain(c.title) === trackedTitle,
        card = piece(box, "div", "contract" + (mine ? " mine" : ""), "");
      piece(card, "b", "", c.title);
      for (j = 0; j < c.tags.length; j++) piece(card, "u", "", c.tags[j]);
      // Steps still open. Finished ones are only counted, to save height.
      var done = 0;
      for (j = 0; j < c.steps.length; j++) {
        if (c.steps[j].state === "open")
          piece(card, "span", "step", c.steps[j].text);
        else if (c.steps[j].state === "done") done++;
      }
      if (done)
        piece(
          card,
          "small",
          "",
          done + (done === 1 ? " step" : " steps") + " done"
        );
      if (c.doubt)
        piece(
          card,
          "p",
          "doubt",
          "The game has not shown this mission since you logged back in. Do you still have it?"
        );
      window.DoglegBlueprints.mission(
        piece(card, "div", "", ""),
        c.gives,
        c.key,
        false
      );
      var marks = piece(card, "div", "marks", "");
      if (c.doubt) markContract(marks, "Still have it", c.key, true);
      markContract(marks, "Mark abandoned", c.key, false);
    }
    if (ended.length) {
      piece(box, "h3", "", "Finished this session");
      for (i = 0; i < Math.min(4, ended.length); i++) {
        var row = piece(
          box,
          "div",
          "finished " + ended[i].state,
          ended[i].title
        );
        piece(row, "i", "", ends[ended[i].state] || "");
        if (ended[i].key)
          markContract(
            piece(row, "div", "marks", ""),
            "Bring back",
            ended[i].key,
            true
          );
      }
    }
  }
  function contracts() {
    clearTimeout(contractTimer);
    if (el("brief").hasAttribute("hidden") || designer) return;
    contractTimer = setTimeout(contracts, 3000);
    if (document.hidden) return;
    var turn = contractTurn;
    request("/api/contracts", null, function (code, body) {
      var key = trackedTitle + body;
      // An answer from before a mark would put the old list back.
      if (turn !== contractTurn) return;
      if (code !== 200 || key === contractText) return;
      try {
        drawContracts(JSON.parse(body));
        contractText = key;
      } catch (ignore) {}
    });
  }
  function wallClock() {
    var now = new Date(),
      two = function (n) {
        return (n < 10 ? "0" : "") + n;
      };
    put(
      "sb-clock",
      two(now.getHours()) +
        ":" +
        two(now.getMinutes()) +
        ":" +
        two(now.getSeconds())
    );
  }
  wallClock();
  setInterval(wallClock, 1000);
  var unpaired = false;
  function poll() {
    clearTimeout(timer);
    request("/api/frame", null, function (status, text) {
      if (status === 401) {
        alerts({});
        unpaired = true;
        var mock = false;
        try {
          mock = JSON.parse(text).mock === true;
        } catch (ignore) {}
        show("simulated", mock);
        show("dashboard", false);
        show("pair", true);
        put("status", "Pairing required");
        // The real server may come back and know this device.
        timer = setTimeout(poll, 3000);
        return;
      }
      if (status === 200 && unpaired) {
        // The keys and lists stopped when the pairing was refused.
        location.reload();
        return;
      }
      if (status === 200) {
        try {
          draw(JSON.parse(text));
          failures = 0;
          show("pair", false);
          show("dashboard", true);
          if (again) comeBack();
          timer = setTimeout(poll, designer ? 2000 : 250);
          return;
        } catch (e) {}
      }
      failures++;
      draw({ status: "Reconnecting" });
      timer = setTimeout(poll, Math.min(5000, failures * 1000));
    });
  }
  if (DoglegVersion.code) {
    el("code").value = DoglegVersion.code;
    show("typed", false);
    show("scanned", true);
  }
  show("remember-box", location.protocol === "https:");
  el("pair").onsubmit = function (e) {
    e.preventDefault();
    request(
      "/pair",
      JSON.stringify({
        code: el("code")
          .value.replace(/[\s\-]/g, "")
          .toLowerCase(),
        remember: el("remember").checked,
        name: el("device").value,
      }),
      function (status) {
        if (status === 204) {
          el("code").value = "";
          request("/api/deck", null, function (check) {
            if (check === 200) location.reload();
            else
              put(
                "error",
                check === 401
                  ? "Code accepted but the session was not returned. Check site cookies and reload."
                  : "Could not check the session. Reload to reconnect."
              );
          });
        } else
          put(
            "error",
            status === 401
              ? "Code rejected. The codes change at every start: look them up again under Pair a device on the PC."
              : status === 429
                ? "Too many wrong codes. Wait 10 minutes and try again."
                : "Cannot pair. Check the connection."
          );
      }
    );
  };
  poll();
})();

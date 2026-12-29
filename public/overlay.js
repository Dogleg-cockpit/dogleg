// Settings for the text drawn over the game on the gaming PC. Shared by the
// laptop drawer and iOS 9. Sends no game commands.
(function () {
  "use strict";
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function request(body, done) {
    var x = new XMLHttpRequest();
    x.open(body ? "POST" : "GET", "/api/overlay", true);
    x.timeout = 4000;
    x.onload = function () {
      var value = null;
      try {
        value = JSON.parse(x.responseText);
      } catch (ignore) {}
      done(x.status === 200 ? value : null);
    };
    x.onerror = x.ontimeout = function () {
      done(null);
    };
    if (body) x.setRequestHeader("Content-Type", "application/json");
    x.send(body ? JSON.stringify(body) : null);
  }
  function build(root) {
    var settings = null,
      gone = false,
      box = add(root, "section", "over");
    add(box, "h3", "", "Over the game");
    function toggle(key, text) {
      var label = add(box, "label", "tick"),
        input = add(label, "input");
      input.type = "checkbox";
      input.disabled = true;
      add(label, "span", "", text);
      input.onchange = function () {
        settings[key] = input.checked;
        save();
      };
      return input;
    }
    var ticks = {
      alerts: toggle("alerts", "Show alerts over the game"),
      rocks: toggle("rocks", "Show the rock for a scan number"),
      read: toggle("read", "Read the scan number off the screen"),
    };
    var about = add(
      box,
      "p",
      "",
      "The game sends no scan number, so this reads it from the picture of the game, in scan and mining mode only. The picture stays on the gaming PC and is not kept. RSI's terms ban scraping tools and do not say whether this counts, so the risk to your account is yours to weigh."
    );
    function hide(node) {
      node.style.display = "none";
    }
    if (!DoglegVersion.offers("rocks")) hide(ticks.rocks.parentNode);
    if (!DoglegVersion.offers("reader")) {
      hide(ticks.read.parentNode);
      hide(about);
    }
    var where = add(add(box, "label", "", "Position"), "select");
    where.setAttribute("aria-label", "Position over the game");
    where.disabled = true;
    [
      ["top", "Top"],
      ["left", "Left"],
      ["right", "Right"],
      ["bottom", "Bottom"],
    ].forEach(function (o) {
      add(where, "option", "", o[1]).value = o[0];
    });
    where.onchange = function () {
      settings.place = where.value;
      save();
    };
    var status = add(box, "p", "over-status");
    status.setAttribute("role", "status");
    function show(value) {
      if (gone) return;
      if (!value) {
        status.textContent = "The gaming PC did not answer.";
        return;
      }
      settings = value.settings;
      Object.keys(ticks).forEach(function (k) {
        ticks[k].checked = settings[k];
        ticks[k].disabled = !value.control || (k === "read" && !settings.rocks);
      });
      where.value = settings.place;
      where.disabled = !value.control;
      status.textContent = value.shown.length
        ? "Showing now: " + value.shown.join(", ")
        : value.reading
          ? "Looking for a scan number."
          : value.control
            ? ""
            : "This display can only view these settings.";
    }
    function save() {
      request({ op: "set", settings: settings }, function (value) {
        show(value);
        // Go back to what the PC really has.
        if (!value) request(null, show);
      });
    }
    function load() {
      if (!document.hidden) request(null, show);
    }
    load();
    var timer = setInterval(load, 2000);
    return function () {
      gone = true;
      clearInterval(timer);
      if (box.parentNode) box.parentNode.removeChild(box);
    };
  }
  window.DoglegOverlay = {
    build: build,
    // Put the rock for a typed number over the game.
    scan: function (number) {
      request({ op: "scan", number: number }, function () {});
    },
  };
})();

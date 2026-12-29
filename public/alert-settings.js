// One versioned preference per rule. Test requests never go through the command API.
(function () {
  "use strict";
  var defs = {},
    sync,
    ui = false,
    selected = "personal",
    timer;
  function el(id) {
    return document.getElementById(id);
  }
  function defaults(id) {
    var d = defs[id];
    return { enabled: true, limit: d.limit, expand: d.expand, color: d.color };
  }
  function rule(id) {
    return sync.read("alert." + id, defaults(id));
  }
  function ink(color) {
    var c = parseInt(color.slice(1), 16);
    function linear(n) {
      n /= 255;
      return n <= 0.04045 ? n / 12.92 : Math.pow((n + 0.055) / 1.055, 2.4);
    }
    return linear(c >> 16) * 0.2126 +
      linear((c >> 8) & 255) * 0.7152 +
      linear(c & 255) * 0.0722 >
      0.18
      ? "#07101a"
      : "#ffffff";
  }
  function paint(node, color) {
    if (node.getAttribute("data-color") === color) return;
    node.setAttribute("data-color", color);
    node.style.backgroundColor = color;
    node.style.color = ink(color);
    node.style.borderColor = color;
  }
  function display(reset) {
    var r = rule(selected),
      d = defs[selected],
      numeric = r.limit !== null;
    el("alert-name").textContent = d.name;
    el("alert-enabled").checked = r.enabled;
    el("limit-field").hidden = !numeric;
    el("alert-limit").value = r.limit;
    el("alert-color").value = r.color;
    el("expand-field").hidden = !d.expand;
    el("alert-expand").checked = r.expand;
    el("test-field").hidden = !numeric;
    el("test-level").max = numeric ? r.limit : 100;
    if (reset) el("test-level").value = numeric ? Math.round(r.limit / 2) : 0;
    el("alert-hint").textContent = d.expand
      ? "The panel grows as health falls. Tap it to minimize until recovery."
      : selected === "critical"
        ? "Overrides the normal shield color at this level, including weak faces."
        : numeric
          ? "Warn at or below this percentage."
          : "Follows the corresponding game telemetry indicator.";
    sample();
    Object.keys(defs).forEach(function (k) {
      var b = el("choose-" + k),
        opt = rule(k);
      b.setAttribute("aria-pressed", String(k === selected));
      b.firstChild.style.backgroundColor = opt.enabled ? opt.color : "#52616a";
      b.lastChild.textContent = opt.enabled
        ? opt.limit === null
          ? "On"
          : opt.limit + "%"
        : "Off";
    });
  }
  function sample() {
    var n = el("test-level").value;
    el("test-percent").textContent = n + "%";
    var d = defs[selected],
      node = el("alert-sample");
    node.textContent =
      "TEST · " + d.label + (d.limit !== null ? " " + n + "%" : "");
    paint(node, el("alert-color").value);
  }
  function build(api) {
    ui = true;
    var toggle = el("alert-toggle"),
      panel = el("alert-settings");
    var over = null;
    toggle.hidden = false;
    toggle.onclick = function () {
      panel.hidden = !panel.hidden;
      if (over) over();
      over = panel.hidden ? null : window.DoglegOverlay.build(el("over-game"));
      el("deck").hidden = el("profile").hidden = !panel.hidden;
      toggle.textContent = panel.hidden ? "Alerts" : "Back to keys";
      el("workspace").querySelector("h1").textContent = panel.hidden
        ? "iPad layout editor"
        : "iPad alerts";
      if (panel.hidden) window.dispatchEvent(new Event("resize"));
      else display(true);
    };
    Object.keys(defs).forEach(function (k) {
      var b = document.createElement("button");
      b.id = "choose-" + k;
      b.setAttribute("aria-label", defs[k].name);
      b.appendChild(document.createElement("i"));
      b.appendChild(document.createTextNode(defs[k].name));
      b.appendChild(document.createElement("small"));
      b.onclick = function () {
        selected = k;
        display(true);
      };
      el("alert-list").appendChild(b);
    });
    function save() {
      var n = Number(el("alert-limit").value);
      if (
        defs[selected].limit !== null &&
        !(n >= 1 && n <= 100 && Math.floor(n) === n)
      ) {
        display(false);
        return;
      }
      sync.save("alert." + selected, {
        enabled: el("alert-enabled").checked,
        limit: defs[selected].limit === null ? null : n,
        color: el("alert-color").value,
        expand: el("alert-expand").checked,
      });
      display(false);
    }
    ["alert-enabled", "alert-limit", "alert-color", "alert-expand"].forEach(
      function (id) {
        el(id).onchange = save;
      }
    );
    el("alert-color").oninput = el("test-level").oninput = sample;
    el("alert-reset").onclick = function () {
      sync.save("alert." + selected, defaults(selected));
      display(true);
    };
    function test(id) {
      clearInterval(timer);
      el("alert-send").disabled = el("alert-stop").disabled = true;
      api(
        "/api/alert-test",
        { id: id, percent: Number(el("test-level").value) },
        function (code) {
          el("alert-send").disabled = el("alert-stop").disabled = false;
          var msg = el("test-status");
          if (code !== 204) {
            msg.textContent = "Could not update test. Check control pairing.";
            return;
          }
          if (!id) {
            msg.textContent = "Test stopped";
            return;
          }
          var end = Date.now() + 15000,
            label = defs[id].name;
          function count() {
            var t = Math.ceil((end - Date.now()) / 1000);
            msg.textContent =
              t > 0 ? label + " · test sent · " + t + "s" : "Test ended";
            if (t <= 0) clearInterval(timer);
          }
          timer = setInterval(count, 500);
          count();
        }
      );
    }
    el("alert-send").onclick = function () {
      test(selected);
    };
    el("alert-stop").onclick = function () {
      test("");
    };
  }
  window.AlertOptions = {
    init: function (store, list, edit, api) {
      sync = store;
      list.forEach(function (d) {
        defs[d.id] = d;
      });
      if (edit && !ui) build(api);
      if (ui) display(false);
    },
    ready: function () {
      return !!sync;
    },
    rule: rule,
    def: function (k) {
      return defs[k];
    },
    paint: paint,
  };
})();

// Shared ES5 control surface for the React host and iOS 9. Only release() sends commands.
(function () {
  "use strict";
  function element(parent, tag, cls, text) {
    var node = document.createElement(tag);
    node.className = cls || "";
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function button(parent, label, fn, css) {
    var b = element(parent, "button", css, label);
    b.type = "button";
    b.onclick = fn;
    return b;
  }
  function api(path, payload, callback) {
    var x = new XMLHttpRequest();
    x.open(payload ? "POST" : "GET", path, true);
    x.timeout = 3500;
    x.onload = function () {
      var body;
      try {
        body = JSON.parse(x.responseText);
      } catch (ignore) {}
      callback(x.status, body || {});
    };
    x.onerror = x.ontimeout = function () {
      callback(0, {});
    };
    if (payload) x.setRequestHeader("Content-Type", "application/json");
    x.send(payload ? JSON.stringify(payload) : null);
  }
  function read(key, def) {
    try {
      return JSON.parse(localStorage.getItem(key)) || def;
    } catch (e) {
      return def;
    }
  }
  function onFoot(d) {
    return d.movement === "On foot" || d.movement === "EVA";
  }
  var glyphs = {
    Radar: "M12 12L21 3M20 9A9 9 0 1 1 15 4M16 12A4 4 0 1 1 12 8",
    Ship: "M12 2L22 21 12 16 2 21Z M12 10V16",
    Power: "M12 2V12M7 5A9 9 0 1 0 17 5",
    Beam: "M2 9H8L13 5V19L8 15H2ZM17 7L21 5M17 12H22M17 17L21 19",
    Map: "M2 6L9 3 15 6 22 3V18L15 21 9 18 2 21ZM9 3V18M15 6V21",
    Cargo: "M3 7L12 2 21 7V17L12 22 3 17ZM3 7L12 12 21 7M12 12V22M7 5L16 10",
    Visor: "M2 7Q12 3 22 7L20 16 15 17 12 14 9 17 4 16ZM6 10L9 9",
    Helmet: "M4 17V10A8 8 0 0 1 20 10V17L16 21H8ZM4 9H20L17 15H7Z",
    Comms:
      "M4 13V10A8 8 0 0 1 20 10V16H16V10H20M4 10H8V16H4ZM20 16Q20 21 12 21H10",
    Tablet: "M4 4H20V20H4ZM8 8H16M8 12H13M8 16H10",
    Shield: "M12 2L21 6 19 15 12 22 5 15 3 6ZM12 6V17",
    Point: "M3 11L9 5V3L12 4V8H21Q24 10 21 12H15L14 19H7L3 16ZM3 11V19",
    Wait: "M5 3H19M5 21H19M7 3V7L17 17V21M17 3V7L7 17V21M10 18H14",
    Come: "M4 12H19M10 6L4 12 10 18M16 5L22 12 16 19",
    Salute: "M3 10L12 4 21 10 12 8ZM6 10V14L12 20 18 14V10M17 9L22 14",
    Music:
      "M9 18V6L20 3V15M9 10L20 7M9 18A3 3 0 1 1 3 18A3 3 0 1 1 9 18M20 15A3 3 0 1 1 14 15A3 3 0 1 1 20 15",
    Seat: "M4 5V15H19V21M5 15V21M8 11H19M8 3V8",
    Bow: "M3 18L9 10 15 14 13 21M6 21L9 16M12 12L17 19M21 11A2 2 0 1 1 17 11A2 2 0 1 1 21 11",
    Cheer: "M2 4L8 13 6 21M22 4L16 13 18 21M15 6A3 3 0 1 1 9 6A3 3 0 1 1 15 6",
    Chat: "M3 4H21V17H12L6 21V17H3ZM7 9H17M7 12H13",
    Heart: "M12 21L3 12C-1 4 8 1 12 7C16 1 25 4 21 12Z",
    Sleep: "M3 12H11L3 21H11M12 3H21L12 12H21",
    Sad: "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M8 10V9M16 10V9M8 17Q12 12 16 17",
    Target:
      "M4 12A8 8 0 1 0 20 12A8 8 0 1 0 4 12M12 1V7M12 17V23M1 12H7M17 12H23",
    Smile:
      "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M8 10V9M16 10V9M8 14Q12 19 16 14",
    Wave: "M9 13L5 6Q5 3 7 5L12 11 9 4Q10 1 12 4L16 11 15 6Q16 4 18 7L21 14Q21 21 13 21L4 15Q3 12 6 13L9 15M2 5L2 9M20 2L22 6",
    Check: "M3 12L9 18 21 5",
    Cross: "M5 5L19 19M5 19L19 5",
    Star: "M12 2L15 9 22 10 17 15 18 22 12 18 6 22 7 15 2 10 9 9Z",
    Crystal: "M3 8L8 3H16L21 8 12 22ZM3 8H21M8 8L12 22 16 8",
    Door: "M3 21H21M6 21V4L18 2V21M14 12V13",
    Lock: "M5 10H19V21H5ZM8 10V6A4 4 0 0 1 16 6V10M12 14V17",
    Gear: "M4 4H20M12 4V11L6 17M12 11L18 17M2 19H9M15 19H22",
    Speed: "M3 18A10 10 0 1 1 21 18ZM12 15L17 8M7 10L8 11M12 6V8",
    Moon: "M19 16A9 9 0 0 1 8 4A9 9 0 1 0 19 16ZM17 2V10M13 6H21M21 10V14M19 12H23",
    Alert: "M12 2L22 21H2ZM12 9V13M12 17V17.2",
    Link: "M9 15L15 9M11 6L13 4A5 5 0 0 1 20 11L18 13M13 18L11 20A5 5 0 0 1 4 13L6 11",
    Guard:
      "M12 2L20 5V11C20 16 16.5 20 12 22 7.5 20 4 16 4 11V5ZM8.5 12L11 14.5 15.5 9.5",
    Stick: "M12 9V15M9 6A3 3 0 1 0 15 6A3 3 0 1 0 9 6M8 15H16L19 21H5Z",
    Stagger: "M3 6H12M7 12H16M12 18H21M12 6V6.2M16 12V12.2M21 18V18.2",
    Dock: "M4 4V13A8 8 0 0 0 20 13V4M12 2V13M8 9L12 13 16 9",
    Lead: "M4 15A5 5 0 1 0 14 15A5 5 0 1 0 4 15M12 11L15 8M16 6A2 2 0 1 0 20 6A2 2 0 1 0 16 6",
    Lines: "M2 12H9M15 12H22M12 2V9M12 15V22M12 11.9V12.1",
    Flare:
      "M12 12V3M12 12L19 6M12 12H22M12 12L18 19M12 12L6 19M12 12H2M12 12L5 6",
    Noise: "M5 10V14M9 6V18M13 9V15M17 4V20M21 10V14",
    Fade: "M12 4A8 8 0 0 1 20 12M12 20A8 8 0 0 1 4 12M17 19L19 17M5 7L7 5M12 11V13",
  };
  function iconFor(id) {
    var rules = [
      [/light_amplification/, "Moon"],
      [/mobiglas/, "Tablet"],
      [/inventory/, "Cargo"],
      [/starmap|nav|quantum/, "Map"],
      [/visor/, "Visor"],
      [/Helmet/, "Helmet"],
      [/emote_point/, "Point"],
      [/emote_wait/, "Wait"],
      [/emote_come/, "Come"],
      [/salute|attention/, "Salute"],
      [/dance|whistle/, "Music"],
      [/emote_sit/, "Seat"],
      [/emote_bow/, "Bow"],
      [/cheer|flex/, "Cheer"],
      [/greet|blah/, "Chat"],
      [/wave|clap/, "Wave"],
      [/flirt/, "Heart"],
      [/sleep|bored/, "Sleep"],
      [/angry|cry|threaten/, "Sad"],
      [/lead_lag/, "Lead"],
      [/prec_line/, "Lines"],
      [/pip_fade/, "Fade"],
      [/stagger/, "Stagger"],
      [/gimbal|pip|precision/, "Target"],
      [/disagree|failure/, "Cross"],
      [/agree/, "Check"],
      [/countermeasure_decoy/, "Flare"],
      [/countermeasure_noise/, "Noise"],
      [/assignment_weapons/, "Target"],
      [/assignment_engine/, "Speed"],
      [/assignment_reset/, "Power"],
      [/gloat|launch/, "Star"],
      [/emote/, "Smile"],
      [/vector_decoupling/, "Link"],
      [/gforce/, "Guard"],
      [/_esp$/, "Stick"],
      [/docking/, "Dock"],
      [/shield/, "Shield"],
      [/lock/, "Lock"],
      [/door/, "Door"],
      [/flashlight|_light|night_vision/, "Beam"],
      [/power|flightready/, "Power"],
      [/scan|ping/, "Radar"],
      [/landing_system|vtol/, "Gear"],
      [/hail|atc/, "Comms"],
      [/mining|ming|salvage|consumable/, "Crystal"],
      [/speed|boost|limiter/, "Speed"],
    ];
    for (var i = 0; i < rules.length; i++)
      if (rules[i][0].test(id)) return rules[i][1];
    return "Ship";
  }
  function icon(parent, name) {
    var ns = "http://www.w3.org/2000/svg",
      svg = document.createElementNS(ns, "svg"),
      path = document.createElementNS(ns, "path");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("class", "dd-symbol");
    svg.setAttribute("data-icon", name);
    path.setAttribute("d", glyphs[name]);
    svg.appendChild(path);
    parent.appendChild(svg);
  }
  function autoPage(d) {
    if (onFoot(d)) return "On foot";
    if (d.workspace) return d.workspace;
    return (
      { 6: "Scan", 7: "Mining", 8: "NAV", 11: "Salvage" }[d.operator] ||
      (d.mode === 2 ? "SCM" : d.mode === 1 ? "NAV" : "Flight")
    );
  }
  function status(d, field) {
    var v = d[field];
    if (field === "gear" || field === "vtol")
      return ["", "Retracted", "Deploying", "Deployed", "Retracting"][v] || "";
    if (field === "doors") return ["", "Open", "Closed"][v] || "";
    if (field === "locks") return ["", "Unlocked", "Locked"][v] || "";
    if (field === "nav" || field === "scm")
      return d.mode === (field === "nav" ? 1 : 2) ? "Active" : "";
    // Weapon sights: the game reports which of the two settings is in use.
    if (field === "gimbals")
      return d.gimbalsLocked == null ? "" : d.gimbalsLocked ? "Fixed" : "Free";
    if (field === "pips")
      return d.lagPips == null ? "" : d.lagPips ? "Lag pips" : "Lead pips";
    return v === true ? "On" : v === false ? "Off" : "";
  }
  // Only for a server that sends no groups yet.
  function colors(id) {
    if (/salvage|ming|mining|consumable/.test(id)) return "gold";
    if (/light_amplification|scan|ping|hail|quantum|nav/.test(id))
      return "violet";
    if (/light|power|flightready|atc/.test(id)) return "mint";
    return "cyan";
  }
  window.DoglegDeck = function (root, tablet, designer) {
    var state = null,
      frame = {},
      lastReceived = 0,
      preference = "dd.keysEnabled",
      armed = false,
      showingStatus = false,
      editing = false,
      press = null,
      busy = false,
      base = tablet ? "dd.tablet." : "dd.laptop.",
      ground = false,
      pin = designer
        ? /[?&]foot=1/.test(location.search)
          ? "On foot"
          : "Flight"
        : read(base + "page", "Auto"),
      page = "",
      scope = "",
      items = [],
      nodes = [],
      pageButtons = {},
      lastShip = "",
      lastMode = "",
      catalog = {},
      groups = {},
      groupOrder = {},
      available = {},
      // Keys the keyboard bridge presses: the key each one sends, or why not.
      bridged = {},
      keysChecked = 0,
      storedShip = false,
      bar = element(root, "div", "dd-bar"),
      tabs = element(bar, "div", "dd-tabs"),
      tools = element(bar, "div", "dd-tools"),
      legend = element(root, "div", "dd-legend"),
      note = element(root, "div", "dd-note"),
      grid = element(root, "div", "dd-grid"),
      editor = element(root, "div", "dd-editor"),
      nextRetry = 0,
      loading = false,
      columns = 0,
      readings = "";
    root.className = "dd" + (tablet ? " dd-tablet" : " dd-laptop");
    note.setAttribute("role", "status");
    legend.setAttribute("aria-hidden", "true");
    function family(id) {
      return groups[catalog[id].group] || null;
    }
    var sync = window.TabletSync
      ? window.TabletSync(
          api,
          designer,
          function () {
            return (
              !press &&
              !busy &&
              !endDrag &&
              editor.style.display === "none" &&
              (!editing || designer)
            );
          },
          function () {
            configureAlerts();
            if (state) select(true);
          },
          document.getElementById("sync") || element(tools, "small", "dd-sync"),
          !tablet
        )
      : null;
    function configureAlerts() {
      if (tablet && window.AlertOptions && sync && sync.ready() && state)
        window.AlertOptions.init(
          sync,
          state.spec.alerts,
          designer && state.control,
          api
        );
    }
    var profile = designer ? document.getElementById("profile") : null;
    var fleet = [],
      requested =
        designer && window.URLSearchParams
          ? new URLSearchParams(location.search).get("model")
          : null,
      draftModel = requested;
    if (designer)
      api("/api/hangar", null, function (code, res) {
        if (code === 200 && res.ships) {
          fleet = res.ships
            .map(function (s) {
              return s.model;
            })
            .sort();
          if (sync.ready()) listProfiles();
        }
      });
    function modelName() {
      return designer ? profile.value : current().ship;
    }
    function listProfiles() {
      var models = sync.models().concat(fleet),
        live = current().ship;
      if (requested) models.unshift(requested);
      if (live && models.indexOf(live) < 0) models.push(live);
      models.forEach(function (name) {
        for (var i = 0; i < profile.options.length; i++)
          if (profile.options[i].value === name) return;
        element(profile, "option", "", name).value = name;
      });
      if (!profile.initialized) {
        profile.value = requested || live || "";
        profile.initialized = true;
      }
    }
    if (designer)
      profile.onchange = function () {
        if (state) {
          draftModel = profile.value;
          select(true);
        }
      };
    function layoutRead(key, fallback) {
      var local = designer ? fallback : read(key, fallback);
      return sync ? sync.read(key.slice(base.length), local) : local;
    }
    function layoutWrite(key, value) {
      if (!designer) save(key, value);
      if (sync) sync.save(key.slice(base.length), value);
    }
    function say(s) {
      if (note.textContent !== s) note.textContent = s;
    }
    function save(key, value) {
      try {
        localStorage.setItem(key, JSON.stringify(value));
      } catch (e) {
        say("Storage unavailable · changes last until reload");
      }
    }
    function hideEditor() {
      editor.style.display = "none";
      editor.textContent = "";
    }
    function cancel() {
      if (endDrag) endDrag();
      if (press) {
        clearInterval(press.timer);
        press.node.classList.remove("holding");
        press.node.style.backgroundSize = "";
        press = null;
      }
    }
    function setArmed(value) {
      armed = !!(state && state.control && value);
      showingStatus = true;
      cancel();
      refresh();
    }
    function current() {
      return frame.data || {};
    }
    function ready() {
      return !!(
        !designer &&
        frame.ticket &&
        Date.now() - lastReceived < 1200 &&
        !document.hidden
      );
    }
    // A key with a "state" follows that reading: the helmet key needs its hold
    // to take the helmet off and only a tap to put it back on. An unknown
    // reading keeps the hold.
    function reading(id) {
      var spec = catalog[id];
      return spec.state ? current()[spec.state] || "" : "";
    }
    function guarded(id) {
      var spec = catalog[id];
      return !!(
        spec.guard &&
        !(spec.state && (spec.tap || []).indexOf(reading(id)) >= 0)
      );
    }
    // The server sends the usual hold. A key may set a shorter one of its own.
    function holdTime(id) {
      return catalog[id].hold || state.hold;
    }
    function named(id) {
      var spec = catalog[id];
      return (spec.labels && spec.labels[reading(id)]) || spec.label;
    }
    function usable(id) {
      var d = current();
      if (!!catalog[id].foot !== ground || !available[id]) return false;
      if (/landing_system/.test(id) && d.gear == null) return false;
      if (/v_vtol_/.test(id) && d.vtol == null) return false;
      return true;
    }
    function release(e, node) {
      if (!press || press.node !== node) return;
      e.preventDefault();
      var p = press,
        point = e.changedTouches ? e.changedTouches[0] : e,
        rect = node.getBoundingClientRect();
      cancel();
      if (
        !armed ||
        editing ||
        !ready() ||
        busy ||
        e.isTrusted === false ||
        point.clientX < rect.left ||
        point.clientX > rect.right ||
        point.clientY < rect.top ||
        point.clientY > rect.bottom ||
        !usable(p.id)
      )
        return;
      if (p.guard && (!p.nonce || Date.now() - p.since < holdTime(p.id))) {
        say("Cancelled · hold until ready, then release");
        return;
      }
      if (!p.guard && Date.now() - p.since > 1200) {
        say("Long press cancelled");
        return;
      }
      var body = { id: p.id, ticket: frame.ticket };
      if (p.guard) body.confirm = p.nonce;
      busy = true;
      say(p.name + " · sending");
      api("/api/command", body, function (code, res) {
        busy = false;
        node.classList.add(code === 200 ? "accepted" : "rejected");
        setTimeout(function () {
          node.classList.remove("accepted");
          node.classList.remove("rejected");
        }, 750);
        say(p.name + " · " + (res.message || "No reply · verify in game"));
        if (code === 401 || code === 403) {
          setArmed(false);
          state = null;
          load();
        }
      });
    }
    function down(e, node, id) {
      if (
        !armed ||
        editing ||
        !ready() ||
        busy ||
        !usable(id) ||
        e.isTrusted === false ||
        e.button > 0
      )
        return;
      if (e.touches && e.touches.length !== 1) {
        cancel();
        return;
      }
      e.preventDefault();
      cancel();
      var spec = catalog[id],
        p = {
          node: node,
          id: id,
          name: named(id),
          guard: guarded(id),
          since: Date.now(),
        };
      press = p;
      node.classList.add("holding");
      if (!p.guard) return;
      say("Keep holding · " + p.name);
      api(
        "/api/command",
        { id: id, ticket: frame.ticket, prepare: true },
        function (code, res) {
          if (press !== p) return;
          if (!res.nonce) {
            cancel();
            say(res.message || "Confirmation unavailable");
            return;
          }
          p.nonce = res.nonce;
          p.since = Date.now();
          p.timer = setInterval(function () {
            if (press !== p) return;
            var elapsed = Date.now() - p.since;
            if (!ready() || elapsed > 5500) {
              cancel();
              say("Confirmation expired");
              return;
            }
            node.style.backgroundSize =
              Math.min(100, (elapsed * 100) / holdTime(id)) + "% 100%";
            if (elapsed >= holdTime(id)) say("Release to confirm " + p.name);
          }, 50);
        }
      );
    }
    function bind(node, id) {
      node.oncontextmenu = function (e) {
        e.preventDefault();
      };
      node.onmousedown = node.ontouchstart = function (e) {
        down(e, node, id);
      };
      node.onmouseup = node.ontouchend = function (e) {
        release(e, node);
      };
      node.onmouseleave = node.ontouchcancel = cancel;
      node.ontouchmove = function (e) {
        if (!press) return;
        var r = node.getBoundingClientRect(),
          t = e.touches[0];
        if (
          !t ||
          t.clientX < r.left ||
          t.clientX > r.right ||
          t.clientY < r.top ||
          t.clientY > r.bottom
        )
          cancel();
      };
    }
    function storePage() {
      layoutWrite(scope + page, items);
      if (!ground && draftModel && draftModel === modelName()) {
        if (!layoutRead(base + "use." + draftModel, false))
          layoutWrite(base + "use." + draftModel, true);
        draftModel = null;
      }
      hideEditor();
      draw();
    }
    function pick(label, options, value) {
      var field = element(editor, "label", "", label),
        select = element(field, "select"),
        sections = {};
      select.setAttribute("aria-label", label);
      options.forEach(function (opt) {
        var parent = select;
        if (opt[2]) {
          parent = sections[opt[2]];
          if (!parent) {
            parent = sections[opt[2]] = element(select, "optgroup");
            parent.label = opt[2];
          }
        }
        var o = element(parent, "option", "", opt[1]);
        o.value = String(opt[0]);
      });
      select.value = String(value);
      return select;
    }
    var endDrag = null;
    function reorder(b, index) {
      function start(e) {
        if (!editing || (e.touches ? e.touches.length !== 1 : e.button !== 0))
          return;
        if (endDrag) endDrag();
        var touch = !!e.touches,
          origin = touch ? e.touches[0] : e,
          target = null,
          moved = false,
          ghost = null;
        function move(event) {
          if (event.touches && event.touches.length !== 1) {
            stop();
            return;
          }
          var p = event.touches ? event.touches[0] : event;
          if (
            !moved &&
            Math.abs(p.clientX - origin.clientX) +
              Math.abs(p.clientY - origin.clientY) <
              9
          )
            return;
          event.preventDefault();
          moved = true;
          if (!touch) {
            if (!ghost) {
              ghost = element(
                document.body,
                "div",
                "dd-ghost",
                b.getAttribute("aria-label")
              );
            }
            ghost.style.left = p.clientX + 14 + "px";
            ghost.style.top = p.clientY + 14 + "px";
          }
          b.classList.add("dd-moving");
          if (target) target.classList.remove("dd-target");
          target = document.elementFromPoint(p.clientX, p.clientY);
          while (
            target &&
            target !== grid &&
            !target.hasAttribute("data-order")
          )
            target = target.parentElement;
          if (target === grid || target === b || !grid.contains(target))
            target = null;
          if (target) target.classList.add("dd-target");
        }
        function stop() {
          if (ghost) ghost.parentNode.removeChild(ghost);
          b.classList.remove("dd-moving");
          if (target) target.classList.remove("dd-target");
          (touch ? b : document).removeEventListener(
            touch ? "touchmove" : "mousemove",
            move,
            true
          );
          (touch ? b : document).removeEventListener(
            touch ? "touchend" : "mouseup",
            finish,
            true
          );
          document.removeEventListener("touchcancel", stop, true);
          endDrag = null;
        }
        function finish(event) {
          if (moved) event.preventDefault();
          stop();
          if (moved && target && editing) {
            items.splice(
              Number(target.getAttribute("data-order")),
              0,
              items.splice(index, 1)[0]
            );
            storePage();
          }
        }
        endDrag = stop;
        (touch ? b : document).addEventListener(
          touch ? "touchmove" : "mousemove",
          move,
          true
        );
        (touch ? b : document).addEventListener(
          touch ? "touchend" : "mouseup",
          finish,
          true
        );
        document.addEventListener("touchcancel", stop, true);
      }
      b.setAttribute("data-order", index);
      b.onmousedown = start;
      b.ontouchstart = start;
      b.onclick = function () {
        if (!endDrag) edit(index);
      };
    }
    function edit(index) {
      hideEditor();
      editor.style.display = "block";
      var old = items[index] || {
          id: ground ? "mobiglas" : "v_lights",
          w: 1,
          h: 1,
        },
        ids = Object.keys(catalog)
          .filter(function (id) {
            return !!catalog[id].foot === ground;
          })
          .sort(function (a, b) {
            return (
              (groupOrder[catalog[a].group] || 0) -
                (groupOrder[catalog[b].group] || 0) ||
              catalog[a].label.localeCompare(catalog[b].label)
            );
          });
      var action = pick(
        "Action",
        ids.map(function (id) {
          return [
            id,
            catalog[id].label +
              (catalog[id].guard ? " · HOLD" : "") +
              (available[id] ? "" : " · offline"),
            family(id) ? family(id).label : "",
          ];
        }),
        old.id
      );
      var name = element(element(editor, "label", "", "Label"), "input");
      name.maxLength = 25;
      name.value = old.label || "";
      name.placeholder = catalog[old.id].label;
      action.onchange = function () {
        name.placeholder = catalog[action.value].label;
        name.value = "";
      };
      var width = pick(
        "Width",
        [
          [1, "1 column"],
          [2, "2 columns"],
          [3, "3 columns"],
          [4, "4 columns"],
          [5, "5 columns"],
        ],
        old.w || 1
      );
      var height = pick(
        "Height",
        [
          [1, "1 row"],
          [2, "2 rows"],
          [3, "3 rows"],
        ],
        old.h || 1
      );
      var color = pick(
        "Accent",
        [
          "Auto",
          "cyan",
          "mint",
          "gold",
          "violet",
          "white",
          "coral",
          "blue",
        ].map(function (c) {
          return [c, c];
        }),
        old.color || "Auto"
      );
      var symbol = pick(
        "Icon",
        ["Auto", "None"].concat(Object.keys(glyphs).sort()).map(function (n) {
          return [n, n];
        }),
        old.icon || "Auto"
      );
      var style = pick(
        "Display",
        [
          ["both", "Icon and label"],
          ["large", "Large icon only"],
        ],
        old.style || "both"
      );
      var preview = element(editor, "div", "dd-preview");
      function showPreview() {
        preview.textContent = "";
        var name = catalog[action.value].guard
          ? "Alert"
          : symbol.value === "Auto"
            ? iconFor(action.value)
            : symbol.value;
        editor.querySelector("input").disabled =
          symbol.disabled =
          style.disabled =
            !!catalog[action.value].guard;
        if (name !== "None") icon(preview, name);
        if (
          name === "None" ||
          style.value !== "large" ||
          catalog[action.value].guard
        )
          element(
            preview,
            "span",
            "",
            catalog[action.value].guard
              ? catalog[action.value].label
              : editor.querySelector("input").value ||
                  catalog[action.value].label
          );
      }
      symbol.onchange = style.onchange = name.oninput = showPreview;
      action.addEventListener("change", showPreview);
      showPreview();
      var places = items.map(function (v, i) {
        return [i, i + 1];
      });
      if (index === items.length) places.push([index, index + 1]);
      var position = pick("Order", places, index);
      var buttons = element(editor, "div", "dd-modal-tools");
      button(
        buttons,
        "Save key",
        function () {
          var id = action.value;
          items.splice(index, 1);
          items.splice(Number(position.value), 0, {
            id: id,
            w: Number(width.value),
            h: Number(height.value),
            label: catalog[id].guard ? "" : name.value.trim(),
            color: color.value,
            icon: symbol.value,
            style: style.value,
          });
          storePage();
        },
        "selected"
      );
      if (index < items.length)
        button(buttons, "Remove", function () {
          items.splice(index, 1);
          storePage();
        });
      button(buttons, "Cancel", hideEditor);
      element(
        editor,
        "p",
        "",
        "Guarded keys always show their actual action and require a hold: 1 second for the helmet, 2 seconds for the rest."
      );
    }
    function draw() {
      cancel();
      grid.textContent = "";
      nodes = [];
      var slots = [],
        rows = 0,
        cell = tablet ? 101 : window.innerHeight < 820 ? 58 : 64;
      columns =
        root.clientWidth < 620
          ? 3
          : tablet
            ? 5
            : root.clientWidth >
                (window.matchMedia && matchMedia("(pointer: coarse)").matches
                  ? 960
                  : 1120)
              ? 10
              : page === "Power"
                ? 5
                : 6;
      if (tablet)
        cell = Math.max(
          78,
          Math.min(118, Math.floor((window.innerHeight - 210) / 4))
        );
      if (tablet && document.body.classList.contains("mixed"))
        cell = Math.max(
          58,
          Math.min(64, Math.floor((window.innerHeight - 397) / 4))
        );
      function place(node, w, h) {
        w = Math.min(columns, w || 1);
        h = h || 1;
        var i = 0,
          x,
          y,
          r,
          c,
          fit;
        do {
          y = Math.floor(i / columns);
          x = i % columns;
          fit = x + w <= columns;
          for (r = y; fit && r < y + h; r++)
            for (c = x; c < x + w; c++) if (slots[r * columns + c]) fit = false;
          i++;
        } while (!fit);
        for (r = y; r < y + h; r++)
          for (c = x; c < x + w; c++) slots[r * columns + c] = true;
        rows = Math.max(rows, y + h);
        node.style.left = (100 * x) / columns + "%";
        node.style.top = y * cell + "px";
        node.style.width = (100 * w) / columns + "%";
        node.style.height = h * cell + "px";
      }
      items.forEach(function (item, index) {
        var spec = catalog[item.id];
        if (!spec) return;
        var wrap = element(grid, "div", "dd-cell");
        place(wrap, item.w, item.h);
        var kin = family(item.id),
          guard = guarded(item.id),
          color = guard
            ? "warning"
            : item.color && item.color !== "Auto"
              ? item.color
              : kin
                ? kin.color
                : colors(item.id);
        var b = button(wrap, "", null, "dd-key " + color);
        b.setAttribute("data-action", item.id);
        if (kin) b.setAttribute("data-group", kin.id);
        var label = spec.guard ? named(item.id) : item.label || spec.label;
        b.setAttribute("aria-label", label);
        b.title = spec.label;
        var symbol = guard
          ? "Alert"
          : item.icon && item.icon !== "Auto"
            ? item.icon
            : iconFor(item.id);
        if (glyphs[symbol]) {
          icon(b, symbol);
          b.classList.add("dd-illustrated");
        }
        if (!guard && glyphs[symbol] && item.style === "large")
          b.classList.add("dd-large");
        else
          element(b, "span", "dd-label", label.replace(/ ([+−])$/, "\u00a0$1"));
        var sub = element(b, "span", "dd-sub");
        if (editing) reorder(b, index);
        else bind(b, item.id);
        nodes.push({
          b: b,
          sub: sub,
          id: item.id,
          spec: spec,
          guard: guard,
          label: label,
          num: index + 1,
        });
      });
      // The legend names each group once, in the order the page shows them.
      // The Power page has the live readings there instead.
      legend.textContent = "";
      readings = "";
      var shown = {};
      nodes.forEach(function (n) {
        if (page === "Power") return;
        var kin = family(n.id),
          key = n.guard ? "hold" : kin ? kin.id : "";
        if (!key || shown[key]) return;
        shown[key] = true;
        element(
          legend,
          "span",
          n.guard ? "warning" : kin.color,
          n.guard ? "Hold to confirm" : kin.label
        );
      });
      if (editing && items.length < 60) {
        var extra = element(grid, "div", "dd-cell");
        place(extra, 1, 1);
        button(
          extra,
          "+ Add key",
          function () {
            edit(items.length);
          },
          "dd-key dd-add"
        );
      }
      grid.style.height = rows * cell + "px";
      Object.keys(pageButtons).forEach(function (key) {
        var visible = designer
          ? key !== "Auto"
          : key === "Auto" ||
            ground === (key === "On foot" || key === "Emotes");
        if (key === "Hauling" && tablet) visible = false;
        pageButtons[key].style.display = visible ? "" : "none";
        pageButtons[key].className =
          key === page ? "selected" : key === pin ? "automatic" : "";
      });
      refresh();
    }
    // On or off per system and what is left to launch, readable with the keys
    // locked. The game does not report how the power is split.
    function showReadings(d) {
      var list = [
        ["Weapons", d.weaponsPower],
        ["Engines", d.engines],
        ["Shields", d.shieldPower],
        ["Decoys", d.decoy],
        ["Noise", d.noise],
      ].filter(function (r) {
        return r[1] != null;
      });
      var key = JSON.stringify(list);
      if (key === readings) return;
      readings = key;
      legend.textContent = "";
      list.forEach(function (r) {
        var count = typeof r[1] === "number";
        element(
          legend,
          "span",
          r[1] === false || r[1] === 0 ? "warning" : count ? "mint" : "gold",
          r[0] + " " + (count ? r[1] : r[1] ? "on" : "off")
        );
      });
    }
    function refresh() {
      if (!state) return;
      if (page === "Power") showReadings(current());
      if (designer) {
        arm.style.display = state.control ? "none" : "inline-block";
        change.style.display = "none";
      }
      if (sync && tablet && !designer)
        change.style.display = state.control ? "" : "none";
      var armLabel = !state.control
        ? "Pair controls"
        : armed
          ? "Lock"
          : "Enable keys";
      if (arm.textContent !== armLabel) arm.textContent = armLabel;
      arm.className = armed
        ? "selected"
        : !state.control || ready()
          ? "dd-unlock"
          : "";
      arm.disabled = state.control && !armed && !ready();
      note.className = "dd-note" + (!armed && !editing ? " dd-notice" : "");
      var editLabel = editing ? "Done" : "Edit keys";
      if (change.textContent !== editLabel) change.textContent = editLabel;
      reset.style.display = ship.style.display = editing
        ? "inline-block"
        : "none";
      if (designer) profile.disabled = ground || !sync.ready();
      if (ground || (designer && !modelName())) ship.style.display = "none";
      var scopeLabel = storedShip ? "This ship" : "All ships";
      if (ship.textContent !== scopeLabel) ship.textContent = scopeLabel;
      if (designer && state.control) {
        say(
          "Drag to reorder · Click to edit · " +
            (storedShip ? modelName() : "Shared layout") +
            " · Changes save automatically"
        );
      } else if (!editing && !busy && !press && (!ready() || !armed)) {
        showingStatus = true;
        say(
          !state.control
            ? "View only. Tap Pair controls and enter the CONTROL code from the PC."
            : !ready()
              ? "Controls paused. " +
                (frame.hold ||
                  (frame.data
                    ? "Resume play and close game menus."
                    : "Waiting for the game."))
              : "Keys locked. Tap Enable keys to use the controls."
        );
      } else if (
        showingStatus &&
        !editing &&
        !busy &&
        !press &&
        armed &&
        ready()
      ) {
        say("Controls enabled · " + (frame.mock ? "simulation" : "LIVE"));
        showingStatus = false;
      }
      var d = current();
      // The helmet came off or went on: its key changes between hold and tap.
      if (
        !editing &&
        !press &&
        nodes.some(function (n) {
          return (
            n.guard !== guarded(n.id) ||
            (n.spec.guard && n.label !== named(n.id))
          );
        })
      ) {
        draw();
        return;
      }
      nodes.forEach(function (n) {
        var value = status(d, n.spec.field),
          left = n.spec.count ? d[n.spec.count] : null,
          keys = ((bridged[n.id] && bridged[n.id].keys) || "").replace(
            /(L|R)(?:eft|ight) (\w+) \+ /g,
            "$1 $2+"
          ),
          supported = usable(n.id);
        var line = editing
          ? (tablet ? "Edit · " : "⠿ Drag · ") + n.num
          : !state.control
            ? "View only"
            : !ready()
              ? "Paused"
              : !armed
                ? "Locked"
                : !available[n.id]
                  ? bridged[n.id]
                    ? /No keyboard key/.test(bridged[n.id].reason || "")
                      ? "No key bound"
                      : "Key off"
                    : "Not listed"
                  : !supported
                    ? "Unavailable"
                    : n.guard
                      ? value
                        ? value + " · hold " + holdTime(n.id) / 1000 + "s"
                        : "Hold " + holdTime(n.id) / 1000 + "s · release"
                      : value ||
                        // A key with a modifier needs the whole line.
                        (/\+/.test(keys)
                          ? keys
                          : (left == null ? "Tap" : left + " left") +
                            (keys ? " · " + keys : ""));
        if (line !== n.sub.textContent) n.sub.textContent = line;
        n.b.disabled = !editing && (!armed || !ready() || !supported);
        n.b.classList.toggle(
          "active",
          ["On", "Deployed", "Active", "Locked", "Open", "Free"].indexOf(
            value
          ) >= 0
        );
      });
    }
    function select(force) {
      var d = current(),
        model = onFoot(d) ? d.movement : d.ship || "",
        mode = [model, d.operator, d.mode, d.role].join("/");
      if (designer) {
        if (!sync.ready()) return;
        listProfiles();
        requested = null;
        if (!force && page) return;
        editing = !!state.control;
        ground = pin === "On foot" || pin === "Emotes";
        model = ground ? "" : modelName();
      } else if (ground !== onFoot(d)) {
        ground = onFoot(d);
        pin = read(base + (ground ? "playerPage" : "page"), "Auto");
      }
      if (lastMode !== mode) {
        cancel();
        lastMode = mode;
      }
      if (!designer && lastShip !== model && editing) {
        editing = false;
        hideEditor();
      }
      if ((!ready() && !editing) || lastShip !== model) {
        cancel();
        showingStatus = true;
        lastShip = model;
      }
      if (editing && !force) {
        refresh();
        return;
      }
      storedShip =
        !ground &&
        !!model &&
        (draftModel === model || layoutRead(base + "use." + model, false));
      var key = base + (storedShip ? model + "." : "common."),
        target = pin === "Auto" ? autoPage(d) : pin;
      if (!state.spec.pages[target]) target = "Flight";
      if (!force && page === target && scope === key) {
        refresh();
        return;
      }
      hideEditor();
      scope = key;
      page = target;
      var defaults = state.spec.pages[page].map(function (id) {
        return { id: id, w: 1, h: 1 };
      });
      items = renamed(
        regroup(
          layoutRead(
            scope + page,
            storedShip
              ? layoutRead(base + "common." + page, defaults)
              : defaults
          ),
          defaults
        )
      );
      draw();
    }
    // A saved page may hold a key that has since been replaced, such as the old
    // helmet key. It shows the replacement in the same place.
    function renamed(list) {
      var map = state.spec.renamed || {},
        seen = {};
      return list
        .map(function (item) {
          if (!map[item.id]) return item;
          var copy = {},
            k;
          for (k in item) copy[k] = item[k];
          copy.id = map[item.id];
          return copy;
        })
        .filter(function (item) {
          if (seen[item.id]) return false;
          return (seen[item.id] = true);
        });
    }
    // A saved page that still opens with the retired default, key for key and
    // unedited, was never rearranged: it only gained keys at the end. Show the
    // current default with those keys after it. The saved copy stays as it is
    // until the page is edited.
    function regroup(saved, defaults) {
      var old = state.spec.retired && state.spec.retired[page],
        kept = {},
        i,
        it;
      if (!old || saved.length < old.length) return saved.slice();
      for (i = 0; i < old.length; i++) {
        it = saved[i];
        if (
          it.id !== old[i] ||
          (it.w || 1) !== 1 ||
          (it.h || 1) !== 1 ||
          it.label ||
          (it.color && it.color !== "Auto") ||
          (it.icon && it.icon !== "Auto") ||
          (it.style && it.style !== "both")
        )
          return saved.slice();
      }
      defaults.forEach(function (item) {
        kept[item.id] = true;
      });
      return defaults.concat(
        saved.slice(old.length).filter(function (item) {
          return !kept[item.id];
        })
      );
    }
    function load() {
      if (loading || Date.now() < nextRetry) return;
      loading = true;
      nextRetry = Date.now() + 2000;
      api("/api/deck", null, function (code, res) {
        loading = false;
        if (code !== 200 || !res.spec) return;
        if (!state || !res.control)
          armed = res.control && read(preference, false) === true;
        state = res;
        if (sync) {
          sync.start(state.control);
          configureAlerts();
        }
        catalog = res.spec.catalog;
        groups = {};
        groupOrder = {};
        (res.spec.groups || []).forEach(function (g, i) {
          groups[g.id] = g;
          groupOrder[g.id] = i + 1;
        });
        setKeys(res);
        select(true);
      });
    }
    function setKeys(res) {
      available = {};
      res.available.forEach(function (id) {
        available[id] = true;
      });
      bridged = res.bridge || {};
      keysChecked = Date.now();
    }
    // A key bound in the game turns its deck key on without a reload. Only
    // the availability is read again, so nothing on screen is redrawn.
    function recheckKeys() {
      if (
        !state ||
        loading ||
        busy ||
        press ||
        editing ||
        document.hidden ||
        Date.now() - keysChecked < 6000
      )
        return;
      for (var id in bridged) {
        keysChecked = Date.now();
        api("/api/deck?keys", null, function (code, res) {
          if (code !== 200 || !res.available || !state || press || editing)
            return;
          state.available = res.available;
          state.bridge = res.bridge;
          setKeys(res);
        });
        return;
      }
    }
    [
      "Auto",
      "On foot",
      "Emotes",
      "Flight",
      "SCM",
      "NAV",
      "Mining",
      "Salvage",
      "Scan",
      "Power",
      "Systems",
      "Hauling",
    ].forEach(function (key) {
      pageButtons[key] = button(tabs, key, function () {
        pin = key;
        if (!designer) save(base + (ground ? "playerPage" : "page"), pin);
        if (state) select(true);
      });
    });
    var ship = button(tools, "All ships", function () {
      if (!modelName()) {
        say("Enter a ship to create its profile");
        return;
      }
      draftModel = null;
      layoutWrite(base + "use." + modelName(), !storedShip);
      select(true);
    });
    var reset = button(tools, "Reset", function () {
      if (window.confirm("Restore the " + page + " default keys?")) {
        items = state.spec.pages[page].map(function (id) {
          return { id: id, w: 1, h: 1 };
        });
        storePage();
      }
    });
    var change = button(tools, "Edit keys", function () {
      if (!state || designer) return;
      cancel();
      showingStatus = true;
      editing = !editing;
      select(true);
      if (editing)
        say(
          "Drag to reorder · Tap to edit · " +
            (storedShip ? current().ship : "Shared layout")
        );
    });
    var arm = button(tools, "Enable keys", function () {
      if (!state) return;
      if (!state.control) {
        hideEditor();
        editing = false;
        cancel();
        draw();
        editor.style.display = "block";
        var box = element(editor, "div", "dd-upgrade");
        element(box, "strong", "", "Pair controls");
        element(
          box,
          "p",
          "",
          "Type the 8-digit CONTROL number from the Dogleg window on your gaming PC. The display number only allows viewing."
        );
        var field = element(box, "input");
        field.setAttribute("aria-label", "Control pairing code");
        field.setAttribute("autocapitalize", "none");
        field.setAttribute("autocorrect", "off");
        field.setAttribute("autocomplete", "off");
        field.spellcheck = false;
        field.type = tablet ? "tel" : "password";
        var label = element(box, "label", "remember");
        var remember = element(label, "input");
        remember.type = "checkbox";
        remember.checked = true;
        label.appendChild(
          document.createTextNode(" Remember control access for 180 days")
        );
        label.style.display = location.protocol === "https:" ? "block" : "none";
        var problem = element(box, "p");
        problem.setAttribute("role", "alert");
        var confirm = button(
          box,
          "Confirm control code",
          function () {
            var code = field.value.replace(/[\s\-]/g, "").toLowerCase();
            if (!/^(\d{8}|[a-f0-9]{32})$/.test(code)) {
              problem.textContent = "Enter all 8 digits of the CONTROL number.";
              return;
            }
            confirm.disabled = true;
            api(
              "/pair",
              {
                code: code,
                remember: remember.checked,
                name: tablet ? "iPad" : "Laptop",
              },
              function (s) {
                if (s !== 204) {
                  confirm.disabled = false;
                  problem.textContent =
                    s === 401
                      ? "Code rejected. The codes change at every start: look them up again under Pair a device on the PC."
                      : s === 429
                        ? "Too many wrong codes. Wait 10 minutes and try again."
                        : "Pairing failed. Check the connection.";
                  return;
                }
                field.value = "";
                api("/api/deck", null, function (result, newState) {
                  confirm.disabled = false;
                  if (result !== 200 || !newState.control) {
                    problem.textContent =
                      result === 200
                        ? "That code grants display access only. Use the CONTROL code."
                        : "Cannot verify control access. Check cookies and reload.";
                    return;
                  }
                  state = newState;
                  if (sync) {
                    sync.start(state.control);
                    configureAlerts();
                  }
                  hideEditor();
                  select(true);
                });
              }
            );
          },
          "selected"
        );
        button(box, "Cancel", hideEditor);
        field.focus();
        return;
      }
      if (!armed && !ready()) return;
      if (editing) {
        editing = false;
        select(true);
      }
      setArmed(!armed);
      save(preference, armed);
    });
    hideEditor();
    reset.style.display = ship.style.display = "none";
    function resize() {
      if (state) draw();
    }
    function visibility() {
      if (document.hidden) cancel();
      refresh();
    }
    function syncPreference(event) {
      if (event.key === preference || event.key === null)
        setArmed(read(preference, false) === true);
    }
    window.addEventListener("storage", syncPreference);
    window.addEventListener("blur", cancel);
    window.addEventListener("resize", resize);
    document.addEventListener("visibilitychange", visibility);
    var hadTicket = false;
    function update(next) {
      frame = next;
      lastReceived = Date.now();
      if (!designer && !hadTicket && next.ticket) nextRetry = 0;
      if (
        !state ||
        (!designer && !hadTicket && next.ticket) ||
        (!designer && next.ticket && !state.available.length)
      )
        load();
      hadTicket = !!next.ticket;
      if (!designer) recheckKeys();
      if (state) select(false);
    }
    update.reflow = resize;
    update.cancelPress = cancel;
    update.editing = function () {
      return editing;
    };
    update.dispose = function () {
      if (sync) sync.stop();
      cancel();
      window.removeEventListener("storage", syncPreference);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("resize", resize);
      document.removeEventListener("visibilitychange", visibility);
    };
    return update;
  };
})();

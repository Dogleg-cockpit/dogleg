// What a ship carries, one line for each kind of part, and the way to set one
// right by hand. Shared by the laptop and iOS 9, with the look of
// blueprints.css. Sends only what the player corrects, and nothing to the game.
(function () {
  "use strict";
  var KINDS = {
    WeaponGun: "Gun",
    Missile: "Missile",
    Bomb: "Bomb",
    MissileLauncher: "Missile rack",
    BombLauncher: "Bomb rack",
    Shield: "Shield",
    PowerPlant: "Power plant",
    Cooler: "Cooler",
    QuantumDrive: "Quantum drive",
    JumpDrive: "Jump drive",
    Radar: "Radar",
  };
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function request(method, path, body, done) {
    var x = new XMLHttpRequest();
    x.open(method, path, true);
    x.timeout = 10000;
    if (body) x.setRequestHeader("Content-Type", "application/json");
    x.onload = function () {
      var value = null;
      try {
        value = JSON.parse(x.responseText);
      } catch (ignore) {}
      done(x.status, value);
    };
    x.onerror = x.ontimeout = function () {
      done(0, null);
    };
    x.send(body ? JSON.stringify(body) : null);
  }
  function day(at) {
    var d = new Date(at),
      months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
    return d.getDate() + " " + months[d.getMonth()];
  }
  // How it is known that this part is on the ship.
  function known(slot) {
    return slot.how === "log"
      ? "You put it in, " + day(slot.at)
      : slot.how === "you"
        ? "You said so, " + day(slot.at)
        : "Factory part, not checked";
  }
  // Pick what is really there. `done` gets the new state of all ships.
  function fix(box, ship, slot, done) {
    var button = add(box, "button", "", "Something else is fitted");
    button.type = "button";
    button.onclick = function () {
      button.disabled = true;
      request(
        "GET",
        "/api/fitted/choices?ship=" +
          encodeURIComponent(ship) +
          "&sort=" +
          encodeURIComponent(slot.sort) +
          "&size=" +
          slot.size,
        null,
        function (code, names) {
          button.disabled = false;
          if (code !== 200 || !names) {
            button.textContent = "The list did not load. Try again";
            return;
          }
          button.style.display = "none";
          var field = add(box, "select", "bp-least"),
            bad = add(box, "p", "bp-problem");
          field.setAttribute("aria-label", "What is fitted");
          add(field, "option", "", "Pick what is fitted").value = "";
          if (slot.how === "factory")
            add(field, "option", "", "It is the " + slot.name).value =
              slot.name;
          names.forEach(function (n) {
            if (n !== slot.name) add(field, "option", "", n).value = n;
          });
          field.onchange = function () {
            if (!field.value) return;
            field.disabled = true;
            request(
              "POST",
              "/api/fitted",
              {
                ship: ship,
                sort: slot.sort,
                size: slot.size,
                from: slot.name,
                to: field.value,
              },
              function (code, value) {
                field.disabled = false;
                if (code === 200 && value) done(value);
                else bad.textContent = "Not saved. Try again.";
              }
            );
          };
        }
      );
    };
  }
  // The parts of one ship as a table, with its figures under a row.
  // `control` is whether this display may correct them.
  // `lent` asks for the one a subscriber has for a month, where the player also
  // owns one of the kind.
  function build(root, ship, control, lent) {
    var sort = { by: "", down: false },
      state = null,
      opened = "",
      gone = false,
      timer;
    root.className = "blueprints fitted";
    function partOf(s) {
      return window.DoglegParts.of({ name: s.name });
    }
    function draw() {
      if (gone || !state) return;
      root.textContent = "";
      function by(name) {
        return state.ships.filter(function (s) {
          return s["class"] === name;
        })[0];
      }
      var mine = (lent && by(ship + "#lent")) || by(ship);
      if (!mine || !mine.slots.length) {
        add(root, "p", "", "The game files do not say what goes on this one.");
        return;
      }
      if (mine.open)
        add(
          root,
          "p",
          "bp-problem",
          "Not insured as it is now: " +
            mine.open +
            ". A claim would bring back the old parts."
        );
      if (mine.twice)
        add(
          root,
          "p",
          "",
          "You have two of this kind. The log does not always say which one was changed."
        );
      window.DoglegTable.draw(root, {
        label: "Fitted",
        sort: sort,
        rows: mine.slots,
        opened: opened,
        redraw: draw,
        id: function (s) {
          return [s.sort, s.size, s.name, s.how].join("|");
        },
        mark: function (s) {
          return s.how === "factory" ? "" : "mine";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Part",
            text: function (s) {
              return (s.n > 1 ? s.n + "\u00d7 " : "") + s.name;
            },
            by: function (s) {
              return s.name;
            },
            sub: function (s) {
              return KINDS[s.sort] || s.sort;
            },
          },
          {
            name: "Size",
            text: function (s) {
              return "S" + s.size;
            },
            by: function (s) {
              return s.size;
            },
          },
        ].concat(window.DoglegParts.columns(mine.slots, partOf, { most: 1 }), [
          {
            name: "Known from",
            text: known,
            by: function (s) {
              return s.how + s.at;
            },
            tone: function (s) {
              return s.how === "factory" ? "dim" : "";
            },
          },
        ]),
        detail: function (box, s) {
          var p = partOf(s);
          ((p && p.stats) || []).forEach(function (x) {
            var row = add(box, "div", "bp-line dd-fact");
            add(row, "i", "", x.fact);
            add(row, "span", "", x.text);
          });
          if (control)
            fix(box, mine["class"], s, function (value) {
              state = value;
              opened = "";
              draw();
            });
        },
      });
      add(
        root,
        "p",
        "",
        "Parts you swap at a loadout terminal come from the game's log, which has named them since 18 December 2026. A part swapped before that shows as the factory one until you set it right or swap it again."
      );
    }
    function load() {
      request("GET", "/api/fitted", null, function (code, value) {
        if (gone) return;
        if (code === 200 && value) {
          // A redraw would close a list that is open.
          var at = document.activeElement;
          if (state && at && at.tagName === "SELECT" && root.contains(at))
            return;
          if (JSON.stringify(value) === JSON.stringify(state)) return;
          state = value;
          draw();
        } else if (!state)
          root.textContent = "The parts did not load. Trying again.";
      });
    }
    window.DoglegParts.load(draw);
    load();
    timer = setInterval(load, 8000);
    return function () {
      gone = true;
      clearInterval(timer);
      root.textContent = "";
    };
  }
  window.DoglegFitted = { build: build, fix: fix, known: known };
})();

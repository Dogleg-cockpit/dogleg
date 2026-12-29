// Mining tools shared by the laptop drawer and iOS 9. Sends no game commands.
(function () {
  "use strict";
  function times(factor) {
    return 1 + (factor || 0) / 100;
  }
  // Which rocks add up to a scan number. A cluster shows the sum of its rocks,
  // so the number is one rock's signature times how many there are.
  function scan(table, number) {
    var hits = [];
    function check(rock, signature, small, sizes) {
      var count = signature ? number / signature : 0;
      if (!count || count !== Math.floor(count) || count > 12) return;
      hits.push({
        id: rock.id,
        name: rock.name,
        rarity: rock.rarity || "",
        count: count,
        small: small,
        usual: !sizes || sizes.indexOf(count) >= 0,
      });
    }
    table.rocks.forEach(function (rock) {
      var cluster = table.clusters[rock.rarity],
        sizes = cluster.sizes.slice();
      if (cluster.chance < 100) sizes.push(1);
      check(rock, rock.signature, false, sizes);
      check(rock, rock.small, true, sizes);
    });
    table.gems.forEach(function (gem) {
      check(gem, gem.signature, false, null);
    });
    function rank(h) {
      return (h.usual ? 0 : 100) + (h.small ? 50 : 0) + h.count;
    }
    hits.sort(function (a, b) {
      return rank(a) - rank(b);
    });
    return hits;
  }
  // The closest rock when nothing fits, for a digit read wrong.
  function near(table, number) {
    var best = null;
    table.rocks.forEach(function (rock) {
      for (var n = 1; n <= 6; n++) {
        var total = rock.signature * n,
          off = Math.abs(number - total);
        if (!best || off < best.off)
          best = { name: rock.name, count: n, total: total, off: off };
      }
    });
    return best;
  }
  // The rock sheds energy with its mass, and its resistance takes a share of
  // the beam. The laser has to bring in at least what the rock loses.
  function power(table, setup) {
    var lift = 1,
      ease = times(setup.laser.resistance),
      shown = setup.resistance / 100,
      gadget = times(setup.gadget && setup.gadget.resistance);
    setup.modules.forEach(function (m) {
      lift *= m.power == null ? 1 : m.power;
      ease *= times(m.resistance);
    });
    function need(resistance) {
      return resistance >= 1
        ? Infinity
        : (setup.mass * table.decayPerMass) / (1 - resistance);
    }
    // The panel shows the resistance with the player's gear applied, or the
    // rock's own when the gear is not in play.
    var own = setup.applied ? shown / (ease * gadget) : shown,
      real = setup.applied ? shown : shown * ease * gadget,
      most = setup.laser.power * lift * setup.count,
      needed = need(real);
    return {
      needed: needed,
      most: most,
      share: needed / most,
      // One laser cannot go below this, so a light rock keeps charging.
      least: setup.laser.least / setup.count,
      resistance: real,
      others: table.lasers.map(function (l) {
        return {
          laser: l,
          share:
            need(own * times(l.resistance) * gadget) / (l.power * setup.count),
        };
      }),
    };
  }
  function clock(seconds) {
    var h = Math.floor(seconds / 3600),
      m = Math.floor((seconds % 3600) / 60),
      s = Math.floor(seconds % 60);
    function two(n) {
      return (n < 10 ? "0" : "") + n;
    }
    return h ? h + "h " + two(m) + "m" : m + ":" + two(s);
  }
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function request(path, body, done) {
    var x = new XMLHttpRequest();
    x.open(body ? "POST" : "GET", path, true);
    x.timeout = 4000;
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
    if (body) x.setRequestHeader("Content-Type", "application/json");
    x.send(body ? JSON.stringify(body) : null);
  }
  // One list of refinery timers for the whole page: the open tools and the
  // count on the Mining button both hear every answer, so a change made here
  // shows in both at once and one made on another display within seconds.
  var hearers = [],
    saves = 0,
    asking = null;
  function tell(value) {
    hearers.slice().forEach(function (hear) {
      hear(value);
    });
  }
  function look() {
    if (document.hidden) return;
    var before = saves;
    request("/api/mining", null, function (code, value) {
      // Asked before a change was saved, it may still hold the old timers.
      if (code === 200 && value && before === saves) tell(value);
    });
  }
  function save(body, done) {
    request("/api/mining", body, function (code, value) {
      if (code === 200 && value) {
        saves++;
        tell(value);
      }
      done(code);
    });
  }
  function listen(hear) {
    hearers.push(hear);
    look();
    if (!asking) asking = setInterval(look, 4000);
    return function () {
      hearers = hearers.filter(function (h) {
        return h !== hear;
      });
      if (hearers.length) return;
      clearInterval(asking);
      asking = null;
    };
  }
  function number(text) {
    var n = parseFloat(String(text).replace(/[^0-9.]/g, ""));
    return isFinite(n) ? n : 0;
  }
  function percent(n) {
    return Math.round(n * 100) + "%";
  }
  function read() {
    try {
      return JSON.parse(localStorage.getItem("dd.mining")) || {};
    } catch (ignore) {
      return {};
    }
  }
  function byId(list, id) {
    for (var i = 0; i < list.length; i++) if (list[i].id === id) return list[i];
    return null;
  }
  function field(parent, label, cls) {
    var input = add(add(parent, "label", cls, label), "input");
    input.type = "tel";
    input.setAttribute("autocomplete", "off");
    input.setAttribute("aria-label", label);
    input.maxLength = 9;
    return input;
  }
  // Each option is [value, text, group].
  function choose(parent, label, options, value) {
    var select = add(add(parent, "label", "", label), "select"),
      groups = {};
    select.setAttribute("aria-label", label);
    options.forEach(function (o) {
      var home = select;
      if (o[2]) {
        home = groups[o[2]];
        if (!home) {
          home = groups[o[2]] = add(select, "optgroup");
          home.label = o[2];
        }
      }
      add(home, "option", "", o[1]).value = o[0];
    });
    select.value = value;
    if (select.selectedIndex < 0) select.selectedIndex = 0;
    return select;
  }
  var fieldNames = {
    aaronhalo: "Mining bases around the planets",
    nyx_glaciemring: "Glaciem Ring",
    nyx_keegerbelt: "Keeger Belt",
    pyro_deepspaceasteroids: "Asteroid clusters",
    stanton2c_belt: "Ring of Yela",
  };
  // Dozens of mining bases and clusters are counted, not listed.
  function placeList(places) {
    var kinds = {},
      out = [];
    places.forEach(function (name) {
      var kind = (name.match(/^(RMB-|Mining Base|Cluster|QV Breaker)/) ||
        [])[0];
      if (!kind) out.push(name);
      else (kinds[kind] = kinds[kind] || []).push(name);
    });
    for (var kind in kinds)
      if (kinds[kind].length < 4) out = out.concat(kinds[kind]);
      else
        out.push(
          kinds[kind].length + " markers such as " + kinds[kind].slice(-1)[0]
        );
    return out.join(", ");
  }
  function title(word) {
    return word.charAt(0).toUpperCase() + word.slice(1);
  }
  // Where an ore is, and the countdown to the Aaron Halo, which has no marker.
  function find(root, saved, store) {
    var box = add(root, "section", "find"),
      table = null,
      control = false,
      plan = null,
      gone = false,
      timer = 0;
    add(box, "h3", "", "Find ore");
    var picks = add(box, "div", "gear"),
      list = add(box, "div"),
      jump = add(box, "div", "halo-jump"),
      ore,
      from;
    function name(id) {
      var p = byId(table.places, id);
      return p ? p.name : id;
    }
    function far(km) {
      return (km / 1e6).toFixed(1) + " Gm";
    }
    function show() {
      list.textContent = "";
      var rows = [];
      function offer(title, detail, ores) {
        ores.forEach(function (o) {
          if (o[0] === ore.value)
            rows.push({ title: title, detail: detail, share: o[1] });
        });
      }
      offer(
        "Aaron Halo",
        "Stanton \u00b7 no marker, use the countdown below",
        table.halo.ores
      );
      table.spots.forEach(function (s) {
        var where = placeList(s.places),
          own = fieldNames[s.id];
        offer(
          own || where,
          s.system +
            " \u00b7 " +
            (own ? "jump to " + where : "jump straight to the marker"),
          s.ores
        );
      });
      rows.sort(function (a, b) {
        return b.share - a.share;
      });
      rows.forEach(function (r) {
        var row = add(list, "div", "ore-at");
        add(row, "strong", "", Math.round(r.share) + "%");
        add(row, "b", "", r.title);
        add(row, "small", "", r.detail);
      });
      add(
        list,
        "p",
        "",
        "The share of ship-size rocks there that hold it, from the game files. Rocks on moons and planets are not listed."
      );
    }
    function showJump() {
      jump.textContent = "";
      add(jump, "h4", "", "Exit in the Aaron Halo");
      if (plan && plan.plan) {
        var route = (table.routes[plan.plan.from] || []).filter(function (r) {
            return r.to === plan.plan.to;
          })[0],
          row = add(jump, "div", "ore-at set");
        if (control) {
          var stop = add(row, "button", "", "Cancel");
          stop.type = "button";
          stop.onclick = function () {
            send({ op: "clear" });
          };
        }
        add(row, "b", "", name(plan.plan.from) + " to " + name(plan.plan.to));
        add(
          row,
          "small",
          "",
          "Start this jump as usual. The count begins ten seconds before, and \u201cExit now\u201d is the moment to switch the quantum drive off" +
            (route ? ", with " + far(route.left) + " left" : "") +
            "."
        );
        return;
      }
      if (plan && plan.last)
        add(jump, "p", plan.last.good ? "good" : "warn", plan.last.text + ".");
      if (!control) {
        add(jump, "p", "", "Pair this display for controls to set a jump.");
        return;
      }
      var routes = table.routes[from.value] || [];
      add(
        jump,
        "p",
        "",
        routes.length
          ? "Pick where to jump to. The longer the way through the densest band, the easier the exit."
          : "No good jump from here. Start from another place."
      );
      routes.forEach(function (r) {
        var button = add(jump, "button", "route");
        button.type = "button";
        add(button, "b", "", name(r.to));
        // The fastest and slowest cruise in the recordings.
        add(
          button,
          "small",
          "",
          far(r.length) +
            " \u00b7 " +
            (r.stay / 300000).toFixed(1) +
            " to " +
            (r.stay / 160000).toFixed(1) +
            " s in the band"
        );
        button.onclick = function () {
          send({ op: "set", from: from.value, to: r.to });
        };
      });
    }
    var drawn = "";
    function take(code, value) {
      if (gone || code !== 200 || !value) return;
      plan = value;
      control = !!value.control;
      var key = JSON.stringify([value.plan, value.last, control]);
      if (key === drawn) return;
      drawn = key;
      showJump();
    }
    function send(body) {
      request("/api/exit", body, function (code, value) {
        if (code !== 200 && !gone)
          add(jump, "p", "warn", "Not saved. Check the connection.");
        take(code, value);
      });
    }
    function poll() {
      if (!document.hidden) request("/api/exit", null, take);
    }
    function load() {
      request("/api/exit/table", null, function (code, value) {
        if (gone) return;
        if (code !== 200 || !value) {
          timer = setTimeout(load, 3000);
          return;
        }
        table = value;
        var ores = {};
        table.spots.concat([table.halo]).forEach(function (s) {
          s.ores.forEach(function (o) {
            ores[o[0]] = true;
          });
        });
        ore = choose(
          picks,
          "Ore",
          Object.keys(ores)
            .sort()
            .map(function (o) {
              return [o, title(o)];
            }),
          saved.ore || "quantainium"
        );
        from = choose(
          picks,
          "Jump to the halo from",
          table.places
            .filter(function (p) {
              return (table.routes[p.id] || []).length;
            })
            .map(function (p) {
              return [p.id, p.name];
            }),
          saved.from || "stanton2_l1"
        );
        ore.onchange = function () {
          saved.ore = ore.value;
          store();
          show();
        };
        from.onchange = function () {
          saved.from = from.value;
          store();
          showJump();
        };
        show();
        poll();
        timer = setInterval(poll, 4000);
      });
    }
    load();
    return function () {
      gone = true;
      clearTimeout(timer);
      clearInterval(timer);
    };
  }
  function build(root) {
    var table = null,
      orders = [],
      fetched = 0,
      gone = false,
      saved = read(),
      timers = [];
    root.className = "mining";

    // Without the game's tables the refinery timers are all there is.
    var rocks = DoglegVersion.offers("rocks"),
      stopFind = rocks ? find(root, saved, store) : function () {};

    var scanBox = add(root, "section");
    add(scanBox, "h3", "", "Scan number");
    var signal = field(scanBox, "Number on the scanner", "big"),
      found = add(scanBox, "div", "found");
    function showScan() {
      found.textContent = "";
      if (!table) return;
      var value = number(signal.value);
      if (!value) {
        add(found, "p", "", "Type the number your ship shows for a deposit.");
        return;
      }
      var hits = scan(table, value);
      hits.forEach(function (h) {
        var row = add(found, "div", "hit" + (h.usual ? "" : " odd"));
        add(row, "strong", "", "× " + h.count);
        add(row, "b", "", h.name);
        add(
          row,
          "small",
          "",
          (h.rarity || "every gem shows the same number") +
            (h.small ? " · small rocks" : "") +
            (h.usual ? "" : " · unusual cluster size")
        );
      });
      if (!hits.length && value >= 1000) {
        var close = near(table, value);
        add(
          found,
          "p",
          "",
          "No single kind of rock adds up to this. The closest is " +
            close.name +
            " × " +
            close.count +
            " at " +
            close.total +
            "."
        );
      }
    }
    var pending = 0;
    signal.oninput = function () {
      showScan();
      // A finished number also goes over the game, where the pilot looks.
      clearTimeout(pending);
      var value = number(signal.value);
      if (!table || !window.DoglegOverlay) return;
      var hits = scan(table, value);
      if (hits.length && hits[0].usual)
        pending = setTimeout(function () {
          window.DoglegOverlay.scan(value);
        }, 500);
    };

    var breakBox = add(root, "section");
    add(breakBox, "h3", "", "Can I break it?");
    var pair = add(breakBox, "div", "pair"),
      mass = field(pair, "Mass"),
      resistance = field(pair, "Resistance %"),
      verdict = add(breakBox, "div", "verdict"),
      gear = add(breakBox, "div", "gear"),
      others = add(breakBox, "div"),
      picks = {};
    function store() {
      if (picks.laser) {
        saved.laser = picks.laser.value;
        saved.count = picks.count.value;
        saved.gadget = picks.gadget.value;
        saved.shown = picks.shown.value;
        saved.modules = picks.modules.map(function (m) {
          return m.value;
        });
      }
      try {
        localStorage.setItem("dd.mining", JSON.stringify(saved));
      } catch (ignore) {}
    }
    function showGear() {
      gear.textContent = "";
      picks.laser = choose(
        gear,
        "Laser",
        table.lasers.map(function (l) {
          return [l.id, l.name, "Size " + l.size];
        }),
        saved.laser || "shin_hofstede_s1"
      );
      picks.count = choose(
        gear,
        "Lasers on it",
        [
          ["1", "1"],
          ["2", "2 the same"],
          ["3", "3 the same"],
        ],
        saved.count || "1"
      );
      var slots = byId(table.lasers, picks.laser.value).slots,
        modules = [["", "None"]].concat(
          table.modules.map(function (m) {
            return [
              m.id,
              m.name + (m.active ? " · " + m.seconds + " s" : ""),
              m.active ? "Active, while it runs" : "Passive",
            ];
          })
        );
      picks.modules = [];
      for (var i = 0; i < slots; i++)
        picks.modules.push(
          choose(
            gear,
            "Module " + (i + 1),
            modules,
            (saved.modules || [])[i] || ""
          )
        );
      picks.gadget = choose(
        gear,
        "Gadget on it",
        [["", "None"]].concat(
          table.gadgets.map(function (g) {
            return [g.id, g.name];
          })
        ),
        saved.gadget || ""
      );
      picks.shown = choose(
        gear,
        "Resistance is",
        [
          ["applied", "With my gear applied"],
          ["own", "The rock's own"],
        ],
        saved.shown || "applied"
      );
      picks.laser.onchange = function () {
        store();
        showGear();
      };
      [picks.count, picks.gadget, picks.shown]
        .concat(picks.modules)
        .forEach(function (s) {
          s.onchange = function () {
            store();
            showBreak();
          };
        });
      showBreak();
    }
    function showBreak() {
      verdict.textContent = others.textContent = "";
      if (!table) return;
      var weight = number(mass.value);
      if (!weight) {
        add(
          verdict,
          "p",
          "",
          "Type the mass and resistance from the rock's scan."
        );
        return;
      }
      var setup = {
          mass: weight,
          resistance: number(resistance.value),
          applied: picks.shown.value === "applied",
          laser: byId(table.lasers, picks.laser.value),
          count: Number(picks.count.value),
          gadget: byId(table.gadgets, picks.gadget.value),
          modules: picks.modules
            .map(function (m) {
              return byId(table.modules, m.value);
            })
            .filter(Boolean),
        },
        r = power(table, setup),
        tone = r.share > 1 ? "no" : r.share > 0.9 ? "tight" : "yes",
        title = add(
          verdict,
          "strong",
          tone,
          { no: "Too weak", tight: "Barely", yes: "Yes" }[tone]
        );
      title.setAttribute("role", "status");
      add(add(verdict, "i", "bar " + tone), "u").style.width =
        Math.min(100, r.share * 100) + "%";
      add(
        verdict,
        "p",
        "",
        r.share === Infinity
          ? "At this resistance no laser gets through."
          : (tone === "no"
              ? "It needs " + percent(r.share) + " of what this setup has. "
              : "It holds at about " + percent(r.share) + " throttle. ") +
              "Stay within " +
              setup.laser.range +
              " m for full power."
      );
      if (r.share < r.least)
        add(
          verdict,
          "p",
          "warn",
          "Lowest throttle is " +
            percent(r.least) +
            ", so this rock keeps charging. Back off or tap the beam."
        );
      // The same rock with each bare laser, to see what would do it.
      add(others, "h4", "", "Bare lasers, same rock");
      r.others
        .filter(function (o) {
          return o.laser.size === setup.laser.size && o.share < Infinity;
        })
        .sort(function (a, b) {
          return a.share - b.share;
        })
        .forEach(function (o) {
          add(
            others,
            "span",
            "other " + (o.share > 1 ? "no" : "yes"),
            o.laser.name + " " + percent(o.share)
          );
        });
    }
    mass.oninput = resistance.oninput = showBreak;

    if (!rocks) scanBox.style.display = breakBox.style.display = "none";

    var refineBox = add(root, "section");
    add(refineBox, "h3", "", "Refinery timers");
    var form = add(refineBox, "form"),
      where = field(form, "Where"),
      long = add(form, "div", "pair"),
      hours = field(long, "Hours"),
      minutes = field(long, "Minutes"),
      start = add(form, "button", "", "Start timer"),
      problem = add(refineBox, "p", "warn"),
      list = add(refineBox, "div"),
      clocks = [],
      drawn = "";
    where.type = "text";
    where.maxLength = 40;
    start.type = "submit";
    problem.setAttribute("role", "alert");
    form.onsubmit = function (e) {
      e.preventDefault();
      var total = Math.round(number(hours.value) * 60 + number(minutes.value));
      if (!total) {
        problem.textContent = "Type how long the terminal says it takes.";
        return;
      }
      start.disabled = true;
      send({ op: "add", place: where.value, minutes: total }, function (ok) {
        start.disabled = false;
        if (ok) where.value = hours.value = minutes.value = "";
      });
    };
    function send(body, done) {
      save(body, function (code) {
        problem.textContent =
          code === 200
            ? ""
            : {
                403: "Pair this display for controls to change timers.",
                409: "Twenty timers is the most. Remove one first.",
                400: "A timer runs up to seven days.",
              }[code] || "Not saved. Check the connection.";
        if (done) done(code === 200);
      });
    }
    function take(value) {
      if (gone) return;
      orders = value.orders || [];
      fetched = Date.now();
      var control = !!value.control,
        key = JSON.stringify([
          orders.map(function (o) {
            return [o.id, o.place];
          }),
          value.done,
          control,
        ]);
      if (key !== drawn) {
        drawn = key;
        form.style.display = control ? "" : "none";
        list.textContent = "";
        clocks = orders.map(function (o) {
          var row = add(list, "div", "order-row"),
            name = o.place || "Refinery order";
          if (control) {
            var drop = add(row, "button", "", "Remove");
            drop.type = "button";
            drop.setAttribute("aria-label", "Remove " + name);
            drop.onclick = function () {
              send({ op: "remove", id: o.id });
            };
          }
          add(row, "span", "", name);
          return add(row, "b");
        });
        if (!orders.length)
          add(
            list,
            "p",
            "",
            control
              ? "Set a timer when you hand ore in. It shows on both displays."
              : "No timers. Pair this display for controls to add one."
          );
        (value.done || []).forEach(function (d, i) {
          if (!i) add(list, "h4", "", "The game reported ready");
          add(list, "div", "order-row done", d.text);
        });
      }
      tick();
    }
    function tick() {
      var passed = (Date.now() - fetched) / 1000;
      orders.forEach(function (o, i) {
        var left = Math.max(0, o.left - passed),
          text = left ? clock(left) : "Ready";
        if (!clocks[i] || clocks[i].textContent === text) return;
        clocks[i].textContent = text;
        clocks[i].className = left ? "" : "ready";
      });
    }
    var note = add(root, "p", "source");
    function loadTable() {
      request("/api/mining/table", null, function (code, value) {
        if (gone) return;
        if (code !== 200 || !value) {
          timers.push(setTimeout(loadTable, 3000));
          return;
        }
        table = value;
        note.textContent =
          "Numbers come from the game files, build " +
          table.version +
          ". The game sends no rock readings, so you type them. Throttle is an estimate.";
        showScan();
        showGear();
      });
    }
    if (rocks) loadTable();
    var deaf = listen(take);
    timers.push(setInterval(tick, 1000));
    var over = window.DoglegOverlay ? window.DoglegOverlay.build(root) : null;
    return function () {
      gone = true;
      deaf();
      stopFind();
      clearTimeout(pending);
      if (over) over();
      timers.forEach(clearTimeout);
      timers.forEach(clearInterval);
      root.textContent = "";
    };
  }
  // How many timers have run out, for the button that opens the tools.
  function watch(changed) {
    var last = -1;
    return listen(function (value) {
      var ready = value.orders.filter(function (o) {
        return !o.left;
      }).length;
      if (ready !== last) changed((last = ready));
    });
  }
  window.DoglegMining = {
    build: build,
    watch: watch,
    scan: scan,
    near: near,
    power: power,
    clock: clock,
  };
})();

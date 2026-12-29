// The shopping list: missiles, guns and components for the ships picked in
// Hangar, what is still to buy, where it is sold and what was bought for whom.
// Shared by the laptop and iOS 9. Uses the look of blueprints.css. The game
// does not say what a ship carries now, so the player says how many he wants.
(function () {
  "use strict";
  var DAY = 86400000,
    // Shops change with a patch, so an older report says less about now.
    OLD = 45 * DAY,
    // Offers named in an item's details.
    OFFERS = 12,
    VIEWS = [
      ["buy", "To buy"],
      ["ships", "By ship"],
      ["where", "Where to go"],
      ["bought", "Bought"],
    ],
    KINDS = {
      Missile: "Missile",
      GroundMissile: "Ground missile",
      Bomb: "Bomb",
      WeaponGun: "Gun",
      Shield: "Shield",
      PowerPlant: "Power plant",
      Cooler: "Cooler",
      QuantumDrive: "Quantum drive",
      JumpDrive: "Jump drive",
      Radar: "Radar",
      MissileLauncher: "Missile rack",
      BombLauncher: "Bomb rack",
    };
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function button(parent, cls, text, press) {
    var b = add(parent, "button", cls, text);
    b.type = "button";
    b.onclick = press;
    return b;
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
  function money(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ",");
  }
  function ago(ms) {
    var hours = Math.max(0, Math.floor(ms / 3600000)),
      days = Math.floor(hours / 24);
    if (days) return days + (days === 1 ? " day ago" : " days ago");
    return hours ? hours + (hours === 1 ? " hour ago" : " hours ago") : "now";
  }
  function kind(sort) {
    return KINDS[sort] || sort;
  }
  function called(p) {
    return p.name + ", " + p.system;
  }
  function find(list, test) {
    for (var i = 0; i < list.length; i++) if (test(list[i])) return list[i];
    return null;
  }
  // An item's offer at one place, or the cheapest anywhere.
  function offer(item, place) {
    if (!item) return null;
    return place == null
      ? item.offers[0] || null
      : find(item.offers, function (o) {
          return o[0] === place;
        });
  }
  // The lines of all ships, joined where they want the same thing.
  function join(lines) {
    var rows = [],
      by = {};
    lines.forEach(function (l) {
      var id = l.sort + "|" + l.size + "|" + l.item,
        row = by[id];
      if (!row) {
        row = by[id] = {
          id: id,
          sort: l.sort,
          size: l.size,
          item: l.item,
          n: 0,
          bought: 0,
          stored: 0,
          left: 0,
          lines: [],
        };
        rows.push(row);
      }
      ["n", "bought", "stored", "left"].forEach(function (k) {
        row[k] += l[k];
      });
      row.lines.push(l);
    });
    return rows;
  }
  // What a place sells of the list. A missile it lacks can be another of the
  // same size there: the same kind of seeker first, then the cheapest. The
  // server picks by the same rule.
  function covers(rows, items, place) {
    var out = { exact: 0, swapped: 0, missing: [], cost: 0, at: 0, list: [] };
    rows.forEach(function (r) {
      if (!r.left) return;
      var want = items[r.item],
        got = offer(want, place),
        name = r.item;
      if (got) out.exact++;
      else if (/Missile|Bomb/.test(r.sort) && !/Launcher/.test(r.sort)) {
        var best = null;
        Object.keys(items).forEach(function (n) {
          var i = items[n],
            o = i.sort === r.sort && i.size === r.size && offer(i, place);
          if (!o) return;
          var key = [want && i.seeks === want.seeks ? 0 : 1, o[2]];
          if (
            !best ||
            key[0] < best.key[0] ||
            (key[0] === best.key[0] && key[1] < best.key[1])
          )
            best = { key: key, offer: o, name: n };
        });
        if (best) {
          got = best.offer;
          name = best.name;
          out.swapped++;
        }
      }
      if (!got) {
        out.missing.push(r.item);
        return;
      }
      out.cost += got[2] * r.left;
      out.at = out.at ? Math.min(out.at, got[3]) : got[3];
      out.list.push({
        item: name,
        instead: name !== r.item,
        n: r.left,
        offer: got,
      });
    });
    return out;
  }
  // `close` is given on the tablet, whose header has the button for it.
  // `side` is where a row's details go on a wide screen.
  function build(root, close, side) {
    var sorts = {
        buy: { by: "", down: false },
        where: { by: "", down: false },
        bought: { by: "When", down: true },
      },
      hold = {},
      state = null,
      items = {},
      gone = false,
      opened = "",
      tab = "buy",
      last = "",
      turn = 0,
      queue = [],
      sending = false,
      loaded = 0,
      chosen = "";
    try {
      chosen = window.localStorage.getItem("dogleg-outfit-shop") || "";
    } catch (ignore) {}
    root.className = "blueprints outfit";
    if (side) side.className = "blueprints outfit bp-side";
    var bar = add(root, "div", "bp-tabs"),
      tabs = VIEWS.map(function (v) {
        return button(bar, "", v[1], function () {
          tab = v[0];
          opened = "";
          draw();
        });
      });
    var problem = add(root, "p", "bp-problem"),
      note = add(root, "p", "bp-note"),
      ships = add(root, "div", "of-ships"),
      sum = add(root, "p", "of-sum"),
      about = add(root, "p", "bp-note"),
      shop = add(root, "select", "of-shop"),
      list = add(root, "div", "bp-list"),
      foot = add(root, "div", "");
    problem.setAttribute("role", "status");
    ships.setAttribute("role", "group");
    ships.setAttribute("aria-label", "Ships to buy for");
    shop.setAttribute("aria-label", "Shop");
    var check = add(foot, "label", "of-check"),
      own = add(check, "input", "");
    own.type = "checkbox";
    add(check, "span", "", "Count what is in my storage");
    own.onchange = function () {
      send({ op: "own", on: own.checked });
    };
    button(
      add(foot, "div", "bp-tabs"),
      "of-clear",
      "Start a new list",
      function () {
        if (
          window.confirm(
            "Clear the shopping list? What you bought stays with its ships."
          )
        )
          send({ op: "clear" });
      }
    );
    add(
      root,
      "p",
      "",
      "How many a ship takes is what it is sold with, from the game files. The game does not say what is fitted now, so set the numbers to what you are missing. Prices and stock are reported by players and come from UEX (uexcorp.space), so a shop can differ. Purchases are seen while Dogleg runs."
    );
    shop.onchange = function () {
      choose(shop.value);
      draw();
    };
    function choose(name) {
      chosen = name;
      try {
        window.localStorage.setItem("dogleg-outfit-shop", name);
      } catch (ignore) {}
    }
    function place() {
      for (var i = 0; i < state.places.length; i++)
        if (called(state.places[i]) === chosen) return i;
      return null;
    }
    function named(id) {
      var s = find(state.ships, function (s) {
        return s.id === id;
      });
      return s ? s.name : "Removed ship";
    }
    // Changes go one after the other, so quick presses end on the last one.
    function send(edit) {
      queue.push(edit);
      turn++;
      next();
    }
    function next() {
      if (sending || !queue.length || gone) return;
      sending = true;
      request("POST", "/api/outfit", queue.shift(), function (code, v) {
        sending = false;
        if (gone) return;
        if (code === 200 && v) {
          if (!queue.length) take(v, true);
        } else {
          last = "";
          problem.textContent = "That was not saved. Try again.";
          poll();
        }
        next();
      });
    }
    function take(v, now) {
      var at = document.activeElement;
      // A redraw would close a list that is open, or drop what is typed.
      if (
        !now &&
        at &&
        root.contains(at) &&
        /^(INPUT|SELECT)$/.test(at.tagName)
      )
        return;
      loaded = Date.now();
      last = v.mark;
      state = v;
      items = {};
      v.items.forEach(function (i) {
        items[i.name] = i;
      });
      problem.textContent = "";
      draw();
    }
    function line(box, amount, name, small, cls) {
      var row = add(box, "div", "bp-buyer" + (cls || ""));
      add(row, "em", "", amount);
      add(row, "b", "", name);
      if (small) add(row, "small", "", small);
    }
    function pickShop(name) {
      choose(name);
      tab = "buy";
      opened = "";
      draw();
    }
    function buyDetail(box, r, now) {
      var item = items[r.item];
      add(box, "h3", "", r.item);
      add(
        box,
        "p",
        "",
        [
          kind(r.sort),
          "size " + r.size,
          item && item.seeks,
          item && item["class"],
          item && item.grade && "grade " + item.grade,
        ]
          .filter(Boolean)
          .join(" · ")
      );
      var part = partOf(r);
      if (part)
        part.stats.forEach(function (s) {
          line(box, s.text, s.fact);
        });
      add(box, "h4", "", "For");
      r.lines.forEach(function (l) {
        line(
          box,
          l.left ? l.left + " to buy" : "Done",
          named(l.ship),
          [
            l.n + " wanted",
            l.stored && l.stored + " in storage",
            l.bought && l.bought + " bought",
          ]
            .filter(Boolean)
            .join(" · ")
        );
      });
      add(box, "h4", "", "Sold at");
      if (!item || !item.offers.length)
        add(box, "p", "", "No place is known to sell it.");
      else {
        item.offers.slice(0, OFFERS).forEach(function (o) {
          line(
            box,
            money(o[2]),
            called(state.places[o[0]]),
            [o[1], "reported " + ago(now - o[3])].filter(Boolean).join(" · "),
            now - o[3] > OLD ? " old" : ""
          );
        });
        if (item.offers.length > OFFERS)
          add(
            box,
            "p",
            "",
            "And " + (item.offers.length - OFFERS) + " more places."
          );
      }
    }
    // What the files say of the item, with the list's own type and grade.
    function partOf(r) {
      var i = items[r.item],
        p = window.DoglegParts.of({ name: r.item });
      if (!i && !p) return null;
      return {
        kind: kind(r.sort),
        sort: p ? p.sort : kind(r.sort),
        type: (i && i["class"]) || (p && p.type) || "",
        grade: (i && i.grade) || (p && p.grade) || "",
        stats: p ? p.stats : [],
      };
    }
    function drawBuy(rows, at, now) {
      var cols = window.DoglegParts.columns(rows, partOf, {
        most: side ? 3 : 2,
        narrow: 1,
      });
      window.DoglegTable.draw(list, {
        label: "To buy",
        sort: sorts.buy,
        rows: rows,
        opened: opened,
        side: side,
        hint: "Pick an item for the ships it is for and every place that sells it.",
        redraw: draw,
        id: function (r) {
          return r.id;
        },
        mark: function (r) {
          return r.left ? "" : "mine";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        detail: function (box, r) {
          buyDetail(box, r, now);
        },
        columns: [
          {
            name: "Item",
            text: function (r) {
              return r.item;
            },
            by: function (r) {
              return r.item;
            },
            sub: function (r) {
              var i = items[r.item];
              return [
                kind(r.sort),
                i && i.seeks,
                r.lines
                  .map(function (l) {
                    return named(l.ship);
                  })
                  .join(", "),
              ]
                .filter(Boolean)
                .join(" · ");
            },
          },
          {
            name: "Size",
            number: true,
            text: function (r) {
              return "S" + r.size;
            },
            by: function (r) {
              return r.size;
            },
          },
        ].concat(cols, [
          {
            name: "Want",
            number: true,
            text: function (r) {
              return String(r.n);
            },
            by: function (r) {
              return r.n;
            },
          },
          {
            name: "Have",
            number: true,
            text: function (r) {
              return String(r.stored + r.bought);
            },
            by: function (r) {
              return r.stored + r.bought;
            },
          },
          {
            name: "Buy",
            number: true,
            text: function (r) {
              return r.left ? String(r.left) : "Done";
            },
            by: function (r) {
              return r.left;
            },
            tone: function (r) {
              return r.left ? "warn" : "good";
            },
          },
          {
            name: "Each",
            number: true,
            text: function (r) {
              return r.offer ? money(r.offer[2]) : "";
            },
            by: function (r) {
              return r.offer && r.offer[2];
            },
          },
          {
            name: "Cost",
            number: true,
            text: function (r) {
              return r.offer && r.left ? money(r.offer[2] * r.left) : "";
            },
            by: function (r) {
              return r.offer && r.offer[2] * r.left;
            },
          },
          {
            name: at == null ? "Cheapest at" : "Shop",
            text: function (r) {
              return r.offer
                ? at == null
                  ? called(state.places[r.offer[0]])
                  : r.offer[1] || "Shop"
                : at == null
                  ? "Not known"
                  : "Not sold here";
            },
            by: function (r) {
              return r.offer ? called(state.places[r.offer[0]]) : "";
            },
            tone: function (r) {
              return r.offer ? "" : "warn";
            },
          },
          {
            name: "Reported",
            cls: "line wide",
            down: true,
            text: function (r) {
              return r.offer ? ago(now - r.offer[3]) : "";
            },
            by: function (r) {
              return r.offer && r.offer[3];
            },
            tone: function (r) {
              return r.offer && now - r.offer[3] > OLD ? "old" : "";
            },
          },
        ]),
      });
    }
    function drawLine(box, ship, l) {
      var row = add(box, "div", "of-line"),
        want = { ship: l.ship, sort: l.sort, size: l.size, item: l.item },
        label = l.item + " for " + ship.name;
      add(row, "span", "", kind(l.sort) + " S" + l.size);
      var pick = add(row, "select", ""),
        all = state.items.filter(function (i) {
          return (
            i.name === l.item ||
            (i.sort === l.sort &&
              i.size === l.size &&
              i.ships.indexOf(l.ship) >= 0)
          );
        });
      pick.setAttribute("aria-label", "Item: " + label);
      if (!items[l.item]) add(pick, "option", "", l.item).value = l.item;
      all.forEach(function (i) {
        var o = offer(i, null);
        add(
          pick,
          "option",
          "",
          [
            i.name.replace(/ Missile$/, ""),
            i.seeks || [i["class"], i.grade].filter(Boolean).join(" "),
            o ? money(o[2]) : "no known shop",
            i.own ? "own " + i.own : "",
          ]
            .filter(Boolean)
            .join(" · ")
        ).value = i.name;
      });
      pick.value = l.item;
      pick.onchange = function () {
        send({ op: "swap", want: want, to: pick.value });
      };
      var count = add(row, "div", "of-count");
      function set(n) {
        n = Math.max(0, Math.min(999, n));
        l.n = n;
        field.value = String(n);
        send({ op: "line", want: want, n: n });
      }
      button(count, "", "−", function () {
        // The line stays until the cross, so one press too many loses nothing.
        if (l.n > 1) set(l.n - 1);
      }).setAttribute("aria-label", "One less " + label);
      var field = add(count, "input", "");
      field.type = "text";
      field.setAttribute("inputmode", "numeric");
      field.setAttribute("pattern", "[0-9]*");
      field.setAttribute("aria-label", "How many " + label);
      field.value = String(l.n);
      field.onchange = function () {
        if (/^\s*\d+\s*$/.test(field.value)) set(parseInt(field.value, 10));
        else field.value = String(l.n);
      };
      button(count, "", "+", function () {
        set(l.n + 1);
      }).setAttribute("aria-label", "One more " + label);
      button(count, "of-off", "×", function () {
        send({ op: "line", want: want, n: 0 });
      }).setAttribute("aria-label", "Take off the list: " + label);
      add(
        row,
        "small",
        l.left ? "" : "done",
        [
          l.left ? l.left + " to buy" : "Nothing left to buy",
          l.stored && l.stored + " in storage",
          l.bought && l.bought + " bought",
        ]
          .filter(Boolean)
          .join(" · ")
      );
    }
    function drawShips(picked) {
      picked.forEach(function (s) {
        var box = add(list, "div", "of-ship"),
          head = add(box, "h3", "", ""),
          mine = state.lines.filter(function (l) {
            return l.ship === s.id;
          }),
          load = s.load || [],
          full = 0,
          racks = 0;
        box.setAttribute("role", "group");
        box.setAttribute("aria-label", s.name);
        add(head, "span", "", s.name);
        load.forEach(function (e) {
          if (/^(Missile|GroundMissile|Bomb)$/.test(e[0])) full += e[3];
          if (e[0] === "MissileLauncher") racks = Math.max(racks, e[1]);
        });
        button(head, "", "Remove", function () {
          send({ op: "drop", ship: s.id });
        }).setAttribute("aria-label", "Remove " + s.name);
        if (full)
          [3, 2, 1].forEach(function (n) {
            button(head, "", n + (n === 1 ? " load" : " loads"), function () {
              send({ op: "pick", ship: s.id, loads: n });
            }).setAttribute(
              "aria-label",
              n + " full missile loads for " + s.name
            );
          });
        add(
          box,
          "p",
          "",
          full
            ? "Sold with room for " + full + " missiles."
            : "This ship is sold without missiles."
        );
        mine.forEach(function (l) {
          drawLine(box, s, l);
        });
        var more = add(box, "select", "of-add"),
          choices = [];
        more.setAttribute("aria-label", "Add for " + s.name);
        add(more, "option", "", "Add a gun or component").value = "";
        function choice(sort, size, item, n, text) {
          var same = find(mine, function (l) {
            return l.sort === sort && l.size === size && l.item === item;
          });
          if (same) return;
          add(more, "option", "", text).value = String(choices.length);
          choices.push({
            op: "line",
            want: { ship: s.id, sort: sort, size: size, item: item },
            n: n,
          });
        }
        state.sorts.forEach(function (sort) {
          load.forEach(function (e) {
            if (e[0] === sort)
              choice(
                sort,
                e[1],
                e[2],
                e[3],
                kind(sort) + " S" + e[1] + " · " + e[3] + " × " + e[2]
              );
          });
          // Another rack holds another size.
          if (sort === "Missile")
            for (var size = 1; size <= racks; size++) {
              var has = load.some(function (e) {
                  return e[0] === "Missile" && e[1] === size;
                }),
                other = find(state.items, function (i) {
                  return (
                    i.sort === "Missile" &&
                    i.size === size &&
                    i.ships.indexOf(s.id) >= 0
                  );
                });
              if (!has && other)
                choice(
                  sort,
                  size,
                  other.name,
                  1,
                  "Missile S" + size + " · if you changed a rack"
                );
            }
        });
        more.onchange = function () {
          if (more.value !== "") send(choices[Number(more.value)]);
        };
      });
    }
    function drawWhere(rows, now) {
      var open = rows.filter(function (r) {
          return r.left;
        }),
        places = [];
      state.places.forEach(function (p, i) {
        var c = covers(open, items, i);
        if (c.list.length) places.push({ id: called(p), place: p, got: c });
      });
      // The most of the list first, then the least to pay.
      places.sort(function (a, b) {
        return (
          a.got.missing.length - b.got.missing.length ||
          b.got.exact - a.got.exact ||
          a.got.cost - b.got.cost
        );
      });
      if (!places.length) {
        add(
          list,
          "p",
          "",
          open.length
            ? "No place is known to sell any of it."
            : "Nothing is left to buy."
        );
        return;
      }
      window.DoglegTable.draw(list, {
        label: "Where to go",
        sort: sorts.where,
        rows: places,
        limit: 40,
        opened: opened,
        side: side,
        hint: "Pick a place for its prices, or to shop there. In place of counts missiles of the same size that stand in for the one you picked.",
        redraw: draw,
        id: function (r) {
          return r.id;
        },
        mark: function (r) {
          return r.got.missing.length ? "" : "mine";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        detail: function (box, r) {
          add(box, "h3", "", r.id);
          r.got.list.forEach(function (g) {
            line(
              box,
              money(g.offer[2] * g.n),
              g.n + " × " + g.item,
              [
                money(g.offer[2]) + " each",
                g.instead && "same size, in place of what you picked",
                g.offer[1],
                "reported " + ago(now - g.offer[3]),
              ]
                .filter(Boolean)
                .join(" · ")
            );
          });
          if (r.got.missing.length)
            add(
              box,
              "p",
              "bp-old",
              "Not sold here: " + r.got.missing.join(", ")
            );
          button(
            box,
            "",
            r.got.swapped ? "Shop here with its missiles" : "Shop here",
            function () {
              if (r.got.swapped) send({ op: "place", place: r.id });
              pickShop(r.id);
            }
          );
        },
        columns: [
          {
            name: "Place",
            text: function (r) {
              return r.place.name;
            },
            by: function (r) {
              return r.place.name;
            },
          },
          {
            name: "System",
            text: function (r) {
              return r.place.system;
            },
            by: function (r) {
              return r.place.system;
            },
          },
          {
            name: "Sells",
            number: true,
            text: function (r) {
              return r.got.list.length + " of " + open.length;
            },
            by: function (r) {
              return r.got.list.length;
            },
            tone: function (r) {
              return r.got.missing.length ? "warn" : "good";
            },
          },
          {
            name: "In place of",
            number: true,
            text: function (r) {
              return r.got.swapped ? String(r.got.swapped) : "";
            },
            by: function (r) {
              return r.got.swapped;
            },
          },
          {
            name: "Cost",
            number: true,
            text: function (r) {
              return money(r.got.cost);
            },
            by: function (r) {
              return r.got.cost;
            },
          },
          {
            name: "Oldest report",
            cls: "line",
            down: true,
            text: function (r) {
              return ago(now - r.got.at);
            },
            by: function (r) {
              return r.got.at;
            },
            tone: function (r) {
              return now - r.got.at > OLD ? "old" : "";
            },
          },
        ],
      });
    }
    function spent(b) {
      if (!b.parts.length) return "Not said";
      return b.parts
        .map(function (p) {
          return (
            (p["class"] ? p.ship : "Spare") +
            (b.parts.length > 1 ? " " + p.n : "")
          );
        })
        .join(", ");
    }
    function drawBought(now) {
      if (!state.bought.length) {
        add(
          list,
          "p",
          "",
          "No guns, missiles or components bought since Dogleg began to follow your balance."
        );
        return;
      }
      window.DoglegTable.draw(list, {
        label: "Bought",
        sort: sorts.bought,
        rows: state.bought,
        opened: opened,
        side: side,
        hint: "Pick a purchase to say which ship it was for.",
        redraw: draw,
        id: function (b) {
          return String(b.at);
        },
        mark: function (b) {
          return b.parts.length ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        detail: function (box, b) {
          add(box, "h3", "", b.n + " × " + b.label);
          b.parts.forEach(function (p) {
            line(
              box,
              money(p.amount),
              p["class"] ? p.ship : "Spare",
              p.n + " of " + b.n
            );
          });
          if (state.since && b.at < state.since)
            button(
              box,
              "",
              "Count this and later ones for the list",
              function () {
                send({ op: "since", at: b.at });
              }
            );
          add(box, "h4", "", "All of it was for");
          var pick = add(box, "select", ""),
            one = b.parts.length === 1 ? b.parts[0]["class"] : null;
          pick.setAttribute("aria-label", "Ship for " + b.label);
          if (one == null) add(pick, "option", "", "Pick a ship").value = "?";
          state.models.forEach(function (m) {
            add(pick, "option", "", m[0]).value = m[1];
          });
          add(pick, "option", "", "No ship, a spare").value = "";
          pick.value = one == null ? "?" : one;
          pick.onchange = function () {
            if (pick.value !== "?")
              send({ op: "buy", at: b.at, class: pick.value });
          };
          add(
            box,
            "p",
            "",
            "It counts as a cost of that ship in Hangar and Earnings."
          );
        },
        columns: [
          {
            name: "Item",
            text: function (b) {
              return b.label;
            },
            by: function (b) {
              return b.label;
            },
          },
          {
            name: "Number",
            number: true,
            text: function (b) {
              return String(b.n);
            },
            by: function (b) {
              return b.n;
            },
          },
          {
            name: "Paid",
            number: true,
            text: function (b) {
              return money(b.amount);
            },
            by: function (b) {
              return b.amount;
            },
          },
          {
            name: "For",
            text: spent,
            by: spent,
            tone: function (b) {
              return b.parts.length ? "" : "warn";
            },
          },
          {
            name: "When",
            cls: "line",
            down: true,
            text: function (b) {
              return ago(now - b.at);
            },
            by: function (b) {
              return b.at;
            },
          },
        ],
      });
    }
    function options(at) {
      var all = [["", "Cheapest place for each item"]].concat(
          state.places
            .map(function (p) {
              return [called(p), "At " + called(p)];
            })
            .sort(function (a, b) {
              return a[0] < b[0] ? -1 : 1;
            })
        ),
        text = JSON.stringify(all);
      if (shop.shown !== text) {
        shop.shown = text;
        shop.textContent = "";
        all.forEach(function (o) {
          add(shop, "option", "", o[1]).value = o[0];
        });
      }
      shop.value = at == null ? "" : chosen;
    }
    function draw() {
      if (gone || !state) return;
      window.DoglegTable.hold(hold, !!opened && !!side, function () {
        opened = "";
        draw();
      });
      var now = state.now + (Date.now() - loaded),
        at = place(),
        picked = state.ships.filter(function (s) {
          return s.picked;
        }),
        rows = join(state.lines),
        left = 0,
        cost = 0,
        unknown = 0;
      rows.forEach(function (r) {
        r.offer = offer(items[r.item], at);
        left += r.left;
        if (r.offer) cost += r.offer[2] * r.left;
        else if (r.left) unknown++;
      });
      tabs.forEach(function (b, i) {
        b.setAttribute("aria-pressed", String(VIEWS[i][0] === tab));
      });
      if (side) side.textContent = "";
      var listing = tab !== "bought";
      ships.style.display = listing ? "" : "none";
      ships.textContent = "";
      state.ships.forEach(function (s) {
        var b = button(ships, "", s.name, function () {
          send(
            s.picked
              ? { op: "drop", ship: s.id }
              : { op: "pick", ship: s.id, loads: 1 }
          );
        });
        b.setAttribute("aria-pressed", String(s.picked));
        b.disabled = !s.known;
        if (!s.known) b.title = "The game files do not say what it takes";
      });
      note.textContent = !listing
        ? "Purchases for the list find their ships by themselves. Pick a row to change it."
        : !state.ships.length
          ? "There are no ships in your Hangar yet."
          : picked.length
            ? ""
            : "Pick the ships to buy for. Each starts with one full load of the missiles it is sold with.";
      sum.textContent =
        !listing || !picked.length
          ? ""
          : left
            ? left + " to buy" + (cost ? " · " + money(cost) + " aUEC" : "")
            : rows.length
              ? "Nothing left to buy"
              : "Nothing on the list yet";
      var sizes = {};
      rows.forEach(function (r) {
        if (!r.left || !/^(Missile|GroundMissile|Bomb)$/.test(r.sort)) return;
        var k = kind(r.sort).toLowerCase() + "s S" + r.size;
        sizes[k] = (sizes[k] || 0) + r.left;
      });
      about.textContent =
        !listing || !picked.length
          ? ""
          : [
              Object.keys(sizes)
                .sort()
                .map(function (k) {
                  return sizes[k] + " " + k;
                })
                .join(", "),
              unknown &&
                unknown +
                  (unknown === 1 ? " item" : " items") +
                  (at == null
                    ? " without a known price"
                    : " not sold here, so not in the cost"),
              state.at
                ? "Shop list from " + ago(now - state.at)
                : state.busy
                  ? "Loading the shop list"
                  : "There is no shop list yet",
              state.failed && "The last download did not work",
            ]
              .filter(Boolean)
              .join(" · ");
      options(at);
      shop.style.display = tab === "buy" && picked.length ? "" : "none";
      foot.style.display = listing && picked.length ? "" : "none";
      own.checked = state.own;
      list.textContent = "";
      if (tab === "bought") drawBought(now);
      else if (!picked.length) return;
      else if (tab === "buy") {
        if (rows.length) drawBuy(rows, at, now);
        else add(list, "p", "", "Add guns or components under By ship.");
      } else if (tab === "ships") drawShips(picked);
      else drawWhere(rows, now);
    }
    function poll() {
      if (document.hidden || sending || queue.length) return;
      var mine = ++turn;
      request("GET", "/api/outfit?seen=" + last, null, function (code, v) {
        // An answer from before a change would put it back.
        if (gone || mine !== turn) return;
        if (code === 200 && v) take(v, false);
        else if (code === 403)
          problem.textContent = "Pair this display to use the shopping list.";
        else if (code !== 204)
          problem.textContent = "The list did not load. Trying again.";
      });
    }
    note.textContent = "Loading";
    foot.style.display = shop.style.display = "none";
    window.DoglegParts.load(function () {
      if (state && !gone) draw();
    });
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      window.DoglegTable.hold(hold, false);
      clearInterval(timer);
      root.textContent = "";
    };
  }
  window.DoglegOutfit = { build: build, join: join, covers: covers };
})();

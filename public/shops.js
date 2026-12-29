// "While you're here": what the shops at one place sell, starting with the
// parts that fit the ship the player came in. Shared by the laptop and iOS 9.
// Uses the look of blueprints.css. Sends no game commands.
(function () {
  "use strict";
  var PAGE = 60,
    DAY = 86400000,
    // Shops change with a patch, so an older report says less about now.
    OLD = 45 * DAY,
    GROUPS = [
      ["fits", "Fits my ship"],
      ["ship", "Ship parts"],
      ["weapons", "Personal weapons"],
      ["armor", "Armor"],
      ["supplies", "Supplies"],
      ["", "Everything"],
    ],
    RARITY = [
      ["", "Any"],
      ["few", "Uncommon"],
      ["many", "Common"],
    ];
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function request(path, done) {
    var x = new XMLHttpRequest();
    x.open("GET", path, true);
    x.timeout = 8000;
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
    x.send();
  }
  function plain(s) {
    return String(s)
      .toLowerCase()
      .replace(/[^a-z0-9 ]/g, "");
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
  // The rows to show: a group, how common, a type and the words searched for.
  function pick(rows, group, rarity, kind, words) {
    return rows.filter(function (r) {
      var text = plain(
        r.name +
          " " +
          r.kind +
          " " +
          (r["class"] || "") +
          (r.grade ? " grade " + r.grade : "")
      );
      return (
        (!group || (group === "fits" ? r.fits : r.group === group)) &&
        (!rarity || r.few === (rarity === "few")) &&
        (!kind || r.kind === kind) &&
        words.every(function (w) {
          return text.indexOf(w) >= 0;
        })
      );
    });
  }
  // `close` is given on the tablet, whose header has the button for it.
  // `side` is where a row's details go on a wide screen. Without it they
  // open under the row.
  function build(root, close, side) {
    var sort = { by: "Part", down: false },
      hold = {},
      state = null,
      gone = false,
      opened = "",
      group = null,
      rarity = "",
      limit = PAGE,
      last = "",
      turn = 0,
      // The tablet's clock may be off, so ages count from the server's.
      loaded = 0;
    root.className = "blueprints shops";
    if (side) side.className = "blueprints bp-side";
    var top = add(root, "div", "bp-top shop-top"),
      search = add(top, "input", "bp-search"),
      place = add(top, "select", ""),
      ship = add(top, "select", ""),
      kind = add(top, "select", ""),
      tabs = add(top, "div", "bp-tabs"),
      rare = add(top, "div", "bp-tabs bp-times"),
      only = window.DoglegParts.filters(root, again),
      title = add(root, "h3", "shop-place"),
      note = add(root, "p", "bp-note"),
      problem = add(root, "p", "bp-problem"),
      list = add(root, "div", "bp-list");
    search.type = "text";
    search.placeholder = "Search";
    search.setAttribute("aria-label", "Search this place");
    search.setAttribute("autocomplete", "off");
    search.setAttribute("autocorrect", "off");
    if (!DoglegVersion.offers("fits")) ship.style.display = "none";
    place.setAttribute("aria-label", "Place");
    ship.setAttribute("aria-label", "Ship");
    kind.setAttribute("aria-label", "Part");
    problem.setAttribute("role", "status");
    function toggles(box, all, get, set) {
      return all.map(function (k) {
        var b = add(box, "button", "", k[1]);
        b.type = "button";
        if (!DoglegVersion.offers(k[0])) b.style.display = "none";
        b.onclick = function () {
          set(k[0]);
          again();
        };
        b.mark = function () {
          b.setAttribute("aria-pressed", String(get() === k[0]));
        };
        return b;
      });
    }
    var groups = toggles(
        tabs,
        GROUPS,
        function () {
          return group;
        },
        function (g) {
          group = g;
          kind.value = "";
          only.clear();
        }
      ),
      rares = toggles(
        rare,
        RARITY,
        function () {
          return rarity;
        },
        function (r) {
          rarity = r;
        }
      );
    add(
      root,
      "p",
      "",
      "What shops sell is reported by players and comes from UEX (uexcorp.space), not from the game's maker, so a shop can differ. " +
        (DoglegVersion.offers("fits")
          ? "Sizes and what fits a ship come from the game files. "
          : "") +
        "Dogleg downloads the list at most every six hours while this page is open and sends nothing about you."
    );
    function again() {
      limit = PAGE;
      opened = "";
      draw();
    }
    search.oninput = kind.onchange = again;
    place.onchange = ship.onchange = function () {
      last = "";
      opened = "";
      problem.textContent = "Loading";
      poll();
    };
    // Fills a list again only when it changed, and keeps what was picked.
    function options(field, all) {
      var text = JSON.stringify(all),
        now = field.value;
      if (field.shown === text) return;
      field.shown = text;
      field.textContent = "";
      all.forEach(function (o) {
        add(field, "option", "", o[1]).value = o[0];
      });
      field.value = now;
      if (field.selectedIndex < 0) field.value = "";
    }
    function called(p) {
      return p.name + ", " + p.system;
    }
    // What the files say of the item, with the shop list's own type and grade.
    function partOf(r) {
      if (r.size == null || r.group !== "ship") return null;
      var p = window.DoglegParts.of({ name: r.name });
      return {
        kind: r.kind,
        sort: p ? p.sort : r.kind,
        size: "S" + r.size,
        type: r["class"] || (p && p.type) || "",
        grade: r.grade || (p && p.grade) || "",
        stats: p ? p.stats : [],
      };
    }
    // What is on the ship's mounts of that kind and size, the weakest first,
    // since that is the one to replace.
    function fitted(r) {
      return (state.fitted || [])
        .filter(function (s) {
          return r.fits && s.sort === r.sort && s.size === r.size;
        })
        .map(function (s) {
          return { slot: s, part: window.DoglegParts.of({ name: s.name }) };
        })
        .sort(function (a, b) {
          var x = a.part && a.part.stats[0],
            y = b.part && b.part.stats[0];
          return ((x && x.n) || 0) - ((y && y.n) || 0);
        });
    }
    function against(r) {
      var old = fitted(r)[0];
      if (!old) return null;
      return {
        slot: old.slot,
        same: old.slot.name === r.name,
        stats: window.DoglegParts.compare(partOf(r), old.part),
      };
    }
    // The gain of the main figure, to show and to sort by.
    function gain(r) {
      var a = against(r),
        s = a && a.stats[0];
      return !a || (!s && !a.same)
        ? null
        : a.same
          ? 0
          : Math.abs(s.by) * s.good;
    }
    function versus(box, r) {
      fitted(r).forEach(function (f) {
        var s = f.slot,
          list = window.DoglegParts.compare(partOf(r), f.part);
        add(box, "h4", "", "Against your " + s.name);
        add(
          box,
          "p",
          "",
          (s.n > 1 ? s.n + " fitted. " : "") + window.DoglegFitted.known(s) + "."
        );
        if (s.name === r.name) add(box, "p", "", "You have this one fitted.");
        else if (!list.length)
          add(box, "p", "", "The game files have no figures to compare.");
        else
          list.forEach(function (x) {
            var row = add(box, "div", "bp-line dd-fact shop-versus");
            add(row, "i", "", x.fact);
            var text = add(row, "span", "", x.was + " to " + x.text + " ");
            add(
              text,
              "b",
              x.good > 0 ? "better" : x.good < 0 ? "worse" : "",
              x.good
                ? (x.by ? window.DoglegParts.share(x.by) + ", " : "") +
                    (x.good > 0 ? "better" : "worse")
                : "the same"
            );
          });
        window.DoglegFitted.fix(box, state.ship["class"], s, function () {
          last = "";
          poll();
        });
      });
    }
    function detail(box, r, now) {
      add(box, "h3", "", r.name);
      add(
        box,
        "p",
        "",
        [
          r.kind,
          r.size == null ? "" : "size " + r.size,
          r["class"],
          r.grade ? "grade " + r.grade : "",
        ]
          .filter(Boolean)
          .join(" · ")
      );
      if (r.fits && state.ship)
        add(box, "p", "shop-good", "Fits your " + state.ship.name + ".");
      if (r.own) add(box, "p", "", "You own " + r.own + ".");
      if (r.craft)
        add(box, "p", "", "You have the blueprint, so you can craft it.");
      var part = partOf(r);
      var mine = fitted(r).length;
      if (part && (!mine || against(r).same))
        part.stats.forEach(function (s) {
          var row = add(box, "div", "bp-line dd-fact");
          add(row, "i", "", s.fact);
          add(row, "span", "", s.text);
        });
      if (mine) versus(box, r);
      function line(name, price, at) {
        var row = add(box, "div", "bp-buyer" + (now - at > OLD ? " old" : ""));
        add(row, "em", "", money(price));
        add(row, "b", "", name);
        add(row, "small", "", "reported " + ago(now - at));
      }
      add(box, "h4", "", "Here");
      r.here.forEach(function (o) {
        line(o[0] || "Shop", o[1], o[2]);
      });
      var more = r.places - 1 - r.others.length;
      add(box, "h4", "", "Also sold at");
      if (!r.others.length)
        add(box, "p", "", "No other place is known to sell it.");
      r.others.forEach(function (o) {
        line(called(state.places[o[0]]), o[1], o[2]);
      });
      if (more > 0)
        add(
          box,
          "p",
          "",
          "And " + more + (more === 1 ? " other place." : " other places.")
        );
    }
    function draw() {
      if (gone || !state) return;
      window.DoglegTable.hold(hold, !!opened && !!side, function () {
        opened = "";
        draw();
      });
      var now = state.now + (Date.now() - loaded),
        here = state.place == null ? null : state.places[state.place],
        name = state.ship && state.ship.name;
      if (group == null && here)
        group = name && DoglegVersion.offers("fits") ? "fits" : "ship";
      options(
        place,
        [["", "Where I am"]].concat(
          state.places
            .map(function (p) {
              return [called(p), called(p)];
            })
            .sort(function (a, b) {
              return a[0] < b[0] ? -1 : 1;
            })
        )
      );
      options(
        ship,
        [["", "Ship I came in"]].concat(
          state.fleet.map(function (s) {
            return [s["class"], s.name];
          })
        )
      );
      var kinds = [];
      pick(state.rows, group, "", "", []).forEach(function (r) {
        if (kinds.indexOf(r.kind) < 0) kinds.push(r.kind);
      });
      options(
        kind,
        [["", "Every part"]].concat(
          kinds.sort().map(function (k) {
            return [k, k];
          })
        )
      );
      groups[0].textContent = name ? "Fits " + name : "Fits my ship";
      groups.concat(rares).forEach(function (b) {
        b.mark();
      });
      rares[1].title = "Known to be sold at " + state.few + " places or fewer";
      list.textContent = "";
      title.textContent = here
        ? (state.picked ? "At " : "While you're at ") + called(here)
        : "";
      problem.textContent = !state.on
        ? "Downloads are switched off in the configuration."
        : state.failed
          ? "The last download did not work. Dogleg tries again in ten minutes."
          : "";
      if (!state.places.length) {
        note.textContent = state.busy
          ? "Loading the shop list."
          : "There is no shop list yet.";
        return;
      }
      if (!here) {
        note.textContent =
          "You're not at a place with shops Dogleg knows. This fills in when you arrive, or pick a place above to look ahead.";
        return;
      }
      if (group === "fits" && !name) {
        note.textContent =
          "Dogleg doesn't know which ship you came in, or what fits it. Pick one above.";
        return;
      }
      var words = plain(search.value).split(" ").filter(Boolean),
        rows = pick(state.rows, group, rarity, kind.value, words);
      only.show(rows.map(partOf));
      rows = rows.filter(function (r) {
        return only.fits(partOf(r));
      });
      note.textContent =
        (rows.length
          ? rows.length + (rows.length === 1 ? " item. " : " items. ")
          : group === "fits" &&
              !words.length &&
              !rarity &&
              !kind.value &&
              !only.on()
            ? "No shop here is known to sell parts that fit your " + name + ". "
            : "Nothing here matches. ") +
        (rarity
          ? "Uncommon means known to be sold at " +
            state.few +
            " places or fewer. "
          : "");
      var room = window.innerWidth >= 1700,
        cols = window.DoglegParts.columns(rows, partOf, {
          most: !side ? 3 : room ? 4 : 2,
          narrow: 1,
        }),
        // A part's figures need the room, and the details have the rest.
        bare = cols.length > 0 && !room,
        compared = rows.some(function (r) {
          return gain(r) != null;
        });
      // Better or worse than what is fitted, figure by figure.
      cols.forEach(function (c) {
        if (c.stat && compared)
          c.tone = function (r) {
            var a = against(r),
              s =
                a &&
                a.stats.filter(function (x) {
                  return x.name === c.stat;
                })[0];
            return s && s.good ? (s.good > 0 ? "good" : "warn") : "";
          };
      });
      if (compared)
        cols.push({
          name: "Against yours",
          number: true,
          text: function (r) {
            var a = against(r),
              s = a && a.stats[0];
            return !a
              ? ""
              : a.same
                ? "fitted"
                : !s
                  ? ""
                  : s.good
                    ? window.DoglegParts.share(s.by) +
                      " " +
                      s.name +
                      (a.slot.how === "factory" ? " *" : "")
                    : "same " + s.name;
          },
          by: gain,
          tone: function (r) {
            var n = gain(r);
            return n > 0 ? "good" : n < 0 ? "warn" : "dim";
          },
        });
      if (
        compared &&
        rows.some(function (r) {
          var a = against(r);
          return a && !a.same && a.slot.how === "factory";
        })
      )
        note.textContent +=
          "* Against the part the ship is sold with, as no swap is known. Open an item to set it right.";
      window.DoglegTable.draw(list, {
        label: "Sold here",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick an item for its shop here and where else it is sold.",
        redraw: draw,
        id: function (r) {
          return r.name + "|" + r.kind + "|" + r.size;
        },
        mark: function (r) {
          return r.fits ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: put(cols, [
          {
            name: "Item",
            text: function (r) {
              return r.name;
            },
            by: function (r) {
              return r.name;
            },
            sub: function (r) {
              return [
                r.own ? "you own " + r.own : "",
                r.craft ? "you can craft it" : "",
              ]
                .filter(Boolean)
                .join(" · ");
            },
          },
          {
            name: "Part",
            text: function (r) {
              return r.kind;
            },
            // The same type stays together, the small sizes first.
            by: function (r) {
              return r.kind + " " + (r.size == null ? "" : 10 + r.size);
            },
          },
          {
            name: "Size",
            number: true,
            text: function (r) {
              return r.size == null ? "" : "S" + r.size;
            },
            by: function (r) {
              return r.size;
            },
          },
          // Light, medium or heavy, for armor.
          !cols.length &&
            rows.some(function (r) {
              return r["class"];
            }) && {
              name: "Type",
              cls: "wide",
              text: function (r) {
                return r["class"];
              },
              by: function (r) {
                return r["class"];
              },
            },
          {
            name: "Price",
            number: true,
            text: function (r) {
              return money(r.here[0][1]);
            },
            by: function (r) {
              return r.here[0][1];
            },
          },
          {
            name: "Shop",
            text: function (r) {
              return r.here[0][0];
            },
            by: function (r) {
              return r.here[0][0];
            },
          },
          {
            name: "Sold at",
            cls: bare ? "wide" : "",
            number: true,
            text: function (r) {
              return r.places === 1 ? "Only here" : r.places + " places";
            },
            by: function (r) {
              return r.places;
            },
            tone: function (r) {
              return r.few ? "good" : "";
            },
          },
          !bare && {
            name: "Reported",
            cls: "line",
            down: true,
            text: function (r) {
              return ago(now - r.here[0][2]);
            },
            by: function (r) {
              return r.here[0][2];
            },
            tone: function (r) {
              return now - r.here[0][2] > OLD ? "old" : "";
            },
          },
        ]),
        detail: function (box, r) {
          detail(box, r, now);
        },
      });
      if (rows.length > limit) {
        var button = add(list, "button", "bp-more", "Show more");
        button.type = "button";
        button.onclick = function () {
          limit += PAGE;
          draw();
        };
      }
    }
    function poll() {
      if (document.hidden) return;
      var mine = ++turn;
      request(
        "/api/shops?seen=" +
          last +
          "&place=" +
          encodeURIComponent(place.value) +
          "&ship=" +
          encodeURIComponent(ship.value),
        function (code, v) {
          // An answer for a place picked before would put it back.
          if (gone || mine !== turn) return;
          if (code === 200 && v) {
            // Somewhere else, or the first list: start from the top.
            if (state && state.place !== v.place) {
              opened = "";
              limit = PAGE;
            }
            loaded = Date.now();
            last = v.mark;
            state = v;
            draw();
          } else if (code !== 204)
            problem.textContent = "The list did not load. Trying again.";
        }
      );
    }
    // The columns of a part go after the size.
    function put(more, all) {
      return all.slice(0, 3).concat(more, all.slice(3)).filter(Boolean);
    }
    note.textContent = "Loading";
    window.DoglegParts.load(draw);
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      window.DoglegTable.hold(hold, false);
      clearInterval(timer);
      root.textContent = "";
    };
  }
  window.DoglegShops = { build: build, pick: pick };
})();

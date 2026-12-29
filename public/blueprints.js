// The blueprint list shared by the laptop drawer and iOS 9. Sends no game
// commands.
(function () {
  "use strict";
  var PAGE = 40,
    WEEK = 7 * 86400000;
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
    if (body) x.setRequestHeader("Content-Type", "application/json");
    x.send(body ? JSON.stringify(body) : null);
  }
  function plain(s) {
    return String(s)
      .toLowerCase()
      .replace(/[^a-z0-9 ]/g, "");
  }
  function duration(seconds) {
    var h = Math.floor(seconds / 3600),
      m = Math.floor((seconds % 3600) / 60),
      s = Math.round(seconds % 60);
    return (
      (h ? h + " h " : "") +
      (m ? m + " min " : "") +
      (s ? s + " s" : "")
    ).trim();
  }
  function day(at) {
    var d = new Date(at),
      months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
    return isNaN(d.getTime()) ? "" : d.getDate() + " " + months[d.getMonth()];
  }
  // Today's ones with the time, so a list from one evening tells them apart.
  function when(at) {
    var d = new Date(at);
    if (d.toDateString() !== new Date().toDateString()) return day(at);
    return (
      "today " +
      ("0" + d.getHours()).slice(-2) +
      ":" +
      ("0" + d.getMinutes()).slice(-2)
    );
  }
  // Every word must appear in the name, a material, a contract that can reward
  // it or the one that did.
  function matches(item, words, from) {
    var text = item.words + (from ? " " + plain(from) : "");
    return words.every(function (w) {
      return text.indexOf(w) >= 0;
    });
  }
  // The start of a time filter: the play session, or the last seven days.
  function begin(since, state) {
    return since === "session"
      ? state.session
        ? state.session.start
        : Infinity
      : since === "week"
        ? Date.now() - WEEK
        : null;
  }
  // One marked by hand has no time, so no time filter shows it.
  function late(at, after) {
    return after == null || (!!at && new Date(at).getTime() >= after);
  }
  function prepare(table) {
    var shared = {};
    table.items.forEach(function (i) {
      shared[i.name] = (shared[i.name] || 0) + 1;
    });
    table.items.forEach(function (i) {
      i.twin = shared[i.name] > 1;
      i.words = plain(
        [i.name]
          .concat(
            i.needs.map(function (n) {
              return n.name;
            }),
            i.from.map(function (n) {
              return table.sources[n].org + " " + table.sources[n].title;
            })
          )
          .join(" ")
      );
    });
    return table;
  }
  // Some titles are filled in by the game, so only the fixed words are known.
  function called(source) {
    return /[a-z]/i.test(source.title)
      ? source.title
      : "Name set by the game" +
          (source.title ? " (" + source.title + ")" : "");
  }
  function outdated(version) {
    return (
      "The game was updated to " +
      version +
      " after this list was made, so it may be out of date."
    );
  }
  function unnamed(n) {
    return (
      n +
      (n === 1 ? " more item has" : " more items have") +
      " no name in the game files, so Dogleg can't tell if you have " +
      (n === 1 ? "it." : "them.")
    );
  }
  // One line for each blueprint of a mission: a tick, or what is missing.
  function lines(parent, items) {
    items.forEach(function (i) {
      var line = add(parent, "div", "bp-line" + (i.have ? " mine" : ""));
      add(line, "i", "", i.have ? "Have" : "Missing");
      add(
        line,
        "span",
        "",
        i.name + (i.size == null ? "" : " \u00b7 S" + i.size)
      );
    });
  }
  function owned(items) {
    return items.filter(function (i) {
      return i.have;
    }).length;
  }
  // What an accepted mission can give, inside its card. `open` is whether the
  // names show before anyone has pressed the line, and `key` tells missions
  // apart, so a redraw keeps what was pressed.
  var pressed = {};
  function mission(root, gives, key, open) {
    root.textContent = "";
    root.className = "bp-mission";
    if (!DoglegVersion.offers("blueprints")) return;
    if (!gives) {
      add(
        root,
        "p",
        "",
        "Blueprints: not known. Dogleg could not match this mission to the game files."
      );
      return;
    }
    var all = gives.items.length + gives.more;
    if (!all)
      add(root, "p", "", "The game files list no blueprints for this mission.");
    else {
      var mine = owned(gives.items),
        head = add(
          root,
          "button",
          mine === all ? "full" : "",
          "Blueprints: you have " + mine + " of " + all
        ),
        box = add(root, "div", "");
      head.type = "button";
      lines(box, gives.items);
      if (gives.more) add(box, "p", "", unnamed(gives.more));
      var show = function () {
        var on = pressed[key] === undefined ? open : pressed[key];
        box.style.display = on ? "" : "none";
        head.setAttribute("aria-expanded", String(on));
      };
      head.onclick = function () {
        pressed[key] = head.getAttribute("aria-expanded") !== "true";
        show();
      };
      show();
    }
    if (gives.patched) add(root, "p", "bp-old", outdated(gives.patched));
  }
  // Every mission that can give blueprints, one row for each different list.
  function missions(table) {
    var rows = [];
    table.sources.forEach(function (s, n) {
      var labels = {},
        total = {};
      function label(l) {
        return [s.org, l.place, l.rank || s.rank].filter(Boolean).join(" · ");
      }
      s.lists.forEach(function (l) {
        total[label(l)] = (total[label(l)] || 0) + 1;
      });
      s.lists.forEach(function (l) {
        var list = table.lists[l.list],
          text = label(l),
          items = list.items.map(function (i) {
            return table.items[i];
          });
        labels[text] = (labels[text] || 0) + 1;
        if (!items.length && !list.more) return;
        rows.push({
          key: n + "-" + l.list,
          source: n,
          title: called(s),
          label:
            text +
            (l.systems.length ? "" : " · system not known") +
            (total[text] > 1
              ? " · version " + labels[text] + " of " + total[text]
              : "") +
            (s.chance ? " · " + s.chance + "% chance" : ""),
          items: items,
          more: list.more || 0,
          systems: l.systems,
          unsure: !!l.unsure,
          words: plain(
            [s.title, text]
              .concat(
                items.map(function (i) {
                  return i.name;
                })
              )
              .join(" ")
          ),
        });
      });
    });
    return rows.sort(function (a, b) {
      return a.title.toLowerCase() < b.title.toLowerCase()
        ? -1
        : a.title.toLowerCase() > b.title.toLowerCase()
          ? 1
          : 0;
    });
  }
  // The missions of one star system, then the ones that may be offered there
  // too, because the game files do not say where.
  function within(jobs, system) {
    if (!system) return jobs;
    var there = jobs.filter(function (j) {
      return j.systems.indexOf(system) >= 0;
    });
    return there.concat(
      jobs.filter(function (j) {
        return j.unsure && j.systems.indexOf(system) < 0;
      })
    );
  }
  // The rows to show: have, find (missing, with a known contract) or all.
  // `after` keeps the ones received since then, and `from` names their contract.
  function pick(table, have, show, kind, search, after, from) {
    var words = plain(search).split(" ").filter(Boolean),
      list = table.items.filter(function (i) {
        var mine = have[i.id] !== undefined;
        return (
          (show === "all" ||
            (show === "have"
              ? mine && late(have[i.id], after)
              : !mine && i.from.length)) &&
          (!kind || i.kind === kind) &&
          matches(i, words, from && from[i.id])
        );
      });
    // The newest of your own come first. The table is already by name.
    if (show === "have")
      list = list
        .map(function (i, n) {
          return [have[i.id] || "", n, i];
        })
        .sort(function (a, b) {
          return a[0] === b[0] ? a[1] - b[1] : a[0] < b[0] ? 1 : -1;
        })
        .map(function (r) {
          return r[2];
        });
    return list;
  }
  // `close` is given on the tablet, whose header has the button for it.
  // `side` is where a row's details go on a wide screen. Without it they
  // open under the row.
  function build(root, close, side) {
    var sort = { by: "", down: false },
      hold = {},
      table = null,
      state = null,
      gone = false,
      show = "have",
      since = "",
      opened = "",
      limit = PAGE,
      // The missions, and the one a blueprint pointed at with its name.
      jobs = [],
      only = null,
      // The star system to show missions of, "" for all. It follows the player
      // until a button is pressed.
      system = "",
      picked = false,
      last = "",
      retry;
    root.className = "blueprints";
    if (side) side.className = "blueprints bp-side";
    var top = add(root, "div", "bp-top"),
      search = add(top, "input", "bp-search"),
      kinds = add(top, "select", "bp-kind"),
      sizes = add(top, "select", "bp-kind bp-size"),
      tabs = add(top, "div", "bp-tabs"),
      times = add(top, "div", "bp-tabs bp-times"),
      systems = add(top, "div", "bp-tabs bp-times"),
      parts = window.DoglegParts.filters(
        root,
        function () {
          fresh();
        },
        { kinds: true }
      ),
      note = add(root, "p", "bp-note"),
      old = add(root, "p", "bp-old"),
      problem = add(root, "p", "bp-problem"),
      list = add(root, "div", "bp-list"),
      source = add(root, "p", "bp-source"),
      buttons = {},
      spans = {},
      stars = {};
    search.type = "text";
    search.placeholder = "Name, material or contract";
    search.setAttribute("aria-label", "Search blueprints");
    search.setAttribute("autocomplete", "off");
    search.setAttribute("autocorrect", "off");
    kinds.setAttribute("aria-label", "Kind");
    // Only ship weapons and components have a size, so picking one leaves
    // everything else out.
    sizes.setAttribute("aria-label", "Size");
    top.className += " sized";
    problem.setAttribute("role", "alert");
    [
      ["have", "I have"],
      ["find", "To find"],
      ["all", "All"],
      ["jobs", "Missions"],
    ].forEach(function (t) {
      var b = (buttons[t[0]] = add(tabs, "button", "", t[1]));
      b.type = "button";
      b.onclick = function () {
        show = t[0];
        only = null;
        fresh();
      };
    });
    times.setAttribute("role", "group");
    times.setAttribute("aria-label", "When received");
    [
      ["", "Any time"],
      ["session", "This session"],
      ["week", "Last 7 days"],
    ].forEach(function (t) {
      var b = (spans[t[0]] = add(times, "button", "", t[1]));
      b.type = "button";
      b.onclick = function () {
        since = t[0];
        fresh();
      };
    });
    systems.setAttribute("role", "group");
    systems.setAttribute("aria-label", "Star system");
    ["", "Stanton", "Pyro", "Nyx"].forEach(function (name) {
      var b = (stars[name] = add(
        systems,
        "button",
        "",
        name || "Every system"
      ));
      b.type = "button";
      b.onclick = function () {
        system = name;
        picked = true;
        only = null;
        fresh();
      };
    });
    function fresh() {
      limit = PAGE;
      opened = "";
      draw();
    }
    search.oninput =
      kinds.onchange =
      sizes.onchange =
        function () {
          only = null;
          fresh();
        };
    function detail(box, item, mine) {
      var giver = mine && state.from[item.id];
      add(box, "h3", "", item.name);
      if (giver) {
        add(box, "h4", "", "You got it from");
        add(
          add(box, "div", "bp-from", giver),
          "small",
          "",
          "Finished just before it arrived, " + when(state.have[item.id])
        );
      }
      add(
        box,
        "h4",
        "",
        "To craft it · " +
          duration(item.seconds) +
          (item.choice ? " · some of these are a choice" : "")
      );
      item.needs.forEach(function (n) {
        add(
          box,
          "span",
          "bp-need",
          n.name + " " + (n.unit ? n.amount + " " + n.unit : "× " + n.amount)
        );
      });
      add(box, "h4", "", "Contracts that can reward it");
      item.from.forEach(function (n) {
        var s = table.sources[n],
          line = add(box, "button", "bp-from", called(s));
        line.type = "button";
        line.onclick = function () {
          show = "jobs";
          only = { source: n, item: item };
          fresh();
          // Back to the top of the list, without moving the page around it.
          for (var up = root; up && up !== document.body; up = up.parentNode)
            up.scrollTop = 0;
        };
        add(
          line,
          "small",
          "",
          [s.org, shut(n) || s.rank, s.chance ? s.chance + "% chance" : ""]
            .filter(Boolean)
            .join(" · ")
        );
      });
      if (!item.from.length)
        add(
          box,
          "p",
          "",
          item.start
            ? "Everyone starts with this one."
            : "The game files name none, so it may not be out yet or comes another way."
        );
      if (item.twin)
        add(
          box,
          "p",
          "",
          "The game uses this name for two blueprints, so the log cannot say which one you have."
        );
      if (state.control) {
        var b = add(
          box,
          "button",
          "",
          mine ? "I don't have this" : "I have this"
        );
        b.type = "button";
        b.onclick = function () {
          b.disabled = true;
          request(
            "/api/blueprints",
            { id: item.id, have: !mine },
            function (code, value) {
              problem.textContent =
                code === 200 ? "" : "Not saved. Check the connection.";
              if (code === 200) take(value);
              else b.disabled = false;
            }
          );
        };
      }
    }
    function buttonsShow() {
      for (var key in buttons)
        buttons[key].setAttribute("aria-pressed", String(key === show));
      buttons.have.textContent =
        "I have " + (Object.keys(state.have).length + state.other.length);
      times.style.display = show === "have" ? "" : "none";
      systems.style.display = show === "jobs" && !only ? "" : "none";
      kinds.style.visibility = sizes.style.visibility =
        show === "jobs" ? "hidden" : "";
      if (show === "jobs") parts.show([]);
      old.textContent = state.patched ? outdated(state.patched) : "";
    }
    // Why a mission is not offered at the player's rank, or nothing.
    function closed(key) {
      var why = (state.closed || {})[key];
      return !why
        ? ""
        : why.past
          ? "Not offered any more at your rank"
          : "Needs " + why.needs;
    }
    // The same for a whole mission, which has a row for each of its lists.
    function shut(source) {
      var all = jobs.filter(function (j) {
        return j.source === source;
      });
      return all.length &&
        all.every(function (j) {
          return closed(j.key);
        })
        ? closed(all[0].key)
        : "";
    }
    function drawJobs() {
      var words = plain(search.value).split(" ").filter(Boolean),
        found = jobs.filter(function (j) {
          return only
            ? j.source === only.source && j.items.indexOf(only.item) >= 0
            : matches(j, words);
        });
      if (!picked) system = state.system || "";
      var rows = only ? found : within(found, system),
        out = rows.filter(function (j) {
          return closed(j.key);
        }).length,
        there = rows.filter(function (j) {
          return j.systems.indexOf(system) >= 0;
        }).length,
        split = !only && system ? there : -1;
      for (var name in stars) {
        stars[name].setAttribute("aria-pressed", String(name === system));
        if (name)
          stars[name].textContent =
            name + (name === state.system ? " · you are here" : "");
      }
      // What the player's rank gets comes first.
      rows = rows
        .filter(function (j) {
          return !closed(j.key);
        })
        .concat(
          rows.filter(function (j) {
            return closed(j.key);
          })
        );
      note.textContent = only
        ? "Missions that can give " + only.item.name + ":"
        : (split < 0 ? rows.length : there) +
          ((split < 0 ? rows.length : there) === 1 ? " mission" : " missions") +
          (split < 0 ? "" : " in " + system) +
          " that can give blueprints. The same mission is listed again where a place or rank changes what it gives.";
      if (out)
        note.textContent +=
          " " +
          out +
          (out === 1 ? " is" : " are") +
          " not offered at your rank and come last. My ranks under Hand-ins has them.";
      list.textContent = "";
      if (only) {
        var all = add(
          list,
          "button",
          "bp-more",
          system ? "Show missions in " + system : "Show all missions"
        );
        all.type = "button";
        all.onclick = function () {
          only = null;
          fresh();
        };
      }
      if (split >= 0 && there < rows.length)
        add(
          list,
          "p",
          "bp-unsure",
          rows.length -
            there +
            " more may be offered in " +
            system +
            ". The game files do not say where, so their Where column reads Not known."
        );
      var views = rows.map(function (j) {
        var items = j.items
          .map(function (i) {
            return {
              name: i.name,
              size: i.size,
              have: state.have[i.id] !== undefined,
            };
          })
          .sort(function (a, b) {
            return a.have - b.have;
          });
        return {
          job: j,
          items: items,
          mine: owned(items),
          all: items.length + j.more,
        };
      });
      if (only && rows.length === 1) opened = rows[0].key;
      window.DoglegTable.draw(list, {
        label: "Missions",
        sort: sort,
        rows: views,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick a mission for its blueprints.",
        redraw: draw,
        id: function (v) {
          return v.job.key;
        },
        mark: function (v) {
          return v.mine === v.all ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Mission",
            text: function (v) {
              return v.job.title;
            },
            sub: function (v) {
              return [closed(v.job.key), v.job.label]
                .filter(Boolean)
                .join(" · ");
            },
            by: function (v) {
              return v.job.title;
            },
          },
          {
            name: "Where",
            cls: "line",
            text: function (v) {
              return v.job.systems.length
                ? v.job.systems.join(", ")
                : "Not known";
            },
            by: function (v) {
              return v.job.systems.join(", ");
            },
            tone: function (v) {
              return system && v.job.systems.indexOf(system) < 0 ? "dim" : "";
            },
          },
          {
            name: "You have",
            number: true,
            text: function (v) {
              return v.mine + " of " + v.all;
            },
            by: function (v) {
              return v.mine;
            },
            tone: function (v) {
              return v.mine === v.all ? "good" : "";
            },
          },
          {
            name: "Missing",
            number: true,
            text: function (v) {
              return String(v.all - v.mine);
            },
            by: function (v) {
              return v.all - v.mine;
            },
            tone: function (v) {
              return v.all - v.mine ? "warn" : "dim";
            },
          },
        ],
        detail: function (box, v) {
          add(box, "h3", "", v.job.title);
          if (closed(v.job.key))
            add(box, "p", "bp-old", closed(v.job.key) + ".");
          lines(box, v.items);
          if (v.job.more) add(box, "p", "", unnamed(v.job.more));
        },
      });
      if (rows.length > limit) further();
    }
    function further() {
      var more = add(list, "button", "bp-more", "Show more");
      more.type = "button";
      more.onclick = function () {
        limit += PAGE;
        draw();
      };
    }
    function draw() {
      if (!table || !state || gone) return;
      window.DoglegTable.hold(hold, !!opened, function () {
        opened = "";
        draw();
      });
      buttonsShow();
      if (show === "jobs") {
        drawJobs();
        return;
      }
      var after = show === "have" ? begin(since, state) : null,
        rows = pick(
          table,
          state.have,
          show,
          kinds.value,
          search.value,
          after,
          state.from
        ).filter(function (i) {
          return !sizes.value || String(i.size) === sizes.value;
        }),
        // Names from old logs that this build no longer has.
        other =
          show === "have" &&
          !kinds.value &&
          !sizes.value &&
          !search.value &&
          !parts.on()
            ? state.other.filter(function (o) {
                return late(o.at, after);
              })
            : [],
        shown,
        session =
          state.session && !state.session.open
            ? "Last session"
            : "This session";
      parts.show(rows.map(window.DoglegParts.of));
      rows = rows.filter(function (i) {
        return parts.fits(window.DoglegParts.of(i));
      });
      shown = rows.length + other.length;
      function count(key) {
        var from = begin(key, state);
        return (
          Object.keys(state.have).filter(function (id) {
            return late(state.have[id], from);
          }).length +
          state.other.filter(function (o) {
            return late(o.at, from);
          }).length
        );
      }
      for (var key in spans)
        spans[key].setAttribute("aria-pressed", String(key === since));
      spans.session.textContent = session + " " + count("session");
      spans.week.textContent = "Last 7 days " + count("week");
      note.textContent = state.left
        ? "Reading your old game logs, " + state.left + " to go."
        : !shown && after != null && !kinds.value && !search.value
          ? since === "week"
            ? "No blueprints received in the last 7 days."
            : state.session
              ? "No blueprints received " +
                session.toLowerCase() +
                ", which began " +
                when(state.session.start) +
                "."
              : "No play session has been saved yet."
          : shown +
            (shown === 1 ? " blueprint" : " blueprints") +
            (show === "find" ? " you can earn from a contract" : "") +
            (after != null && since === "session"
              ? " since " + when(state.session.start)
              : "");
      list.textContent = "";
      var views = rows
        .map(function (item) {
          var at = state.have[item.id],
            has = at !== undefined;
          return {
            id: item.id,
            item: item,
            name: item.name,
            kind: item.kind,
            size: item.size == null ? null : item.size,
            has: has,
            at: has && at ? new Date(at).getTime() : null,
            got: has
              ? at
                ? when(at)
                : item.start
                  ? "From the start"
                  : "Marked by you"
              : "",
            from: (has && state.from[item.id]) || "",
            contracts: item.from.length,
            seconds: item.seconds,
            needs: item.needs
              .map(function (n) {
                return n.name;
              })
              .join(", "),
          };
        })
        .concat(
          other.map(function (o) {
            return {
              id: "old " + o.name + o.at,
              item: null,
              name: o.name,
              kind: "Not in the game files now",
              size: null,
              has: true,
              at: new Date(o.at).getTime(),
              got: when(o.at),
              from: o.from || "",
              contracts: null,
              seconds: null,
              needs: "",
            };
          })
        );
      function partOf(v) {
        return v.item && window.DoglegParts.of(v.item);
      }
      var room = window.innerWidth >= 1700,
        cols = window.DoglegParts.columns(views, partOf, {
          most: side && room ? 4 : 2,
          narrow: 1,
        });
      window.DoglegTable.draw(list, {
        label: "Blueprints",
        sort: sort,
        rows: views,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick a blueprint for what it needs and which contracts give it.",
        redraw: draw,
        id: function (v) {
          return v.id;
        },
        mark: function (v) {
          return v.has ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Blueprint",
            text: function (v) {
              return v.name;
            },
            by: function (v) {
              return v.name;
            },
            sub: function (v) {
              var p = partOf(v);
              return (
                p &&
                [
                  p.kind,
                  cols.length ? "" : p.type,
                  !cols.length && p.grade ? "grade " + p.grade : "",
                ]
                  .filter(Boolean)
                  .join(" \u00b7 ")
              );
            },
          },
          // A part says its kind under the name.
          !cols.length && {
            name: "Kind",
            text: function (v) {
              return v.kind;
            },
            by: function (v) {
              return v.kind;
            },
          },
          {
            name: "Size",
            number: true,
            text: function (v) {
              return v.size == null ? "" : "S" + v.size;
            },
            by: function (v) {
              return v.size;
            },
          },
        ]
          .concat(cols, [
            {
              name: "Received",
              cls: "line",
              text: function (v) {
                return v.got || (v.has ? "" : "To find");
              },
              by: function (v) {
                return v.at;
              },
              down: true,
              tone: function (v) {
                return v.has ? "" : "dim";
              },
            },
            {
              name: "Came from",
              text: function (v) {
                return v.from;
              },
              by: function (v) {
                return v.from;
              },
            },
            (!cols.length || room) && {
              name: "Contracts",
              number: true,
              text: function (v) {
                return v.contracts == null ? "" : String(v.contracts);
              },
              by: function (v) {
                return v.contracts;
              },
            },
            (!cols.length || room) && {
              name: "Craft time",
              number: true,
              text: function (v) {
                return v.seconds == null ? "" : duration(v.seconds);
              },
              by: function (v) {
                return v.seconds;
              },
            },
            (!cols.length || room) && {
              name: "Needs",
              cls: "wide",
              text: function (v) {
                return v.needs;
              },
              by: function (v) {
                return v.needs;
              },
            },
          ])
          .filter(Boolean),
        detail: function (box, v) {
          if (v.item) detail(box, v.item, v.has);
          else {
            add(box, "h3", "", v.name);
            add(
              box,
              "p",
              "",
              "Your old logs name this blueprint, but the current game files no longer have it."
            );
          }
        },
      });
      if (views.length > limit) further();
    }
    function take(value) {
      var text = JSON.stringify(value);
      if (gone || text === last) return;
      last = text;
      state = value;
      draw();
    }
    function poll() {
      if (document.hidden) return;
      request("/api/blueprints", null, function (code, value) {
        if (code === 200 && value) take(value);
      });
    }
    window.DoglegParts.load(draw);
    function loadTable() {
      request("/api/blueprints/table", null, function (code, value) {
        if (gone) return;
        if (code !== 200 || !value) {
          note.textContent = "The list did not load. Trying again.";
          retry = setTimeout(loadTable, 3000);
          return;
        }
        table = prepare(value);
        jobs = missions(table);
        var seen = {};
        add(kinds, "option", "", "Every kind").value = "";
        table.items
          .map(function (i) {
            return i.kind;
          })
          .sort()
          .forEach(function (k) {
            if (!seen[k]) add(kinds, "option", "", k).value = k;
            seen[k] = true;
          });
        add(sizes, "option", "", "Every size").value = "";
        table.items
          .map(function (i) {
            return i.size;
          })
          .filter(function (n) {
            return n != null;
          })
          .sort(function (a, b) {
            return a - b;
          })
          .forEach(function (n) {
            if (!seen["s" + n])
              add(sizes, "option", "", "Size " + n).value = String(n);
            seen["s" + n] = true;
          });
        source.textContent =
          "What you have comes from this PC's game logs, so anything received on another PC is missing until you mark it. The rest comes from the game files, build " +
          table.version +
          ".";
        draw();
      });
    }
    note.textContent = "Loading";
    loadTable();
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      window.DoglegTable.hold(hold, false);
      clearInterval(timer);
      clearTimeout(retry);
      root.textContent = "";
    };
  }
  window.DoglegBlueprints = {
    build: build,
    prepare: prepare,
    pick: pick,
    within: within,
    mission: mission,
    duration: duration,
  };
})();

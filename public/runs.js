// Mission runs: how long each kind of contract takes the player, how often it
// works and what it gives, with a clock on the one that is held now. One list
// for the laptop page and for iOS 9 Safari, so it is plain ES5 with no grid.
// The one thing it saves is which mission gives the goods another one takes.
// Sends no game commands.
(function () {
  "use strict";
  var DAYS = [
      { id: "7", name: "7 days" },
      { id: "30", name: "30 days" },
      { id: "", name: "All" },
    ],
    // The table's columns. A first tap on a heading sorts the way most asked
    // for: names from A, times from the fastest, the rest from the most.
    COLUMNS = [
      { id: "title", name: "Mission", up: true },
      { id: "n", name: "Finished" },
      { id: "usual", name: "Usual", up: true },
      { id: "best", name: "Best", up: true },
      { id: "rep", name: "Rep / hour" },
      { id: "paid", name: "aUEC / hour" },
      { id: "prints", name: "Blueprints" },
      { id: "place", name: "Picked up", up: true },
      { id: "last", name: "Last" },
    ],
    MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function request(path, done, body) {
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
  function two(n) {
    return (n < 10 ? "0" : "") + n;
  }
  function group(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  // "13:24", or "1:05:10" from an hour on.
  function clock(ms) {
    var s = Math.max(0, Math.floor(ms / 1000)),
      h = Math.floor(s / 3600),
      m = Math.floor((s % 3600) / 60);
    return (h ? h + ":" + two(m) : String(m)) + ":" + two(s % 60);
  }
  // "2 h 36 min" for a time played.
  function span(ms) {
    var m = Math.round(ms / 60000);
    return m < 60
      ? m + " min"
      : Math.floor(m / 60) + " h " + two(m % 60) + " min";
  }
  function day(at, now) {
    var d = new Date(at),
      n = new Date(now),
      time = two(d.getHours()) + ":" + two(d.getMinutes());
    if (d.toDateString() === n.toDateString()) return "today " + time;
    return d.getDate() + " " + MONTHS[d.getMonth()] + " " + time;
  }
  function share(k) {
    var tries = k.done + k.failed;
    return tries ? k.done / tries : 1;
  }
  // Runs of the other mission before one turn-in. Goods come by the whole run.
  function before(link) {
    return Math.ceil(link.needs / link.gives);
  }
  // One turn-in with `runs` finished runs of the mission its goods come from,
  // or the contract alone for 0. A failed run costs its time and gives no
  // goods. `time` is 0 where one of the two was never timed.
  function whole(kind, runs) {
    var works = share(kind),
      sum = {
        works: works,
        time: kind.usual || 0,
        rep: (kind.rep || 0) * works,
        paid: ((kind.paid && kind.paid.paid) || 0) * works,
      },
      feed = kind.link && kind.link.feed;
    if (runs) {
      sum.feed = feed.usual ? (runs * feed.usual) / share(feed) : 0;
      sum.time = sum.time && sum.feed ? sum.time + sum.feed : 0;
      sum.rep += runs * (feed.rep || 0);
      sum.paid += runs * ((feed.paid && feed.paid.paid) || 0);
    }
    return sum;
  }
  // What an hour of one kind of contract brings, at the usual time and with
  // the share that worked. One that takes goods from another mission counts
  // the runs for them, or as many as `runs` says. Null where the log gives no
  // number.
  function rate(kind, runs) {
    if (runs === undefined) runs = kind.link ? before(kind.link) : 0;
    var sum = whole(kind, runs),
      hour = sum.time ? 3600000 / sum.time : 0;
    return {
      works: sum.works,
      rep: sum.rep && hour ? Math.round((sum.rep * hour) / 10) * 10 : null,
      paid:
        kind.paid && kind.paid.paid && hour
          ? Math.round((sum.paid * hour) / 1000) * 1000
          : null,
    };
  }
  // What a column sorts by, or null where the row shows a dash.
  function worth(k, by) {
    if (by === "title") return k.title.toLowerCase();
    if (by === "n") return k.done;
    if (by === "usual") return k.usual || null;
    if (by === "best") return k.best && k.timed > 1 ? k.best : null;
    if (by === "rep") return rate(k).rep || null;
    if (by === "paid") return rate(k).paid || null;
    if (by === "place") {
      var top = k.pickup && k.pickup.places[0];
      return top ? (top.name || "~" + top.system).toLowerCase() : null;
    }
    if (by === "prints")
      return k.pool && k.pool.of
        ? k.pool.have / k.pool.of
        : k.prints && k.prints.names.length
          ? 0
          : null;
    return k.last;
  }
  // Rows in the order of one column, `up` for the smallest first. A row with
  // nothing in that column stays at the bottom either way.
  function first(by) {
    for (var i = 0; i < COLUMNS.length; i++)
      if (COLUMNS[i].id === by) return !!COLUMNS[i].up;
    return false;
  }
  function sorted(kinds, by, up) {
    return kinds
      .map(function (k, i) {
        return { k: k, i: i, v: worth(k, by) };
      })
      .sort(function (a, b) {
        if (a.v === null || b.v === null)
          return (a.v === null) - (b.v === null) || a.i - b.i;
        if (a.v === b.v) return a.i - b.i;
        return a.v < b.v === !!up ? -1 : 1;
      })
      .map(function (row) {
        return row.k;
      });
  }
  // "Levski, Nyx", or "Shubin SAL5 on Lyria, Stanton".
  function spot(p) {
    return [
      (p.name || "") + (p.name && p.body ? " on " + p.body : ""),
      p.system,
    ]
      .filter(Boolean)
      .join(", ");
  }
  // Where one contract was accepted, with how sure that is.
  function where(p) {
    if (!p) return "Place unknown";
    if (p.how === "near") return "Near " + spot(p);
    if (p.how === "route")
      return (p.system || "On the way") + ", after a route from " + p.name;
    if (p.how === "space") return (p.system || "") + ", at no named place";
    if (p.how === "system") return p.system + ", place unknown";
    return spot(p);
  }
  // Where the clock stands against the usual time: "ahead", "on" or "over".
  function pace(elapsed, usual, slow) {
    if (!usual) return "new";
    if (elapsed <= usual) return "ahead";
    return elapsed <= Math.max(slow || 0, usual * 1.25) ? "on" : "over";
  }
  function store(key, value) {
    try {
      if (value === undefined) return window.localStorage.getItem(key);
      window.localStorage.setItem(key, value);
    } catch (ignore) {}
    return null;
  }
  function chips(parent, tags) {
    (tags || []).forEach(function (tag) {
      add(parent, "i", /^Blueprint/.test(tag) ? "rn-chip bp" : "rn-chip", tag);
    });
  }
  function build(box, close, wide) {
    var days = store("runs.days"),
      saved = (store("runs.sort") || "last").split(" "),
      by = saved[0],
      up = saved.length > 1 ? saved[1] === "up" : first(saved[0]),
      view = null,
      // The server's clock minus this device's, so a tablet with a wrong clock
      // still counts right.
      ahead = 0,
      opened = "",
      // The link that is being set, so a new answer does not wipe it.
      form = null,
      failed = false,
      timers = [],
      stopped = false,
      poll = 0,
      tick = 0;
    if (days === null) days = "30";
    box.className = "runs" + (wide ? " wide" : "");
    box.textContent = "";
    var top = add(box, "div", "rn-top"),
      clocks = add(top, "div", "rn-clocks"),
      session = add(top, "div", "rn-session"),
      bar = add(box, "div", "rn-bar"),
      note = add(box, "p", "rn-note"),
      list = add(box, "div", "rn-list"),
      foot = add(box, "p", "rn-foot");
    foot.textContent =
      "Time runs from accepting a contract to its end, without time off the server. " +
      "Rep is the number in the contract's title. Pay is what that contract paid the last time, from your balance, or from the game's log until 3 November. " +
      "A blueprint counts when the game announced it right after the contract. " +
      "Picked up is where you accepted it: from the game itself while Dogleg runs, and otherwise worked out from its log. " +
      "Near means the log does not tell whether you were inside. " +
      "A mission marked “after” takes goods from another one, and its hour counts the time and pay of those runs too.";
    DAYS.forEach(function (d) {
      var b = add(bar, "button", "", d.name);
      b.type = "button";
      b.setAttribute("data-days", d.id);
      b.onclick = function () {
        days = d.id;
        store("runs.days", days);
        view = null;
        marks();
        load();
      };
    });
    // The tablet has no room for one more button in its top row.
    if (!wide && window.DoglegCareer && window.DoglegCareer.open) {
      var career = add(bar, "button", "rn-career", "Career");
      career.type = "button";
      career.onclick = window.DoglegCareer.open;
    }
    if (!wide && window.DoglegShips && window.DoglegShips.open) {
      var hangar = add(bar, "button", "rn-ships", "Hangar");
      hangar.type = "button";
      hangar.onclick = window.DoglegShips.open;
    }
    if (
      !wide &&
      DoglegVersion.offers("planner") &&
      window.DoglegPlanner &&
      window.DoglegPlanner.go
    ) {
      var plan = add(bar, "button", "rn-plan", "Plan a session");
      plan.type = "button";
      plan.onclick = function () {
        window.DoglegPlanner.go("planner");
      };
    }
    function marks() {
      var buttons = bar.querySelectorAll("button[data-days]");
      for (var i = 0; i < buttons.length; i++)
        buttons[i].setAttribute(
          "aria-pressed",
          String(buttons[i].getAttribute("data-days") === days)
        );
    }
    function now() {
      return new Date().getTime() + ahead;
    }
    function tile(parent, name, value, small) {
      var t = add(parent, "div", "rn-tile");
      add(t, "small", "", name);
      add(t, "b", "", value);
      if (small) add(t, "span", "", small);
      return t;
    }
    function drawClocks() {
      clocks.textContent = "";
      timers = [];
      add(clocks, "h3", "", "On the clock");
      if (!view.clock.length) {
        add(
          clocks,
          "p",
          "rn-idle",
          "No contract is held. Accept one and its clock starts by itself."
        );
        return;
      }
      view.clock.forEach(function (c) {
        var card = add(clocks, "div", "rn-clock"),
          head = add(card, "div", "rn-name");
        add(head, "b", "", c.title);
        chips(head, c.tags);
        var time = add(card, "div", "rn-time"),
          track = add(card, "div", "rn-track"),
          fill = add(track, "i", "rn-fill"),
          // The bar ends at the slowest run, or a quarter past the usual one.
          full = Math.max(c.slow || 0, (c.usual || 0) * 1.25),
          line = add(card, "small", "rn-usual");
        if (c.usual) {
          var mark = add(track, "i", "rn-mark");
          mark.style.left = Math.min(100, (c.usual / full) * 100) + "%";
          if (c.best && c.n > 1) {
            var best = add(track, "i", "rn-mark best");
            best.style.left = Math.min(100, (c.best / full) * 100) + "%";
          }
          line.textContent =
            "Usual " +
            clock(c.usual) +
            (c.n > 1
              ? " · best " + clock(c.best) + " · from " + c.n + " runs"
              : " · from 1 run");
        } else
          line.textContent =
            "No finished run of this kind yet, so no time to beat.";
        if (c.step)
          add(
            card,
            "small",
            "rn-usual rn-step",
            "Now: " +
              c.step.name +
              (c.step.usual ? " \u00b7 usually " + clock(c.step.usual) : "")
          );
        if (c.place)
          add(
            card,
            "small",
            "rn-usual rn-from",
            "Picked up: " + where(c.place)
          );
        timers.push(function () {
          var elapsed = now() - c.since,
            state = pace(elapsed, c.usual, c.slow);
          time.textContent = clock(elapsed);
          card.className = "rn-clock " + state;
          fill.style.width =
            (full ? Math.min(100, (elapsed / full) * 100) : 0) + "%";
        });
      });
      ticked();
    }
    function ticked() {
      timers.forEach(function (run) {
        run();
      });
    }
    function drawSession() {
      session.textContent = "";
      var s = view.session;
      if (!s) {
        add(session, "h3", "", "Last session");
        add(session, "p", "rn-idle", "No play session in the logs yet.");
        return;
      }
      add(
        session,
        "h3",
        "",
        s.live ? "This session" : "Last session · " + day(s.from, now())
      );
      var tiles = add(session, "div", "rn-tiles"),
        hours = s.played / 3600000,
        each = function (n) {
          return hours >= 0.25 ? group(n / hours) + " an hour" : "";
        };
      tile(
        tiles,
        "Played",
        span(s.played),
        s.busy ? Math.round((s.busy / s.played) * 100) + "% on contracts" : ""
      );
      tile(
        tiles,
        "Contracts",
        String(s.done),
        s.failed ? s.failed + " failed" : each(s.done)
      );
      tile(
        tiles,
        "Rep",
        s.rep ? "+" + group(s.rep) : "0",
        s.rep ? each(s.rep) : ""
      );
      if (s.paid != null)
        tile(
          tiles,
          "Paid",
          "≈ " + group(s.paid),
          s.priced < s.done ? "for " + s.priced + " of " + s.done : each(s.paid)
        ).title =
          "What each title paid the last time, added up. Earnings has the exact sums.";
      var prints = tile(tiles, "Blueprints", String(s.prints.length), "");
      if (s.prints.length) prints.className += " got";
      if (s.prints.length)
        add(session, "p", "rn-prints", "New: " + s.prints.join(", "));
    }
    function send(title, link) {
      form.busy = true;
      form.error = "";
      rows();
      request(
        "/api/runs",
        function (status) {
          if (stopped || !form) return;
          form.busy = false;
          if (status === 204) {
            form = null;
            load();
          } else
            form.error =
              status === 409
                ? "A mission that gives goods cannot take some itself."
                : status === 403
                  ? "This display may only look."
                  : status === 400
                    ? "Give whole numbers from 1 to 1,000."
                    : "Not saved. Dogleg did not answer.";
          rows();
        },
        { title: title, link: link }
      );
    }
    function button(parent, text, act, cls) {
      var b = add(parent, "button", cls || "", text);
      b.type = "button";
      b.onclick = act;
      return b;
    }
    function edit(parent, k) {
      var f = add(parent, "form", "rn-form"),
        from = add(add(f, "label", "", "Goods come from"), "select", "");
      // What gives goods takes none itself, so those that take are left out.
      var taken = {};
      view.kinds.forEach(function (other) {
        if (other.link) taken[other.title] = true;
      });
      add(from, "option", "", "Pick a mission").value = "";
      view.titles.forEach(function (title) {
        if (title === k.title || taken[title]) return;
        add(from, "option", "", title).value = title;
      });
      from.value = form.from;
      from.onchange = function () {
        form.from = from.value;
      };
      function number(name, key) {
        var input = add(add(f, "label", "", name), "input", "");
        input.type = "number";
        input.min = "1";
        input.max = "1000";
        input.value = form[key];
        input.oninput = function () {
          form[key] = input.value;
        };
      }
      number("One run gives", "gives");
      number("One turn-in takes", "needs");
      var acts = add(f, "div", "rn-acts"),
        save = add(acts, "button", "on", form.busy ? "Saving" : "Save");
      save.type = "submit";
      save.disabled = form.busy;
      button(acts, "Cancel", function () {
        form = null;
        rows();
      });
      if (form.error)
        add(f, "p", "bad", form.error).setAttribute("role", "alert");
      f.onsubmit = function (e) {
        e.preventDefault();
        var gives = Number(form.gives),
          needs = Number(form.needs);
        function fine(n) {
          return n >= 1 && n <= 1000 && n === Math.floor(n);
        }
        if (!form.from || !fine(gives) || !fine(needs)) {
          form.error = form.from
            ? "Give whole numbers from 1 to 1,000."
            : "Pick the mission the goods come from.";
          rows();
          return;
        }
        send(k.title, { from: form.from, gives: gives, needs: needs });
      };
    }
    // The mission its goods come from, and what the two bring together.
    function goods(parent, k) {
      var l = k.link,
        mine = form && form.title === k.title;
      if (!l && !view.control) return;
      add(parent, "h4", "", "Goods from another mission");
      if (mine) return edit(parent, k);
      function open() {
        form = {
          title: k.title,
          from: l ? l.from : "",
          gives: l ? String(l.gives) : "",
          needs: String(l ? l.needs : k.takes ? k.takes.n : ""),
        };
        rows();
      }
      if (l) {
        var n = before(l),
          spare = n * l.gives - l.needs,
          sum = whole(k, n),
          hour = rate(k),
          failed = l.feed.failed;
        add(
          parent,
          "p",
          "",
          n +
            (n === 1 ? " run" : " runs") +
            " of " +
            l.from +
            (n === 1 ? " gives " : " give ") +
            n * l.gives +
            ", and one turn-in takes " +
            l.needs +
            (k.takes ? " " + k.takes.name : "") +
            "." +
            (spare ? " That leaves " + spare + " for the next one." : "")
        );
        if (!sum.time)
          add(
            parent,
            "p",
            "bad",
            "No finished run of " +
              (l.feed.usual ? k.title : l.from) +
              " was timed yet, so there is no number for an hour."
          );
        else {
          var line = function (name, time, paid, cls) {
            var row = add(parent, "div", "rn-sum" + (cls || ""));
            add(row, "span", "", name);
            add(row, "b", "", clock(time));
            add(row, "em", "", paid ? group(paid) + " aUEC" : "pay not known");
          };
          line(
            n + "× " + l.from,
            sum.feed,
            l.feed.paid && n * l.feed.paid.paid
          );
          line("This mission", k.usual, k.paid && k.paid.paid * sum.works);
          line("Together", sum.time, sum.paid, " all");
          if (failed)
            add(
              parent,
              "p",
              "",
              "The time counts that " +
                failed +
                " of " +
                (l.feed.done + failed) +
                " runs of " +
                l.from +
                " failed."
            );
          if (hour.paid) {
            var text =
              group(hour.paid) +
              " aUEC an hour. With the goods in storage already, the turn-in alone is " +
              group(rate(k, 0).paid) +
              ".";
            if (spare)
              text +=
                " If you keep going and use what is left over, it is " +
                group(rate(k, l.needs / l.gives).paid) +
                ".";
            add(parent, "p", "", text);
          }
        }
      }
      if (!view.control) return;
      var acts = add(parent, "div", "rn-acts");
      button(acts, l ? "Change" : "Set the mission they come from", open);
      if (l)
        button(acts, "Remove", function () {
          open();
          send(k.title, null);
        });
    }
    function detail(parent, k) {
      var d = add(parent, "div", "rn-detail"),
        r = rate(k),
        facts = [];
      if (k.timed > 1) facts.push("Slowest " + clock(k.slow));
      if (k.done + k.failed)
        facts.push(
          Math.round(r.works * 100) + "% of " + (k.done + k.failed) + " worked"
        );
      if (k.left) facts.push(k.left + " given up or lost at a logout");
      if (k.paid)
        facts.push(
          "Paid " +
            group(k.paid.paid) +
            " aUEC the last time, " +
            day(k.paid.at, now())
        );
      if (facts.length) add(d, "p", "", facts.join(" · "));
      goods(d, k);
      if (k.steps && k.steps.length) {
        var all = k.steps.reduce(function (sum, s) {
            // A step that few runs have counts by its share of them.
            return sum + (s.usual * s.n) / s.of;
          }, 0),
          of = k.steps[0].of;
        add(
          d,
          "h4",
          "",
          "Where the time goes \u00b7 " + of + (of === 1 ? " run" : " runs")
        );
        k.steps.forEach(function (s) {
          var row = add(d, "div", "rn-sum rn-part"),
            part = all ? (s.usual * s.n) / s.of / all : 0;
          add(row, "span", "", s.name || "Before the first step");
          add(row, "b", "", clock(s.usual));
          add(
            row,
            "em",
            "",
            Math.round(part * 100) +
              "%" +
              (s.n < s.of ? " \u00b7 " + s.n + " of " + s.of : "")
          );
          var bar = add(row, "i", ""),
            fill = add(bar, "u", "");
          fill.style.width = Math.round(part * 100) + "%";
        });
      }
      if (k.times.length > 1) {
        add(d, "h4", "", "Last " + k.times.length + " times, newest first");
        var bars = add(d, "div", "rn-bars"),
          most = Math.max.apply(null, k.times);
        k.times.forEach(function (t) {
          var b = add(bars, "i", t <= k.usual ? "fast" : "");
          b.style.height = Math.max(8, Math.round((t / most) * 100)) + "%";
          b.title = clock(t);
        });
      }
      if (k.pool && k.pool.of) {
        add(
          d,
          "h4",
          "",
          "Blueprints it can give · you have " +
            k.pool.have +
            " of " +
            k.pool.of
        );
        if (k.pool.missing.length) {
          var missing = add(d, "div", "rn-missing");
          k.pool.missing.slice(0, 24).forEach(function (name) {
            add(missing, "i", "rn-chip bp", name);
          });
          if (k.pool.missing.length > 24)
            add(
              missing,
              "i",
              "rn-chip",
              "and " + (k.pool.missing.length - 24) + " more"
            );
          if (k.prints.dry > 0 && k.done > 0)
            add(
              d,
              "p",
              "",
              k.prints.runs
                ? k.prints.dry + " finished since the last new one."
                : "None came from the " + k.done + " finished here."
            );
        } else add(d, "p", "rn-good", "You have every blueprint it gives.");
      } else if (k.prints.names.length)
        add(d, "p", "", "Blueprints it gave you: " + k.prints.names.join(", "));
      if (k.pickup && k.pickup.places.length) {
        add(d, "h4", "", "Where you picked it up");
        var from = add(d, "div", "rn-places");
        k.pickup.places.slice(0, 12).forEach(function (p) {
          var chip = add(
            from,
            "i",
            "rn-chip",
            p.name ? spot(p) : p.system + ", no station known"
          );
          add(chip, "b", "", "×" + p.n);
        });
        if (k.pickup.places.length > 12)
          add(
            from,
            "i",
            "rn-chip",
            "and " + (k.pickup.places.length - 12) + " more"
          );
        if (k.pickup.unknown)
          add(
            add(from, "i", "rn-chip", "Unknown"),
            "b",
            "",
            "×" + k.pickup.unknown
          );
      }
      add(d, "h4", "", "Latest runs");
      k.recent.forEach(function (run) {
        var line = add(d, "div", "rn-run " + run.how),
          what =
            run.how === "done"
              ? run.took
                ? clock(run.took)
                : "Done"
              : run.how === "failed"
                ? "Failed"
                : run.how === "open"
                  ? "Held now"
                  : run.how === "lost"
                    ? "Never finished"
                    : "Given up";
        add(line, "span", "", day(run.at, now()));
        add(line, "b", "", what);
        add(line, "small", run.place ? "" : "none", where(run.place));
        if (run.prints.length) add(line, "em", "", run.prints.join(", "));
      });
    }
    function rows() {
      list.textContent = "";
      if (!view) return;
      if (!view.kinds.length) {
        add(
          list,
          "p",
          "rn-idle",
          view.left
            ? "Still reading older logs."
            : days
              ? "No contract in the last " +
                days +
                " days. All shows every one in the logs."
              : "No contract in the logs yet. Accept one in the game and it shows up here."
        );
        return;
      }
      var table = add(list, "table", ""),
        head = add(add(table, "thead", ""), "tr", "");
      COLUMNS.forEach(function (column, i) {
        var cell = add(
            head,
            "th",
            i ? (column.id === "place" ? "c" : "num c") + i : ""
          ),
          mine = column.id === by,
          tap = add(cell, "button", "rn-head" + (mine ? " on" : ""));
        tap.type = "button";
        add(tap, "span", "", column.name);
        add(tap, "i", "", mine ? (up ? "\u25B2" : "\u25BC") : "");
        if (mine)
          cell.setAttribute("aria-sort", up ? "ascending" : "descending");
        tap.onclick = function () {
          up = mine ? !up : !!column.up;
          by = column.id;
          store("runs.sort", by + (up ? " up" : " down"));
          rows();
        };
      });
      var body = add(table, "tbody", "");
      sorted(view.kinds, by, up).forEach(function (k) {
        var key = k.title + "|" + k.tags.join("|"),
          row = add(body, "tr", "rn-kind" + (opened === key ? " open" : "")),
          name = add(row, "td", "rn-name"),
          r = rate(k);
        row.setAttribute("tabindex", "0");
        row.setAttribute("role", "button");
        row.setAttribute("aria-expanded", String(opened === key));
        add(name, "b", "", k.title);
        chips(name, k.tags);
        if (k.closed)
          add(
            name,
            "i",
            "rn-chip closed",
            k.closed.past
              ? "not offered any more at your rank"
              : "needs " + k.closed.needs
          );
        if (k.link)
          add(
            name,
            "i",
            "rn-chip link",
            "after " + before(k.link) + "× " + k.link.from
          );
        var count = add(row, "td", "num c1");
        add(count, "b", "", String(k.done));
        if (k.failed) add(count, "small", "bad", k.failed + " failed");
        else if (k.left) add(count, "small", "", k.left + " not");
        var usual = add(row, "td", "num c2", k.usual ? clock(k.usual) : "–"),
          all = k.link ? whole(k, before(k.link)).time : 0;
        if (all) add(usual, "small", "", clock(all) + " in all");
        add(row, "td", "num c3", k.best && k.timed > 1 ? clock(k.best) : "–");
        add(row, "td", "num c4", r.rep ? group(r.rep) : "–");
        add(row, "td", "num c5", r.paid ? group(r.paid) : "–");
        var prints = add(row, "td", "num c6");
        if (k.pool && k.pool.of) {
          add(
            prints,
            "b",
            k.pool.have >= k.pool.of ? "good" : "",
            k.pool.have + " / " + k.pool.of
          );
          if (k.pool.have < k.pool.of && k.prints.dry > 2)
            add(prints, "small", "", k.prints.dry + " dry");
        } else
          prints.textContent = k.prints.names.length
            ? "+" + k.prints.names.length
            : k.blueprint
              ? "?"
              : "–";
        var from = add(row, "td", "c7"),
          top = k.pickup && k.pickup.places[0];
        if (top) {
          add(from, "span", "", top.name || top.system);
          add(
            from,
            "small",
            "",
            [
              top.name ? top.system : "no station",
              k.n > 1 ? top.n + " of " + k.n : "",
            ]
              .filter(Boolean)
              .join(" · ")
          );
        } else add(from, "span", "none", "Unknown");
        add(row, "td", "num c8", day(k.last, now()));
        row.onclick = function () {
          opened = opened === key ? "" : key;
          form = null;
          rows();
        };
        row.onkeydown = function (e) {
          if (e.keyCode === 13 || e.keyCode === 32) {
            e.preventDefault();
            row.onclick();
          }
        };
        if (opened === key) {
          var cell = add(add(body, "tr", "rn-more"), "td", "");
          cell.setAttribute("colspan", String(COLUMNS.length));
          detail(cell, k);
        }
      });
    }
    function draw() {
      marks();
      note.textContent = failed
        ? "Dogleg did not answer. Trying again."
        : view && view.left
          ? "Reading older logs: " +
            view.left +
            " still to go. The numbers grow until then."
          : "";
      note.className = "rn-note" + (failed ? " bad" : "");
      if (!view) return;
      drawClocks();
      drawSession();
      // What is being typed stays. The table catches up when that is done.
      if (!form) rows();
    }
    function load() {
      if (stopped) return;
      var path =
        "/api/runs?" +
        (days ? "days=" + days + "&" : "") +
        (view ? "seen=" + view.mark : "");
      request(path, function (status, value) {
        if (stopped) return;
        var was = failed;
        failed = status !== 200 && status !== 204;
        if (status === 200 && value && value.kinds) {
          view = value;
          ahead = value.now - new Date().getTime();
          draw();
        } else if (failed !== was) draw();
      });
    }
    marks();
    add(list, "p", "rn-idle", "Reading the game logs.");
    load();
    poll = window.setInterval(load, 4000);
    tick = window.setInterval(ticked, 1000);
    return function () {
      stopped = true;
      window.clearInterval(poll);
      window.clearInterval(tick);
      box.textContent = "";
    };
  }
  window.DoglegRuns = {
    build: build,
    rate: rate,
    before: before,
    whole: whole,
    pace: pace,
    clock: clock,
    sorted: sorted,
    where: where,
  };
})();

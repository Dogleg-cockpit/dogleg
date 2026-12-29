// The Hangar on the iPad: every ship in one table, and one ship on a tap,
// with what the logs, the recordings and Earnings know of it. It only reads.
// Editing stays on the laptop. Plain ES5 for iOS 9 Safari, with no grid.
(function () {
  "use strict";
  var MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
    // A first tap on a heading sorts names from A and the rest from the most.
    COLUMNS = [
      { id: "name", name: "Ship", up: true },
      { id: "last", name: "Last flown" },
      { id: "days", name: "Days" },
      { id: "jumps", name: "Jumps" },
      { id: "air", name: "Recorded" },
      { id: "net", name: "Profit" },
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
    x.send(null);
  }
  function two(n) {
    return (n < 10 ? "0" : "") + n;
  }
  function group(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  function signed(n) {
    return (n > 0 ? "+" : n < 0 ? "−" : "") + group(Math.abs(n));
  }
  function span(ms) {
    var m = Math.floor(ms / 60000);
    return m < 60
      ? m + " min"
      : Math.floor(m / 60) + " h " + two(m % 60) + " min";
  }
  // "today", "yesterday", "5 days ago", then the date.
  function ago(at, now) {
    var midnight = function (t) {
        return new Date(t).setHours(0, 0, 0, 0);
      },
      days = Math.round((midnight(now) - midnight(at)) / 86400000),
      d = new Date(at);
    if (days <= 0) return "today";
    if (days === 1) return "yesterday";
    if (days < 14) return days + " days ago";
    return (
      d.getDate() +
      " " +
      MONTHS[d.getMonth()] +
      (d.getFullYear() === new Date(now).getFullYear()
        ? ""
        : " " + d.getFullYear())
    );
  }
  // One line of the table. What nothing is known of is null.
  function line(ship, facts) {
    var log = facts && facts.log,
      money = facts && facts.money;
    return {
      ship: ship,
      facts: facts,
      name: ship.label || ship.model,
      last: log ? log.last : null,
      days: log ? log.days : null,
      jumps: log ? log.jumps : null,
      air: ship.details.totals.airborne || null,
      net: money ? money.earned - money.cost : null,
    };
  }
  // A line with nothing in the column stays at the bottom either way.
  function sorted(rows, by, up) {
    return rows.slice().sort(function (a, b) {
      var x = a[by],
        y = b[by];
      if (x === null || y === null) return (x === null) - (y === null);
      if (typeof x === "string") {
        x = x.toLowerCase();
        y = y.toLowerCase();
      }
      return x === y ? 0 : x < y === !!up ? -1 : 1;
    });
  }
  function build(box, close) {
    box.textContent = "";
    var root = add(box, "div", "career ships"),
      bar = add(root, "div", "cr-bar"),
      title = add(bar, "b", "", "Hangar"),
      back = add(bar, "button", "cr-close sh-back", "All ships"),
      note = add(root, "p", "cr-note"),
      body = add(root, "div", ""),
      by = "last",
      up = false,
      open = null,
      book = null,
      known = null,
      gone = false;
    back.type = "button";
    back.onclick = function () {
      open = null;
      draw();
    };
    function rows() {
      return book.ships.map(function (s) {
        return line(s, known && known.facts[s.id]);
      });
    }
    function draw() {
      if (!book) return;
      body.textContent = "";
      var now = new Date().getTime(),
        all = rows(),
        one = all.filter(function (r) {
          return r.ship.id === open;
        })[0];
      back.style.display = one ? "" : "none";
      title.textContent = one ? one.name : "Hangar";
      box.scrollTop = 0;
      if (one) detail(one, now);
      else table(all, now);
    }
    function table(all, now) {
      if (!all.length) {
        add(body, "p", "cr-idle", "No ship in the Hangar yet.");
        return;
      }
      var t = add(body, "table", "sh-table"),
        head = add(add(t, "thead"), "tr"),
        rest = add(t, "tbody");
      COLUMNS.forEach(function (c, i) {
        var th = add(head, "th", i ? "num" : ""),
          b = add(
            th,
            "button",
            "",
            c.name + (c.id === by ? (up ? " ▲" : " ▼") : "")
          );
        b.type = "button";
        b.onclick = function () {
          up = c.id === by ? !up : !!c.up;
          by = c.id;
          draw();
        };
      });
      sorted(all, by, up).forEach(function (r) {
        var row = add(rest, "tr"),
          name = add(row, "td");
        add(name, "b", "", r.name);
        add(
          name,
          "small",
          "",
          r.ship.kind +
            (r.ship.kind === "Rented" && r.ship.expires
              ? " until " + r.ship.expires
              : "") +
            (r.ship.label ? " · " + r.ship.model : "")
        );
        add(row, "td", "num", r.last ? ago(r.last, now) : "–");
        add(row, "td", "num", r.days === null ? "–" : group(r.days));
        add(row, "td", "num", r.jumps === null ? "–" : group(r.jumps));
        add(row, "td", "num", r.air ? span(r.air) : "–");
        add(
          row,
          "td",
          "num" + (r.net === null ? "" : r.net < 0 ? " out" : " in"),
          r.net === null ? "–" : signed(r.net)
        );
        row.onclick = function () {
          open = r.ship.id;
          draw();
        };
      });
    }
    function detail(r, now) {
      var s = r.ship,
        d = s.details,
        t = d.totals,
        f = r.facts,
        m = f && f.money;
      add(
        body,
        "p",
        "",
        [
          s.maker,
          s.label ? s.model : "",
          s.kind,
          d.source,
          s.expires ? "until " + s.expires : "",
        ]
          .filter(Boolean)
          .join(" · ")
      );
      var left = add(body, "div", "sh-col"),
        right = add(body, "div", "sh-col");
      function list(parent, heading, lines) {
        if (!lines.length) return;
        add(parent, "h3", "", heading);
        var ul = add(parent, "div", "sh-list");
        lines.forEach(function (l) {
          var row = add(ul, "div");
          add(row, "b", l[2] || "", l[1]);
          add(row, "span", "", l[0]);
        });
      }
      function bars(groups, sign, cls) {
        return groups.map(function (g) {
          return [g.name + " × " + g.n, sign + group(g.sum), cls];
        });
      }
      list(
        left,
        "From your game logs",
        r.last
          ? [
              ["Last flown", ago(r.last, now)],
              ["First flown", ago(f.log.first, now)],
              ["Days flown", group(r.days)],
              ["Quantum jumps", group(r.jumps)],
            ]
          : []
      );
      list(
        left,
        "Recorded flights",
        t.segments
          ? [
              ["Airborne", span(t.airborne)],
              ["Distance", t.measured ? group(t.meters / 1000) + " km" : "–"],
              ["Takeoffs and landings", t.takeoffs + " / " + t.landings],
            ]
          : []
      );
      (f ? f.aboard : []).forEach(function (a) {
        list(
          left,
          a.cargo ? "Cargo on board" : "Left in " + a.name,
          a.items.map(function (i) {
            return [i.name, group(i.n)];
          })
        );
        if (a.shared || a.newer)
          add(
            left,
            "p",
            "",
            a.newer
              ? "A newer hull was seen since, so it may be gone."
              : "It could be in another ship of this name."
          );
      });
      list(
        left,
        "What happened to it",
        (f ? f.lost : [])
          .map(function (l) {
            return [l.at, "Destroyed with you aboard"];
          })
          .concat(
            (f ? f.claims : []).map(function (at) {
              return [at, "Claimed on insurance"];
            }),
            (f ? f.rented : []).map(function (x) {
              return [x.at, "Rented, " + group(x.price) + " aUEC"];
            })
          )
          .sort(function (a, b) {
            return b[0] - a[0];
          })
          .slice(0, 6)
          .map(function (e) {
            return [e[1], ago(e[0], now)];
          })
      );
      list(
        left,
        "Record",
        [
          ["Stored at", d.location],
          ["Insurance", d.insurance],
        ].filter(function (l) {
          return l[1];
        })
      );
      add(right, "h3", "", "Profit");
      if (m) {
        add(
          right,
          "div",
          "sh-big" + (r.net < 0 ? " out" : " in"),
          signed(r.net)
        );
        add(
          right,
          "p",
          "",
          "aUEC after ship costs, first payment " +
            ago(m.since, now) +
            (f.same > 1 ? ". All " + f.same + " of this kind together." : ".")
        );
        list(
          right,
          "Earned and cost",
          bars(m["in"], "+", "in").concat(bars(m.out, "−", "out"))
        );
        list(
          right,
          "Latest payments",
          m.rows.slice(0, 8).map(function (p) {
            return [
              p.label + ", " + ago(p.at, now),
              signed(p.amount),
              p.amount < 0 ? "out" : "in",
            ];
          })
        );
      } else
        add(
          right,
          "p",
          "",
          known ? "No payment or cost has this ship behind it yet." : "Loading"
        );
    }
    function failed(code) {
      note.className = "cr-note bad";
      note.textContent =
        code === 403
          ? "Pair this display for controls to see the Hangar."
          : "The Hangar did not answer. Close it and try again.";
    }
    note.textContent = "Loading";
    back.style.display = "none";
    request("/api/hangar", function (code, value) {
      if (gone) return;
      if (code !== 200 || !value) {
        failed(code);
        return;
      }
      note.textContent = "";
      book = value;
      draw();
    });
    request(
      "/api/fleet?tz=" + -new Date().getTimezoneOffset(),
      function (code, value) {
        if (gone || code !== 200 || !value) return;
        known = value;
        draw();
      }
    );
    return function () {
      gone = true;
      box.textContent = "";
    };
  }
  window.DoglegShips = { build: build, line: line, sorted: sorted, ago: ago };
})();

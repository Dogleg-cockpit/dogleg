// Earnings on the iPad: runs, ships, sessions, the income since summer and
// the savings goal, from the same answers as the laptop's page. What needs a
// keyboard or cannot be taken back stays there: yield typed by hand, deleting
// and the backups. It sends no game commands. Plain ES5 for iOS 9 Safari.
(function () {
  "use strict";
  var MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
    DAYS = "Sun Mon Tue Wed Thu Fri Sat".split(" "),
    TABS = [
      ["jobs", "Jobs"],
      ["ships", "Ships"],
      ["sessions", "Sessions"],
      ["past", "Since summer"],
      ["goal", "Goal"],
    ],
    VIEWS = [
      ["months", "Months"],
      ["goods", "Goods"],
      ["places", "Places"],
      ["sales", "Every sale"],
      ["pays", "Contract pay"],
    ],
    STAGES = {
      working: "In progress",
      refining: "At the refinery",
      collect: "Ready to pick up",
      stored: "In storage",
      hauling: "On the ship",
      selling: "Selling",
      confirm: "All sold?",
      done: "Done",
    },
    // Rows drawn at first. An old iPad is slow with hundreds.
    PAGE = 60;
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  function button(parent, cls, text, run) {
    var b = add(parent, "button", cls, text);
    b.type = "button";
    b.onclick = run;
    return b;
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
  function two(n) {
    return (n < 10 ? "0" : "") + n;
  }
  function group(n) {
    var text = String(Math.round(Math.abs(n)));
    return (
      (Math.round(n) < 0 ? "\u2212" : "") +
      text.replace(/\B(?=(\d{3})+(?!\d))/g, ",")
    );
  }
  function signed(n) {
    return (Math.round(n) > 0 ? "+" : "") + group(n);
  }
  function clock(at) {
    var d = new Date(at);
    return two(d.getHours()) + ":" + two(d.getMinutes());
  }
  function day(at) {
    var d = new Date(at);
    return d.getDate() + " " + MONTHS[d.getMonth()];
  }
  function when(at) {
    return DAYS[new Date(at).getDay()] + " " + day(at) + ", " + clock(at);
  }
  function span(ms) {
    var m = Math.max(0, Math.floor(ms / 60000));
    return m < 60 ? m + " min" : Math.floor(m / 60) + " h " + (m % 60) + " min";
  }
  // The same, or days once it is that long.
  function lasting(ms) {
    var m = Math.max(0, Math.round(ms / 60000));
    return m < 48 * 60
      ? span(m * 60000)
      : Math.floor(m / 1440) + " days " + Math.floor((m % 1440) / 60) + " h";
  }
  // Amounts of goods come in hundredths of an SCU.
  function scu(n) {
    var rest = Math.round(n) % 100;
    return (
      group(Math.floor(Math.round(n) / 100)) +
      (rest ? "." + two(rest).replace(/0$/, "") : "") +
      " SCU"
    );
  }
  function sum(list, key) {
    return list.reduce(function (n, x) {
      return n + x[key || "amount"];
    }, 0);
  }
  function shop(place) {
    return place.replace(/ Refinery OreSales$/, "");
  }
  // The figures of one run, as the laptop's card works them out.
  function figures(job) {
    var haul = job.haul,
      costs = job.fees + (haul ? haul.cost : 0),
      spent = job.worked + (haul ? haul.time : 0),
      sold = job.sales.length > 0;
    return {
      name: job.work + " \u00b7 " + when(job.start),
      costs: costs,
      net: sold || costs ? job.earned - costs : null,
      spent: spent,
      hourly:
        sold && job.worked >= 300000
          ? ((job.earned - costs) * 3600000) / spent
          : null,
    };
  }
  // What each ship earned and cost, and the income no ship is known for.
  function fleet(data) {
    var ships = {},
      list = [],
      lost = [],
      none = [];
    function of(id, name) {
      if (!ships["=" + id]) {
        ships["=" + id] = { id: id, name: name, income: [], costs: [] };
        list.push(ships["=" + id]);
      }
      return ships["=" + id];
    }
    data.jobs
      .filter(function (j) {
        return j.earned > 0;
      })
      .map(function (j) {
        return {
          at: j.start,
          amount: j.earned - j.fees,
          label: figures(j).name,
          group: j.work,
          why: j.fees ? "after refinery fees" : "job",
          pick: { job: j.id },
          ship: j.ship,
        };
      })
      .concat(
        data.takes.map(function (t) {
          return {
            at: t.at,
            amount: t.amount,
            label: t.label || t.group,
            group: t.group,
            why:
              when(t.at) +
              (t.picked
                ? " \u00b7 set by you"
                : " \u00b7 the ship you flew last"),
            pick: { take: t.id },
            ship: t.ship,
          };
        })
      )
      .sort(function (a, b) {
        return b.at - a.at;
      })
      .forEach(function (r) {
        if (!r.ship) lost.push(r);
        else if (!r.ship["class"]) none.push(r);
        else of(r.ship["class"], r.ship.ship).income.push(r);
      });
    data.spent.forEach(function (s) {
      if (s["for"] === "service") of(s["class"], s.ship).costs.push(s);
    });
    data.parts.forEach(function (p) {
      if (p["class"])
        of(p["class"], p.ship).costs.push({
          at: p.at,
          amount: p.amount,
          what: "Weapons and parts",
          part: true,
        });
    });
    list.forEach(function (s) {
      s.earned = sum(s.income);
      s.cost = sum(s.costs);
      s.costs.sort(function (a, b) {
        return b.at - a.at;
      });
    });
    return { ships: list, lost: lost, none: none };
  }
  // Sums of a list by a name: { name, n, sum }, the largest first.
  function by(list, key) {
    var seen = {},
      out = [];
    list.forEach(function (x) {
      var name = key(x),
        s = seen["=" + name];
      if (!s) out.push((s = seen["=" + name] = { name: name, n: 0, sum: 0 }));
      s.n++;
      s.sum += x.amount;
    });
    return out.sort(function (a, b) {
      return b.sum - a.sum;
    });
  }
  // The same mix of services counts together, however it was typed.
  function kind(cost) {
    return cost.what.split(", ").sort().join(", ");
  }
  // Past sales by month, goods or place.
  function sums(sales, key) {
    var seen = {},
      out = [];
    sales.forEach(function (s) {
      var name = key(s),
        r = seen["=" + name];
      if (!r)
        out.push(
          (r = seen["=" + name] =
            {
              name: name,
              n: 0,
              scu: 0,
              paid: 0,
              pay: null,
              at: s.at,
              last: 0,
            })
        );
      r.n++;
      r.scu += s.scu;
      r.paid += s.paid;
      r.at = Math.min(r.at, s.at);
      r.last = Math.max(r.last, s.at);
    });
    return out;
  }

  function build(box, close) {
    box.textContent = "";
    var root = add(box, "div", "career earn"),
      bar = add(root, "div", "cr-bar"),
      note = add(root, "p", "cr-note"),
      body = add(root, "div", ""),
      tabs = {},
      tab = "jobs",
      data = null,
      past = null,
      plan = null,
      // What each tab was drawn from, so an answer with no news draws nothing.
      drawn = "",
      session = null,
      finished = false,
      view = "months",
      editing = false,
      picker = null,
      opened = "",
      limit = PAGE,
      sorts = {},
      busy = false,
      gone = false,
      // The note says that the PC did not answer. The next answer clears it.
      lost = false,
      turn = 0,
      timer;
    TABS.forEach(function (t) {
      tabs[t[0]] = button(bar, "er-tab", t[1], function () {
        tab = t[0];
        opened = "";
        limit = PAGE;
        editing = false;
        note.textContent = "";
        draw(true);
        load();
        box.scrollTop = 0;
      });
    });

    function say(text, bad) {
      note.textContent = text;
      note.className = "cr-note" + (bad ? " bad" : "");
    }
    // Where this tab's figures come from.
    function source() {
      return tab === "past"
        ? "/api/past"
        : tab === "goal"
          ? "/api/goal"
          : "/api/earnings" +
            (tab === "sessions" && session ? "?session=" + session : "");
    }
    function load() {
      clearTimeout(timer);
      if (gone) return;
      timer = setTimeout(load, tab === "past" ? 20000 : 5000);
      if (document.hidden || busy) return;
      var mine = ++turn,
        path = source(),
        was = tab;
      if (tab === "past" && past) path += "?seen=" + past.mark;
      request(path, null, function (code, value) {
        // An answer from before a change, or for another tab.
        if (gone || mine !== turn) return;
        if (code === 200 && value) {
          if (was === "past") past = value;
          else if (was === "goal") plan = value;
          else data = value;
          if (lost) say("");
          lost = false;
          draw();
        } else if (code !== 204) {
          if (code === 404) session = null;
          lost = true;
          say(
            code === 403
              ? "Pair this display for controls to see earnings."
              : "Earnings did not answer. Trying again.",
            true
          );
        }
      });
    }
    // Sends one change and draws what comes back.
    function send(path, change, done) {
      if (busy) return;
      busy = true;
      turn++;
      say("");
      request(path, change, function (code, value) {
        busy = false;
        if (gone) return;
        if (code === 200 && value) {
          if (path === "/api/goal") plan = value;
          else if (tab !== "sessions") data = value;
          if (done) done();
        } else
          say(
            {
              400: "Check what you typed.",
              403: "Pair this display for controls to change this.",
              404: "That is no longer in the report.",
              409: "That does not fit there.",
            }[code] || "Not saved. Check the connection.",
            true
          );
        // After a slip the goal's form keeps what was typed.
        if (tab !== "goal" || (code === 200 && value)) draw(true);
        load();
      });
    }
    // Something typed and not sent yet, which a new drawing would lose.
    function typing() {
      if (tab === "goal" && plan && (editing || !plan.goal))
        return !!body.querySelector(".er-form");
      var fields = body.getElementsByTagName("input"),
        i;
      for (i = 0; i < fields.length; i++) if (fields[i].value) return true;
      return false;
    }
    function draw(force) {
      var from = tab === "past" ? past : tab === "goal" ? plan : data,
        at = document.activeElement,
        key,
        scroll;
      TABS.forEach(function (t) {
        tabs[t[0]].setAttribute("aria-pressed", String(t[0] === tab));
      });
      // A list of choices or a field in use would close when drawn again.
      if (
        !force &&
        at &&
        root.contains(at) &&
        /^(INPUT|SELECT)$/.test(at.tagName)
      )
        return;
      if (!force && typing()) return;
      key = tab + JSON.stringify(from);
      if (!force && key === drawn) return;
      drawn = key;
      scroll = box.scrollTop;
      if (picker) picker.stop();
      picker = null;
      body.textContent = "";
      if (!from) add(body, "p", "cr-idle", "Loading");
      else
        ({
          jobs: jobs,
          ships: ships,
          sessions: sessions,
          past: since,
          goal: goal,
        })[tab]();
      box.scrollTop = scroll;
    }

    // ---- parts ---------------------------------------------------------
    // Lines of [text, value, tone, small, extra(row)].
    function list(parent, heading, lines) {
      if (!lines.length) return;
      if (heading) add(parent, "h3", "", heading);
      var all = add(parent, "div", "sh-list");
      lines.forEach(function (l) {
        var row = add(all, "div");
        if (l[1] != null) add(row, "b", l[2] || "", l[1]);
        // Before the words, so it floats beside the figure on the same line.
        if (l[4]) l[4](add(row, "div", "er-act"));
        add(row, "span", "", l[0]);
        if (l[3]) add(row, "small", "", l[3]);
      });
    }
    function table(name, start, o) {
      var sort = sorts[name] || (sorts[name] = { by: start, down: true }),
        n;
      if (!o.rows.length) return add(body, "p", "cr-idle", o.empty);
      o.label = name;
      o.cls = "er-table";
      o.sort = sort;
      o.redraw = function () {
        draw(true);
      };
      if (o.detail) {
        o.opened = opened;
        o.open = function (id) {
          opened = id;
          draw(true);
        };
      }
      o.limit = limit;
      n = window.DoglegTable.draw(body, o);
      if (n > limit)
        button(
          body,
          "cr-more",
          "Show more, " + (n - limit) + " left",
          function () {
            limit += PAGE * 2;
            draw(true);
          }
        );
    }
    function tiles(lines) {
      var all = add(body, "div", "cr-tiles er-tiles");
      lines.forEach(function (l) {
        var t = add(all, "div", "cr-tile");
        add(t, "small", "", l[0]);
        add(t, "b", l[2] || "", l[1]);
      });
    }
    // A row of choices, the one in use lit.
    function choices(options, now, pick) {
      var all = add(body, "div", "er-row");
      options.forEach(function (o) {
        button(all, "", o[1], function () {
          pick(o[0]);
        }).setAttribute("aria-pressed", String(o[0] === now));
      });
      return all;
    }
    function shipPick(row, r) {
      var select = add(row, "select", ""),
        known = {};
      select.setAttribute("aria-label", "Ship for " + r.label);
      if (!r.ship) {
        add(select, "option", "", "Which ship?").value = "?";
        select.options[0].disabled = true;
      }
      data.ships
        .concat(
          r.ship && r.ship["class"] ? [[r.ship.ship, r.ship["class"]]] : []
        )
        .forEach(function (s) {
          if (known["=" + s[1]]) return;
          known["=" + s[1]] = true;
          add(select, "option", "", s[0]).value = s[1];
        });
      add(select, "option", "", "No ship").value = "";
      select.value = r.ship ? r.ship["class"] : "?";
      select.onchange = function () {
        var change = { op: "ship", class: select.value };
        if (r.pick.job != null) change.job = r.pick.job;
        else change.take = r.pick.take;
        select.blur();
        send("/api/jobs", change);
      };
    }
    // Payments nobody explained are asked about behind the balance.
    function unsaid() {
      if (!data.open.length) return;
      var row = add(body, "div", "er-ask");
      add(
        row,
        "span",
        "",
        data.open.length === 1
          ? "One payment is not explained yet."
          : data.open.length + " payments are not explained yet."
      );
      button(row, "", "Answer", function () {
        document.querySelector(".wallet").click();
      });
    }

    // ---- Jobs ----------------------------------------------------------
    function jobs() {
      unsaid();
      var open = data.jobs.filter(function (j) {
          return !j.done;
        }),
        done = data.jobs.filter(function (j) {
          return j.done;
        }),
        row = choices(
          [
            [false, "Open " + open.length],
            [true, "Closed " + done.length],
          ],
          finished,
          function (on) {
            finished = on;
            opened = "";
            limit = PAGE;
            draw(true);
          }
        );
      if (window.DoglegLoad && window.DoglegLoad.open)
        button(row, "", "Load to sell", window.DoglegLoad.open);
      table(finished ? "Closed runs" : "Open runs", "Run", {
        rows: finished ? done : open,
        id: function (j) {
          return "j" + j.id;
        },
        mark: function (j) {
          return j.stage === "collect" || j.stage === "confirm" ? "mine" : "";
        },
        empty: finished
          ? "No closed run yet."
          : "No open run. One starts by itself after a minute of mining or salvage, a finished refinery order, or a sale of ore or salvage.",
        columns: [
          {
            name: "Run",
            down: true,
            text: function (j) {
              return figures(j).name;
            },
            sub: function (j) {
              return j.done && j.kept
                ? "Done \u00b7 not all sold"
                : STAGES[j.stage];
            },
            by: function (j) {
              return j.start;
            },
          },
          {
            name: "Time",
            number: true,
            text: function (j) {
              return figures(j).spent ? span(figures(j).spent) : "";
            },
            by: function (j) {
              return figures(j).spent || null;
            },
          },
          {
            name: "Sold",
            number: true,
            text: function (j) {
              return j.sales.length ? group(j.earned) : "";
            },
            by: function (j) {
              return j.sales.length ? j.earned : null;
            },
          },
          {
            name: "Costs",
            number: true,
            text: function (j) {
              return figures(j).costs ? group(-figures(j).costs) : "";
            },
            by: function (j) {
              return figures(j).costs || null;
            },
          },
          {
            name: "Profit",
            number: true,
            text: function (j) {
              var net = figures(j).net;
              return net == null ? "" : signed(net);
            },
            tone: function (j) {
              return figures(j).net > 0
                ? "good"
                : figures(j).net < 0
                  ? "warn"
                  : "";
            },
            by: function (j) {
              return figures(j).net;
            },
          },
          {
            name: "Per hour",
            number: true,
            text: function (j) {
              var n = figures(j).hourly;
              return n == null ? "" : group(n);
            },
            by: function (j) {
              return figures(j).hourly;
            },
          },
        ],
        detail: job,
      });
      if (!finished && data.refining.length) {
        data.refining.forEach(function (b) {
          order(body, b, "At the refinery, run not known");
        });
        add(body, "p", "", "Open Load to sell to pick its run.");
      }
      add(
        body,
        "p",
        "er-foot",
        "Runs, refinery orders and sales come from the game's log and the refinery's screen. Profit is after refinery fees, claims and the haul. Delete a run on the laptop."
      );
    }
    function order(parent, b, heading) {
      list(
        parent,
        heading || "Refinery order",
        [
          [
            b.place,
            scu(sum(b.goods)),
            "",
            (b.picked
              ? "picked up"
              : (b.due <= new Date().getTime() ? "ready since " : "ready ") +
                when(b.due)) +
              (b.whole ? "" : " \u00b7 not every line was read"),
          ],
        ].concat(
          b.goods.map(function (g) {
            return [
              g.name,
              scu(g.amount),
              "",
              g.quality === null ? "" : "quality " + g.quality,
            ];
          })
        )
      );
    }
    function job(parent, j) {
      var haul = j.haul,
        wrecks = {},
        goods = {},
        sold = [],
        lines = [],
        others = data.jobs.filter(function (o) {
          return o.id !== j.id && o.work === j.work && !o.done;
        }),
        foot;
      if (j.stage === "confirm")
        add(
          parent,
          "p",
          "",
          "Nothing sold for a while. If everything is sold, close this run."
        );
      if (j.worked)
        lines.push(["In " + j.work.toLowerCase() + " mode", span(j.worked)]);
      if (j.claims.length)
        lines.push([
          j.claims.length === 1
            ? "Salvage claim"
            : j.claims.length + " salvage claims",
          group(-sum(j.claims)),
          "out",
        ]);
      if (j.wrecks.length) {
        j.wrecks.forEach(function (w) {
          wrecks[w.ship] = (wrecks[w.ship] || 0) + 1;
        });
        lines.push([
          "Wrecks broken up",
          group(j.wrecks.length),
          "",
          Object.keys(wrecks)
            .map(function (s) {
              return s + (wrecks[s] > 1 ? " \u00d7 " + wrecks[s] : "");
            })
            .join(", "),
        ]);
      }
      if (j.landed) lines.push(["Landed with the load", when(j.landed)]);
      if (j.orders.length)
        lines.push(["Refinery fees", group(-sum(j.orders)), "out"]);
      j.ready.forEach(function (r) {
        lines.push(["Refinery order finished, " + r.place, when(r.at)]);
      });
      if (haul)
        lines.push([
          "Hauled in " + haul.ships.join(", "),
          haul.cost ? group(-haul.cost) : span(haul.time),
          haul.cost ? "out" : "",
          haul.flights +
            (haul.flights === 1 ? " flight, " : " flights, ") +
            span(haul.time) +
            (haul.stops.length > 1
              ? " \u00b7 " + haul.stops.join(" \u2192 ")
              : ""),
        ]);
      list(parent, "The run", lines);
      j.batches.forEach(function (b) {
        order(parent, b);
      });
      j.sales.forEach(function (s) {
        if (!s.amount) return;
        if (!goods["=" + s.label])
          sold.push((goods["=" + s.label] = { name: s.label, sum: 0 }));
        goods["=" + s.label].sum += s.amount;
      });
      list(
        parent,
        "Sold",
        sold
          .sort(function (a, b) {
            return b.sum - a.sum;
          })
          .map(function (g) {
            return [g.name, signed(g.sum), "in"];
          })
          .concat(
            !j.done && j.earned > 0 && j.left.length
              ? [
                  [
                    "Not sold yet",
                    scu(sum(j.left)),
                    "",
                    j.left
                      .map(function (g) {
                        return g.name;
                      })
                      .join(", "),
                  ],
                ]
              : []
          )
      );
      list(
        parent,
        "Every sale",
        j.sales.map(function (s) {
          var raw = s.raw && !s.amount;
          return [
            raw ? "Raw ore sold" : s.label,
            raw ? "amount not seen" : signed(s.amount),
            raw ? "out" : "in",
            when(s.at) +
              " \u00b7 " +
              shop(s.place) +
              (s.paid ? " \u00b7 seen in your balance" : ""),
            function (row) {
              if (raw) return paid(row, s);
              var select = add(row, "select", "");
              select.setAttribute("aria-label", "Run for " + s.label);
              add(select, "option", "", "This run").value = String(j.id);
              others.forEach(function (o) {
                add(select, "option", "", figures(o).name).value = String(o.id);
              });
              add(select, "option", "", "A run of its own").value = "new";
              select.onchange = function () {
                var to = select.value;
                select.blur();
                send("/api/jobs", {
                  op: "move",
                  sale: s.id,
                  job: to === "new" ? null : Number(to),
                });
              };
            },
          ];
        })
      );
      foot = add(parent, "div", "er-row");
      if (j.done)
        button(foot, "", "Open again", function () {
          send("/api/jobs", { op: "reopen", job: j.id });
        });
      else {
        button(foot, "", "Close run", function () {
          send("/api/jobs", {
            op: "done",
            job: j.id,
            kept: j.left.length > 0,
          });
        });
      }
    }
    // Raw ore is logged without what it paid.
    function paid(row, s) {
      var field = add(row, "input", "");
      field.type = "tel";
      field.placeholder = "aUEC, 0 removes";
      field.setAttribute("aria-label", "What the raw ore paid in aUEC");
      button(row, "", "Save", function () {
        var n = whole(field.value);
        if (n === null) return say("Type the amount as a whole number.", true);
        send("/api/jobs", { op: "amount", sale: s.id, amount: n });
      });
    }
    function whole(text) {
      var plain = text.replace(/[\s,.]/g, "");
      return /^\d{1,15}$/.test(plain) ? Number(plain) : null;
    }

    // ---- Ships ---------------------------------------------------------
    function ships() {
      unsaid();
      var all = fleet(data);
      if (all.lost.length)
        list(body, "Which ship earned this?", all.lost.map(income));
      table("Ships", "Profit", {
        rows: all.ships,
        id: function (s) {
          return "s" + s.id;
        },
        empty: "No ship has earned or cost anything yet.",
        columns: [
          {
            name: "Ship",
            text: function (s) {
              return s.name;
            },
            sub: function (s) {
              return !s.income.length
                ? "No income yet"
                : s.earned > s.cost
                  ? "Pays its way"
                  : "Costs more than it earns";
            },
            by: function (s) {
              return s.name;
            },
          },
          {
            name: "Earned",
            number: true,
            text: function (s) {
              return s.earned ? group(s.earned) : "";
            },
            by: function (s) {
              return s.earned;
            },
          },
          {
            name: "Cost",
            number: true,
            text: function (s) {
              return s.cost ? group(-s.cost) : "";
            },
            by: function (s) {
              return s.cost;
            },
          },
          {
            name: "Profit",
            number: true,
            text: function (s) {
              return signed(s.earned - s.cost);
            },
            tone: function (s) {
              return s.earned > s.cost ? "good" : "warn";
            },
            by: function (s) {
              return s.earned - s.cost;
            },
          },
        ],
        detail: ship,
      });
      if (all.none.length)
        list(body, "Earned without a ship", all.none.map(income));
      add(
        body,
        "p",
        "er-foot",
        "The game names no ship for a payment, so this is worked out: the ship that did the work, or the one you flew last before the money came. Change it where that is wrong. Everything goes back one year at most."
      );
    }
    function income(r) {
      return [
        r.label,
        signed(r.amount),
        r.amount < 0 ? "out" : "in",
        r.why,
        function (row) {
          shipPick(row, r);
        },
      ];
    }
    function ship(parent, s) {
      list(
        parent,
        "By kind",
        by(s.income, function (r) {
          return r.group;
        })
          .map(function (g) {
            return [g.name + " \u00d7 " + g.n, signed(g.sum), "in"];
          })
          .concat(
            by(s.costs, kind).map(function (g) {
              return [g.name + " \u00d7 " + g.n, group(-g.sum), "out"];
            })
          )
      );
      more(parent, "What it earned", s.income.map(income));
      more(
        parent,
        "What it cost",
        s.costs.map(function (c) {
          return [
            c.what,
            group(-c.amount),
            "out",
            when(c.at) +
              (c.part
                ? ""
                : " \u00b7 " +
                  (!c.guess
                    ? "set by you"
                    : c.what === "Insurance"
                      ? "claim in the log"
                      : "worked out from the ship")),
            c.part
              ? null
              : function (row) {
                  undo(row, c.at, "Undo");
                },
          ];
        })
      );
    }
    // A long list shows its newest, and the rest on a tap.
    function more(parent, heading, lines) {
      var rest;
      list(parent, heading, lines.slice(0, 8));
      if (lines.length <= 8) return;
      rest = button(
        parent,
        "cr-more",
        "Show " + (lines.length - 8) + " more",
        function () {
          var box = document.createElement("div");
          parent.insertBefore(box, rest);
          parent.removeChild(rest);
          list(box, "", lines.slice(8));
        }
      );
    }
    // Takes back what a payment was for. The balance then asks again.
    function undo(row, at, text) {
      button(row, "", text, function () {
        send("/api/spending", { at: at }, function () {
          say(
            "Taken back. The number beside your balance asks about it again."
          );
        });
      });
    }

    // ---- Sessions ------------------------------------------------------
    function sessions() {
      var s = data.session,
        pick,
        left,
        right;
      if (!s) {
        add(
          body,
          "p",
          "cr-idle",
          "No session yet. One starts as soon as the game reports your balance in play."
        );
        return;
      }
      pick = add(add(body, "div", "er-row"), "select", "");
      pick.setAttribute("aria-label", "Session");
      data.sessions.forEach(function (h) {
        add(
          pick,
          "option",
          "",
          when(h.start) +
            "\u2013" +
            clock(h.last) +
            " \u00b7 " +
            span(h.played) +
            " \u00b7 " +
            signed(h.net)
        ).value = String(h.id);
      });
      pick.value = String(s.id);
      pick.onchange = function () {
        var id = Number(pick.value);
        // The newest one keeps following the game.
        session = id === data.sessions[0].id ? null : id;
        limit = PAGE;
        pick.blur();
        load();
      };
      tiles([
        ["Earned per hour", s.perHour == null ? "\u2013" : group(s.perHour)],
        [
          "After spending",
          s.netPerHour == null ? "\u2013" : signed(s.netPerHour),
        ],
        ["Earned", group(s.earned)],
        ["Spent", group(s.spent)],
        ["Balance change", signed(s.closing - s.opening)],
        ["Time played", span(s.played)],
      ]);
      add(
        body,
        "p",
        "",
        s.perHour == null
          ? "The hourly figure starts after five minutes of play."
          : s.idle >= 60000
            ? span(s.idle) + " idle left out of the hourly figures."
            : ""
      );
      left = add(body, "div", "sh-col");
      right = add(body, "div", "sh-col");
      function groups(up) {
        return s.groups
          .filter(function (g) {
            return up ? g.sum > 0 : g.sum < 0;
          })
          .sort(function (a, b) {
            return Math.abs(b.sum) - Math.abs(a.sum);
          })
          .map(function (g) {
            return [
              g.name + " \u00d7 " + g.count,
              signed(g.sum),
              up ? "in" : "out",
            ];
          });
      }
      list(left, "What earned it", groups(true));
      if (!left.firstChild)
        add(left, "p", "", "Nothing earned in this session yet.");
      list(right, "What it cost", groups(false));
      list(
        right,
        "Work this session",
        [["Contracts completed", group(s.contracts)]].concat(
          s.ready.map(function (r) {
            return ["Refinery ready: " + r.label, clock(r.at)];
          }),
          s.loads.map(function (l) {
            return [
              l.name,
              group(l.value),
              "",
              l.work + " \u00b7 " + l.scu + " SCU, typed by hand",
            ];
          })
        )
      );
      add(body, "h3", "er-clear", "Every change \u00b7 " + s.changes);
      table("Every change", "Time", {
        rows: s.rows,
        id: function (r) {
          return "r" + r.at + r.delta + r.label;
        },
        empty: "No change in this session yet.",
        columns: [
          {
            name: "Time",
            down: true,
            text: function (r) {
              return clock(r.at);
            },
            by: function (r) {
              return r.at;
            },
          },
          {
            name: "What",
            text: function (r) {
              return r.label || r.group;
            },
            sub: function (r) {
              return !r.basis ? "Not explained" : r.label ? r.group : "";
            },
            by: function (r) {
              return r.label || r.group;
            },
          },
          {
            name: "Where",
            text: function (r) {
              return r.place;
            },
            by: function (r) {
              return r.place;
            },
          },
          {
            name: "Known from",
            text: function (r) {
              return !r.basis
                ? "Not in the log"
                : {
                    time: "Matched by time",
                    ship: "Worked out",
                    you: "You",
                  }[r.basis] || "The game log";
            },
          },
          {
            name: "aUEC",
            number: true,
            text: function (r) {
              return signed(r.delta);
            },
            tone: function (r) {
              return r.delta > 0 ? "good" : "";
            },
            by: function (r) {
              return r.delta;
            },
          },
        ],
      });
      add(
        body,
        "p",
        "er-foot",
        (s.changes > s.rows.length
          ? "The newest " + s.rows.length + " changes are listed. "
          : "") +
          "Changes come from the balance the game reports, matched to its log. To change what a payment was for, open the ship under Ships. The recap, yield typed by hand and deleting are on the laptop."
      );
    }

    // ---- Since summer --------------------------------------------------
    function since() {
      var sales = past.sales,
        pays = past.pays,
        last = pays.length ? pays[pays.length - 1].at : 0,
        rows,
        named;
      function month(x) {
        var d = new Date(x.at);
        return MONTHS[d.getMonth()] + " " + d.getFullYear();
      }
      function text(key) {
        return function (r) {
          return r[key];
        };
      }
      function number(name, key, show) {
        return {
          name: name,
          number: true,
          text: function (r) {
            return r[key] == null ? "" : (show || group)(r[key]);
          },
          by: text(key),
        };
      }
      function date(name, key) {
        return {
          name: name,
          down: true,
          text: function (r) {
            return day(r[key]) + ", " + clock(r[key]);
          },
          by: text(key),
        };
      }
      tiles([
        ["Goods sold", group(sum(sales, "paid"))],
        ["Contract pay", group(sum(pays, "paid"))],
        ["Sales", group(sales.length)],
        ["SCU sold", group(sum(sales, "scu"))],
      ]);
      if (past.left)
        add(
          body,
          "p",
          "",
          "Still reading " +
            past.left +
            " older logs. The numbers grow until then."
        );
      choices(VIEWS, view, function (id) {
        view = id;
        limit = PAGE;
        draw(true);
      });
      if (view === "months") {
        rows = sums(sales, month);
        pays.forEach(function (p) {
          var name = month(p),
            row = rows.filter(function (r) {
              return r.name === name;
            })[0];
          if (!row)
            rows.push(
              (row = {
                name: name,
                n: 0,
                scu: 0,
                paid: 0,
                pay: null,
                at: p.at,
              })
            );
          row.pay = (row.pay || 0) + p.paid;
        });
        table("Income by month", "Month", {
          rows: rows,
          id: text("name"),
          empty: "Nothing in the logs.",
          columns: [
            { name: "Month", down: true, text: text("name"), by: text("at") },
            number("Sales", "n"),
            number("SCU", "scu"),
            number("Goods sold", "paid"),
            number("Contract pay", "pay"),
          ],
        });
      } else if (view === "goods" || view === "places") {
        rows = sums(sales, text(view === "goods" ? "name" : "place"));
        rows.forEach(function (r) {
          r.each = r.scu ? r.paid / r.scu : null;
        });
        table("Income by " + view, "aUEC", {
          rows: rows,
          id: text("name"),
          empty: "No sale in the logs.",
          columns: [
            {
              name: view === "goods" ? "Goods" : "Place",
              text: text("name"),
              by: text("name"),
            },
            number("Sales", "n"),
            number("SCU", "scu"),
            number("Per SCU", "each"),
            number("aUEC", "paid"),
            number("Last", "last", day),
          ],
        });
      } else if (view === "sales")
        table("Every past sale", "Sold", {
          rows: sales,
          id: text("at"),
          empty: "No sale in the logs.",
          columns: [
            date("Sold", "at"),
            { name: "Goods", text: text("name"), by: text("name") },
            { name: "Place", text: text("place"), by: text("place") },
            number("SCU", "scu"),
            number("aUEC", "paid"),
          ],
        });
      else {
        table("Past contract pay", "Paid", {
          rows: pays,
          id: text("at"),
          empty: "No payout in the logs.",
          columns: [
            date("Paid", "at"),
            {
              name: "Contract",
              text: function (p) {
                return p.title || "Several ended at once";
              },
              by: text("title"),
            },
            number("aUEC", "paid"),
          ],
        });
        named = pays.filter(function (p) {
          return p.title;
        }).length;
        if (named < pays.length)
          add(
            body,
            "p",
            "",
            named +
              " of " +
              pays.length +
              " payouts belong to one contract without doubt."
          );
      }
      add(
        body,
        "p",
        "er-foot",
        "Income, not profit: the game's logs hold no costs for that time." +
          (last
            ? " They stop naming contract pay after " +
              day(last) +
              ". Since then Sessions has it, from your balance."
            : "")
      );
    }

    // ---- Goal ----------------------------------------------------------
    function goal() {
      var g = plan.goal,
        row,
        share,
        track;
      if (g && !editing) {
        share =
          plan.balance == null
            ? 0
            : Math.min(1, Math.max(0, plan.balance / g.price));
        add(body, "h3", "", "Saving for " + g.name);
        add(
          body,
          "div",
          "sh-big" + (g.left === 0 ? " in" : ""),
          g.left == null
            ? "\u2013"
            : g.left === 0
              ? "You have enough"
              : group(g.left) + " aUEC to go"
        );
        track = add(body, "div", "er-track");
        add(track, "i").style.width = share * 100 + "%";
        add(
          body,
          "p",
          "",
          plan.balance == null
            ? "Your balance shows once the game is in play."
            : group(plan.balance) +
                " of " +
                group(g.price) +
                " \u00b7 " +
                Math.floor(share * 100) +
                "%"
        );
        if (g.left)
          add(
            body,
            "p",
            "",
            g.hours != null
              ? "About " +
                  lasting(g.hours * 3600000) +
                  " of play at your " +
                  group(plan.hourly) +
                  " aUEC an hour."
              : plan.hourly == null
                ? "The time left shows after an hour of saved play."
                : "You spent more than you earned lately, so there is no time to give."
          );
        row = add(body, "div", "er-row");
        button(row, "", "Change goal", function () {
          editing = true;
          draw(true);
        });
        button(row, "", "Remove goal", function () {
          if (window.confirm("Remove this savings goal?"))
            send("/api/goal", { op: "clear" });
        });
      } else form(g);
      list(
        body,
        "Rented ships",
        plan.rentals.map(function (r) {
          return [
            r.ship,
            r.left > 0 ? lasting(r.left) : "Ran out",
            r.left < 86400000 ? "out" : "",
            r.days +
              (r.days === 1 ? " day" : " days") +
              " for " +
              group(r.price) +
              " aUEC \u00b7 until " +
              when(r.ends),
            function (row) {
              button(row, "", "Hide", function () {
                if (
                  window.confirm(
                    "Take this rental off the list? It changes nothing in the game."
                  )
                )
                  send("/api/goal", { op: "hide", at: r.at });
              });
            },
          ];
        })
      );
      add(
        body,
        "p",
        "er-foot",
        "Your pace is the last 14 days of play, without shop purchases such as a ship or a rental. Check the game's own timer before you rely on a rental's end."
      );
    }
    function form(g) {
      add(body, "h3", "", g ? "Change your goal" : "What are you saving for?");
      var row = add(body, "div", "er-form"),
        name = add(add(row, "div", "pick"), "input", ""),
        price = add(row, "input", "");
      name.type = "text";
      name.maxLength = 80;
      name.placeholder = "Ship or item";
      name.setAttribute("aria-label", "Ship or item");
      price.type = "tel";
      price.placeholder = "Price in aUEC";
      price.setAttribute("aria-label", "Price in aUEC");
      if (g) {
        name.value = g.name;
        price.value = group(g.price);
      }
      picker = window.DoglegPicker.attach(name, {
        lists: ["ships", "items"],
        first: function () {
          return ((data && data.ships) || []).map(function (s) {
            return { name: s[0] };
          });
        },
      });
      row = add(body, "div", "er-row");
      button(row, "", "Save goal", function () {
        var n = whole(price.value);
        if (!picker.value())
          return say("Pick the ship or item from the list.", true);
        if (!n) return say("Type the price as a whole number.", true);
        send(
          "/api/goal",
          { op: "set", name: picker.value(), price: n },
          function () {
            editing = false;
          }
        );
        name.blur();
        price.blur();
      });
      if (g)
        button(row, "", "Cancel", function () {
          editing = false;
          draw(true);
        });
      add(
        body,
        "p",
        "",
        "The game gives no ship prices, so type the one from the shop."
      );
    }

    draw(true);
    load();
    return function () {
      gone = true;
      clearTimeout(timer);
      if (picker) picker.stop();
      box.textContent = "";
    };
  }
  window.DoglegEarnings = {
    build: build,
    figures: figures,
    fleet: fleet,
    sums: sums,
    scu: scu,
  };
})();

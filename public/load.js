// The goods of mining and salvage runs, by where they are: at the refinery, in
// storage or on the ship, with one button for each step. And how full the ship
// is, what the load is worth and how many more runs would fill it. Shared by the
// laptop and iOS 9. Uses the look of blueprints.css. Sends no game commands.
(function () {
  "use strict";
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
  function request(method, body, done) {
    var x = new XMLHttpRequest();
    x.open(method, "/api/load", true);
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
  // Amounts come in hundredths of an SCU. A terminal sells whole ones.
  function scu(n) {
    return money(n / 100) + " SCU";
  }
  function ago(ms) {
    var hours = Math.max(0, Math.floor(ms / 3600000)),
      days = Math.floor(hours / 24);
    if (days) return days + (days === 1 ? " day ago" : " days ago");
    return hours
      ? hours + (hours === 1 ? " hour ago" : " hours ago")
      : "in the last hour";
  }
  function until(ms) {
    var minutes = Math.ceil(ms / 60000);
    return minutes < 60
      ? minutes + " min"
      : Math.floor(minutes / 60) + " h " + (minutes % 60) + " min";
  }
  function total(list) {
    return list.reduce(function (n, x) {
      return n + x.amount;
    }, 0);
  }
  // What the goods mean for a ship: how full it is with what is on board, and
  // with everything still to come, and the runs that fit after that.
  function judge(sums, ship, yields) {
    var room = ship.scu * 100,
      all = sums.aboard + sums.ready + sums.refining,
      free = room - all,
      need = yields && yields.amount > 0 && free > 0 ? free / yields.amount : 0;
    return {
      all: all,
      full: room ? sums.aboard / room : 0,
      free: free,
      // Between which two whole numbers of runs it is full.
      low: Math.floor(need),
      high: Math.ceil(need),
      runs: need > 0,
    };
  }
  // What a place still wants of one material.
  function demand(line) {
    if (line.takes) return "takes about " + money(line.takes) + " SCU";
    return !line.stock
      ? "demand not reported"
      : line.stock < 3
        ? "nearly empty, should take it"
        : line.stock < 5
          ? "some demand"
          : "little demand";
  }
  function day(at) {
    return new Date(at).toDateString().slice(4, 10).replace(" 0", " ");
  }
  function clock(at) {
    var d = new Date(at),
      m = d.getMinutes();
    return (
      (d.toDateString() === new Date().toDateString()
        ? ""
        : d.toDateString().slice(0, 3) + " ") +
      d.getHours() +
      ":" +
      (m < 10 ? "0" : "") +
      m
    );
  }
  function what(goods) {
    return goods.length === 1 ? goods[0].name : goods.length + " materials";
  }
  function from(run) {
    return run ? run.work + " run of " + day(run.start) : "";
  }
  // "215.13" as hundredths of an SCU, or null.
  function hundredths(text) {
    var n = Number(String(text).replace(",", ".").trim());
    return n > 0 && n <= 1000000 ? Math.round(n * 100) : null;
  }
  function build(root, close) {
    var state = null,
      gone = false,
      busy = false,
      last = "",
      // Which part is unfolded: buyers, the form, or an amount on one lot.
      open = "",
      wrong = "",
      timer;
    root.className = "blueprints load";
    var top = add(root, "div", "ld-top"),
      box = add(root, "div", "ld-board");
    function act(parent, main, text, press) {
      return button(parent, "ld-act" + (main ? " main" : ""), text, press);
    }
    function field(parent, label, value, small) {
      var l = add(parent, "label", "ld-field" + (small ? " small" : ""), label),
        i = add(l, "input");
      i.type = "text";
      i.autocomplete = "off";
      i.value = value;
      i.setAttribute("aria-label", label);
      return i;
    }
    function fold(name) {
      open = open === name ? "" : name;
      wrong = "";
      draw(true);
    }
    function form(parent, fields, buttons) {
      var f = add(parent, "form", "ld-form"),
        acts;
      f.onsubmit = function (e) {
        e.preventDefault();
        buttons[0][1]();
      };
      fields(f);
      if (wrong) add(f, "p", "ld-wrong", wrong).setAttribute("role", "alert");
      acts = add(f, "div", "ld-acts");
      buttons.forEach(function (b, n) {
        act(acts, !n, b[0], b[1]);
      });
      act(acts, false, "Cancel", function () {
        fold("");
      });
      return f;
    }
    function bad(text) {
      wrong = text;
      var old = root.querySelector(".ld-wrong"),
        f = root.querySelector(".ld-form");
      if (old) old.textContent = text;
      else if (f) {
        old = add(f, "p", "ld-wrong", text);
        old.setAttribute("role", "alert");
      }
    }
    // One lot of goods: how much of what, where it is from, and its buttons.
    function lot(parent, l, state, lines) {
      var c = add(parent, "div", "ld-lot " + state);
      c.setAttribute("role", "group");
      c.setAttribute("aria-label", scu(l.amount) + " " + what(l.goods));
      add(c, "strong", "", scu(l.amount));
      add(c, "span", "", what(l.goods));
      lines.forEach(function (t) {
        if (t) add(c, "small", "", t);
      });
      if (l.goods.length > 1)
        l.goods.forEach(function (g) {
          var r = add(c, "div", "ld-row");
          add(
            r,
            "span",
            "",
            g.name + (g.quality == null ? "" : ", quality " + g.quality)
          );
          add(r, "b", "", scu(g.amount));
        });
      return c;
    }
    // Which run an order is from. The player picks it when nobody knows.
    function origin(parent, o) {
      var known = !!o.run,
        s;
      if (known && open !== "run" + o.id) {
        s = add(parent, "div", "ld-from", from(o.run) + " ");
        button(s, "ld-link", "Change", function () {
          fold("run" + o.id);
        });
        return;
      }
      s = add(parent, "select", "ld-run");
      s.setAttribute(
        "aria-label",
        "Run for " + scu(o.amount) + " " + what(o.goods)
      );
      add(s, "option", "", "Which run is this from?").value = "";
      state.runs.forEach(function (r) {
        add(s, "option", "", from(r)).value = String(r.id);
      });
      if (known) {
        add(s, "option", "", "None of them").value = "none";
        s.value = String(o.run.id);
      }
      s.onchange = function () {
        if (!s.value) return;
        open = "";
        send({
          op: "run",
          order: o.id,
          job: s.value === "none" ? null : Number(s.value),
        });
      };
    }
    function column(number, title, note, amount) {
      var c = add(box, "section", "ld-col"),
        h = add(c, "h3", "", number + " \u00b7 " + title);
      c.setAttribute("aria-label", title);
      if (amount) add(h, "b", "", scu(amount));
      add(c, "p", "bp-note", note);
      return c;
    }
    function short() {
      // "Crusader C2 Hercules Starlifter" is too long for a button.
      var name = state.ship.name;
      return /\bC2\b/.test(name)
        ? "C2"
        : /\bM2\b/.test(name)
          ? "M2"
          : name
              .split(" ")
              .slice(name.split(" ").length > 1 ? 1 : 0)
              .join(" ");
    }
    function refinery() {
      var c = column(
        1,
        "At the refinery",
        "Dogleg reads an order when you look at it on the refinery\u2019s screen.",
        total(state.orders)
      );
      state.orders.forEach(function (o) {
        var card = lot(c, o, o.ready ? "ready" : "waits", [
            o.place +
              " \u00b7 " +
              (o.ready
                ? "ready to pick up"
                : "ready in " +
                  until(o.due - state.now) +
                  ", at " +
                  clock(o.due)),
            o.whole
              ? ""
              : "Not every line was read. Scroll through the order at the refinery.",
          ]),
          acts;
        origin(card, o);
        if (!o.ready) return;
        acts = add(card, "div", "ld-acts");
        act(acts, true, "Picked up", function () {
          send({ op: "take", order: o.id, to: "storage" });
        });
        act(acts, false, "Straight onto the " + short(), function () {
          send({ op: "take", order: o.id, to: "ship" });
        });
      });
      state.unread.forEach(function (u) {
        var name = "order" + u.fee,
          card = add(c, "div", "ld-lot waits"),
          good,
          size,
          hours;
        add(card, "strong", "", "Not read yet");
        add(card, "span", "", "Order paid with " + money(u.paid) + " aUEC");
        add(
          card,
          "small",
          "",
          clock(u.fee) + (u.run ? " \u00b7 " + from(u.run) : "")
        );
        if (open !== name) {
          add(
            card,
            "small",
            "",
            "Open it at the refinery while it runs, or type what it gives."
          );
          act(add(card, "div", "ld-acts"), false, "Type it in", function () {
            fold(name);
          });
          return;
        }
        form(
          card,
          function (f) {
            good = field(f, "Material", "Construction Materials");
            size = field(f, "SCU", "", true);
            hours = field(f, "Hours left", "0", true);
          },
          [
            [
              "Save",
              function () {
                var n = hundredths(size.value),
                  h = Number(hours.value.replace(",", "."));
                if (!good.value.trim() || !n || !(h >= 0 && h <= 700))
                  return bad("Type the material, its SCU and the hours left.");
                open = "";
                send({
                  op: "order",
                  fee: u.fee,
                  name: good.value,
                  amount: n,
                  minutes: Math.round(h * 60),
                });
              },
            ],
          ]
        );
      });
      state.raw.forEach(function (r) {
        var card = add(c, "div", "ld-lot raw");
        add(card, "span", "", from(r));
        add(card, "small", "", "No refinery order yet.");
      });
      if (!state.orders.length && !state.unread.length && !state.raw.length)
        add(c, "p", "ld-none", "No order here.");
    }
    // The buttons of a lot, and the field for a part of it.
    function moves(card, l, to, text, others) {
      var name = "part" + l.id,
        size;
      if (open === name) {
        form(
          card,
          function (f) {
            size = field(f, "SCU to move", String(l.amount / 100), true);
          },
          [
            [
              text,
              function () {
                var n = hundredths(size.value);
                if (!n || n > l.amount)
                  return bad("Type up to " + scu(l.amount) + ".");
                open = "";
                send({ op: "move", lot: l.id, to: to, amount: n });
              },
            ],
          ]
        );
        return;
      }
      var acts = add(card, "div", "ld-acts");
      act(acts, to === "ship", text, function () {
        send({ op: "move", lot: l.id, to: to });
      });
      if (l.goods.length === 1)
        act(acts, false, "Only a part", function () {
          fold(name);
        });
      others(acts);
    }
    function storage() {
      var c = column(
          2,
          "In storage",
          "Picked up and waiting for a ship.",
          total(state.storage)
        ),
        good,
        size,
        place;
      state.storage.forEach(function (l) {
        var card = lot(c, l, "", [
          l.place + " \u00b7 " + (from(l.run) || "supplies from before"),
        ]);
        moves(card, l, "ship", "Load on the " + short(), function (acts) {
          act(acts, false, "Kept or used", function () {
            send({ op: "move", lot: l.id, to: "gone" });
          });
        });
      });
      if (!state.storage.length) add(c, "p", "ld-none", "Nothing in storage.");
      if (open !== "add") {
        button(
          c,
          "ld-act ld-more",
          "+ Add supplies you already have",
          function () {
            fold("add");
          }
        );
        return;
      }
      function put(to) {
        return function () {
          var n = hundredths(size.value);
          if (!good.value.trim() || !n || !place.value.trim())
            return bad("Type the material, its SCU and where it is.");
          open = "";
          send({
            op: "add",
            name: good.value,
            amount: n,
            place: place.value,
            to: to,
          });
        };
      }
      form(
        add(c, "div", "ld-lot"),
        function (f) {
          good = field(f, "Material", "Construction Materials");
          size = field(f, "SCU", "", true);
          place = field(
            f,
            "Place",
            (state.orders[0] || state.storage[0] || state.aboard[0] || {})
              .place || "Levski",
            true
          );
        },
        [
          ["Put in storage", put("storage")],
          ["Already on the " + short(), put("ship")],
        ]
      );
    }
    function ship() {
      var c = column(
          3,
          "On the ship",
          "Fly it to a buyer. Sales come off this list by themselves.",
          total(state.aboard)
        ),
        sums = {
          aboard: total(state.aboard),
          ready:
            total(state.storage) +
            total(
              state.orders.filter(function (o) {
                return o.ready;
              })
            ),
          refining: total(
            state.orders.filter(function (o) {
              return !o.ready;
            })
          ),
        },
        j = judge(sums, state.ship, state.yields),
        y = state.yields,
        room = state.ship.scu * 100,
        scale = Math.max(1, j.all / room),
        pick = add(c, "select", "ld-ship"),
        bar,
        fill;
      pick.setAttribute("aria-label", "Ship to fill");
      [
        [true, "Your ships"],
        [false, "All ships"],
      ].forEach(function (group) {
        var list = state.ships.filter(function (s) {
            return s.mine === group[0];
          }),
          g;
        if (!list.length) return;
        g = add(pick, "optgroup");
        g.label = group[1];
        list.forEach(function (s) {
          add(
            g,
            "option",
            "",
            s.name + " \u00b7 " + money(s.scu) + " SCU"
          ).value = s.class;
        });
      });
      pick.value = state.ship.class;
      pick.onchange = function () {
        send({ op: "ship", class: pick.value });
      };
      add(
        c,
        "strong",
        "ld-sum",
        scu(sums.aboard) +
          " of " +
          money(state.ship.scu) +
          " \u00b7 " +
          Math.round(j.full * 100) +
          "%"
      );
      bar = add(c, "div", "ld-bar");
      [
        ["", sums.aboard],
        ["next", sums.ready],
        ["waits", sums.refining],
      ].forEach(function (part) {
        add(bar, "i", part[0]).style.width =
          (100 * part[1]) / room / scale + "%";
      });
      if (sums.ready || sums.refining)
        add(
          c,
          "p",
          "bp-note",
          "With " +
            [
              sums.ready ? scu(sums.ready) + " in storage or ready" : "",
              sums.refining ? scu(sums.refining) + " still refining" : "",
            ]
              .filter(Boolean)
              .join(" and ") +
            ": " +
            scu(j.all) +
            "."
        );
      fill =
        j.free <= 0
          ? j.free > -100
            ? "That fills the ship."
            : scu(-j.free) + " more than fits in one trip."
          : !j.runs
            ? "Room for " + scu(j.free) + " more."
            : j.high === 1
              ? "Room for " +
                scu(j.free) +
                " more, less than one " +
                y.ship +
                " run."
              : "Room for " +
                scu(j.free) +
                " more: about " +
                (j.low === j.high ? j.low : j.low + " to " + j.high) +
                " more " +
                y.ship +
                " runs.";
      add(c, "p", "ld-fill", fill);
      if (j.runs && j.free > 0)
        add(
          c,
          "p",
          "bp-note",
          y.runs === 1
            ? "Counted with your only refined run with a known amount, " +
                scu(y.amount) +
                "."
            : "Counted with your last " +
                y.runs +
                " runs, " +
                scu(y.amount) +
                " each on average."
        );
      state.aboard.forEach(function (l) {
        var card = lot(c, l, "aboard", [
          (l.craft["class"] === state.ship["class"]
            ? ""
            : "On the " + l.craft.ship + " \u00b7 ") +
            (from(l.run) || "supplies from before"),
        ]);
        moves(card, l, "storage", "Unload", function (acts) {
          act(acts, false, "Gone", function () {
            send({ op: "move", lot: l.id, to: "gone" });
          });
        });
      });
      buyers(c);
    }
    function buyers(c) {
      if (!state.buyers.length) return;
      var best = state.buyers[0],
        most = Math.max.apply(
          null,
          state.buyers.map(function (o) {
            return o.lines.length;
          })
        ),
        b = button(
          c,
          "ld-worth",
          (state.aboard.length ? "The load is" : "Everything is") +
            " worth about " +
            money(best.pays) +
            " at " +
            best.place +
            (open === "buyers" ? " \u25b2" : " \u25bc"),
          function () {
            fold("buyers");
          }
        );
      b.setAttribute("aria-expanded", String(open === "buyers"));
      add(
        c,
        "p",
        "bp-note",
        best.system +
          " \u00b7 price reported " +
          ago(state.now - best.at) +
          (best.old ? ", so check first" : "")
      );
      if (open !== "buyers") return;
      state.buyers.forEach(function (o) {
        var r = add(c, "div", "ld-row"),
          left = add(r, "span", "", o.place + ", " + o.system);
        o.lines
          .map(function (l) {
            return (
              (most > 1 ? l.name + " \u00b7 " : "") +
              money(l.price) +
              " per SCU \u00b7 " +
              demand(l)
            );
          })
          .concat([
            "reported " +
              ago(state.now - o.at) +
              (o.old ? ", so check first" : ""),
          ])
          .forEach(function (t) {
            add(left, "small", "", t);
          });
        add(r, "b", "", money(o.pays));
      });
      add(
        c,
        "p",
        "bp-note",
        "A place that takes less counts only for what it takes. Players report these prices to UEX (uexcorp.space), so they can be wrong."
      );
    }
    function draw(force) {
      if (gone || !state) return;
      var text = JSON.stringify(state, function (key, value) {
        return key === "now" ? undefined : value;
      });
      // Minutes left and ages are worth a redraw once a minute.
      text += Math.floor(state.now / 60000);
      if (!force && text === last) return;
      // Nothing is taken from under someone who types or picks.
      if (
        !force &&
        (box.querySelector(".ld-form") ||
          (box.contains(document.activeElement) &&
            document.activeElement.tagName === "SELECT"))
      )
        return;
      last = text;
      top.textContent = "";
      if (state.undo) {
        add(top, "span", "", state.undo + ".").setAttribute("role", "status");
        act(top, false, "Undo", function () {
          send({ op: "undo" });
        });
      }
      box.textContent = "";
      refinery();
      storage();
      ship();
      if (force && open && open !== "buyers") {
        var first = box.querySelector(".ld-form input");
        if (first) first.focus();
      }
    }
    function took(status, value) {
      busy = false;
      if (gone) return;
      if (status === 200 && value) {
        state = value;
        draw(false);
      } else if (!state) {
        box.textContent = "";
        add(
          box,
          "p",
          "bp-note",
          status === 403
            ? "This needs a CONTROL pairing."
            : "The gaming PC does not answer. Trying again."
        );
      }
    }
    function send(body) {
      busy = true;
      wrong = "";
      request("POST", body, function (status, value) {
        last = "";
        took(status, value);
        draw(true);
        if (status !== 200) {
          ask();
          top.textContent = "";
          add(
            top,
            "span",
            "ld-wrong",
            status
              ? "That did not fit any more. This is how it stands now."
              : "The gaming PC does not answer. Nothing was changed."
          ).setAttribute("role", "alert");
        } else if (root.onchanged) root.onchanged();
      });
    }
    function ask() {
      clearTimeout(timer);
      if (gone) return;
      timer = setTimeout(ask, 15000);
      if (busy) return;
      busy = true;
      request("GET", null, took);
    }
    ask();
    return function () {
      gone = true;
      clearTimeout(timer);
      root.textContent = "";
    };
  }
  window.DoglegLoad = { build: build, judge: judge };
})();

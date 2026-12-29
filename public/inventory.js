// What went into and came out of each station's inventory: the list on iOS 9,
// and the parts the laptop's Items page uses too. Uses the look of blueprints.css. Sends no game commands.
(function () {
  "use strict";
  var PAGE = 40;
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
  function day(at) {
    var d = new Date(at),
      months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
    return d.getDate() + " " + months[d.getMonth()];
  }
  function when(at) {
    var d = new Date(at),
      clock =
        ("0" + d.getHours()).slice(-2) + ":" + ("0" + d.getMinutes()).slice(-2);
    return (
      (d.toDateString() === new Date().toDateString() ? "today" : day(at)) +
      " " +
      clock
    );
  }
  function did(move) {
    var n = Math.abs(move.n);
    return move.how === "bought"
      ? n + " bought here"
      : move.n > 0
        ? n + " put in"
        : n + " taken out";
  }
  // "11 there", with a plus when a stack's number did not read.
  function there(c) {
    return (c.unread ? (c.now ? c.now + "+" : "?") : c.now) + " there";
  }
  // "+5 −2", without the half that never happened.
  function sum(item) {
    return [item.in ? "+" + item.in : "", item.out ? "−" + item.out : ""]
      .filter(Boolean)
      .join(" ");
  }
  function pick(state, place, search) {
    var words = plain(search).split(" ").filter(Boolean);
    return state.items.filter(function (i) {
      var text = plain(i.name + " " + state.places[i.place]);
      return (
        (!place || i.place === place) &&
        words.every(function (w) {
          return text.indexOf(w) >= 0;
        })
      );
    });
  }
  // The scan of the storage terminal: which section, what is read, the total.
  function scanner(root) {
    var gone = false,
      last = "",
      now = null,
      steps = add(root, "p", "bp-note"),
      problem = add(root, "p", "bp-problem"),
      sections = add(root, "div", "bp-sections"),
      page = add(root, "div", "bp-page"),
      sum = add(root, "div", "bp-list");
    problem.setAttribute("role", "alert");
    function send(body) {
      request("/api/inventory/scan", body, function (code, value) {
        if (gone) return;
        problem.textContent =
          code === 200 ? "" : "Not sent. Check the connection.";
        if (code === 200) draw(value);
      });
    }
    function count(s) {
      return s.n == null ? "count not read" : s.n + "×";
    }
    function row(parent, name, value, small, sure) {
      var box = add(parent, "div", "bp-row" + (sure ? " mine" : "")),
        head = add(box, "div", "bp-head");
      add(head, "em", "", value);
      add(head, "b", "", name);
      if (small) add(head, "small", "", small);
    }
    function scu(n) {
      return (n / 1000).toFixed(3) + " SCU";
    }
    // Boxes of materials: all are read at once, and one of each kind needs the
    // mouse on it.
    function crates() {
      var c = now.cargo || { here: [], ask: [], seen: [] },
        left = c.here.filter(function (t) {
          return !t[2];
        }).length,
        pages = c.ask.map(function (a) {
          return a[0];
        }),
        thin = c.seen
          .filter(function (s) {
            return s[1] < 40 && s[0] < now.page[1] && s[0] !== now.page[0];
          })
          .map(function (s) {
            return s[0];
          });
      add(
        page,
        "h4",
        "",
        "Cargo, page " + now.page[0] + " of " + now.page[1] + ". " + c.here.length + " of 40 boxes read" +
          (left ? ", point at the " + left + " in yellow" : "")
      );
      var grid = add(page, "div", "bp-grid"),
        rows = 10;
      c.here.forEach(function (t) {
        rows = Math.max(rows, t[0] + 1);
      });
      for (var r = 0; r < rows; r++) {
        var line = add(grid, "div", "");
        for (var k = 0; k < 4; k++) {
          var one = c.here.filter(function (t) {
            return t[0] === r && t[1] === k;
          })[0];
          add(line, "i", one ? (one[2] ? "read" : "ask") : "");
        }
      }
      var side = add(page, "div", "bp-recent");
      if (pages.length)
        add(side, "p", "bp-note", c.unknown + " boxes still need a look, on page " + pages.join(", ") + ".");
      if (thin.length) add(side, "p", "bp-note", "Not every box was read on page " + thin.join(", ") + ". On a full page there are 40.");
    }
    function materials() {
      var c = now.cargo,
        total = 0,
        matched = 0;
      if (!c) return;
      c.sums.forEach(function (s) {
        total += s.amount;
        matched += s.matched;
      });
      add(sum, "h4", "", "Materials: " + c.boxes + " boxes, about " + scu(total));
      add(
        sum,
        "p",
        "bp-note",
        c.pointed + " boxes were pointed at. " + matched + " were matched by picture, quality and how full they look, so a box of another size that looks the same would be counted wrong. " +
          (c.unknown ? c.unknown + " are not known yet and are left out." : "") +
          (c.unread ? " " + c.unread + " have a stack number that did not read, and count as one." : "")
      );
      var short = c.seen.filter(function (s) {
          return s[1] < 40 && s[0] < c.pages;
        }),
        some = function (list) {
          return list
            .map(function (a) {
              return a[0];
            })
            .join(", ");
        };
      if (c.empty)
        add(sum, "p", "bp-note", c.empty + (c.empty === 1 ? " box of a material is" : " boxes of materials are") + " empty and left out. Refining leaves one for each box you turned in.");
      if (short.length) add(sum, "p", "bp-note", "Not every box was read on page " + some(short) + ". A full page has 40, so scroll there once more.");
      if (c.ask.length) add(sum, "p", "bp-note", "Boxes to point at are on page " + some(c.ask) + ".");
      c.sums.forEach(function (s) {
        row(
          sum,
          s.name + (s.quality != null ? ", quality " + s.quality : s.amount ? ", quality not read" : ", no contents shown"),
          s.amount ? scu(s.amount) : s.boxes + "×",
          s.boxes + (s.boxes === 1 ? " box" : " boxes") + (s.matched ? ", " + s.matched + " of them matched" : ""),
          true
        );
      });
    }
    // A Stor-All that is open on the screen.
    function opened() {
      var b = now.box,
        c = b.cargo || { boxes: 0, unknown: 0, sums: [] },
        left = c.unknown + now.ask.length,
        n = b.items.length + c.sums.length;
      add(page, "h4", "", b.name + (b.full != null ? ", " + b.full + "% full" : ""));
      add(
        page,
        "p",
        "bp-note",
        left
          ? "Point at the " + left + " in yellow on the game screen."
          : n
            ? "All in view is read. Scroll down if there is more, then open the next one."
            : "Nothing in it."
      );
      c.sums.forEach(function (s) {
        row(
          page,
          s.name + (s.quality ? ", quality " + s.quality : ""),
          s.amount ? scu(s.amount) : s.boxes + "×",
          s.boxes + (s.boxes === 1 ? " box" : " boxes"),
          true
        );
      });
      b.items.forEach(function (i) {
        row(page, i.name, i.n + "×", "", true);
      });
    }
    // The page as the terminal shows it, with the items read filled in.
    function map() {
      page.textContent = "";
      if (!now.on) return;
      if (now.box) return opened();
      if (now.on === "Cargo" && now.page) return crates();
      add(
        page,
        "h4",
        "",
        now.page
          ? now.on +
              ", page " +
              now.page[0] +
              " of " +
              now.page[1] +
              ". " +
              now.here.length +
              " read" +
              (now.ask.length ? ", point at the " + now.ask.length + " in yellow" : "")
          : now.many
            ? "More than one filter is on. Leave one on, or none"
            : "Waiting for the storage terminal"
      );
      if (now.page) {
        var rows = 12;
        var within = function (r, c) {
          return function (t) {
            return t[0] === r && c >= t[1] && c < t[1] + t[2];
          };
        };
        now.here.concat(now.ask).forEach(function (t) {
          rows = Math.max(rows, t[0] + 1);
        });
        var grid = add(page, "div", "bp-grid");
        for (var r = 0; r < rows; r++) {
          var line = add(grid, "div", "");
          for (var c = 0; c < 4; c++)
            add(
              line,
              "i",
              now.ask.some(within(r, c)) ? "ask" : now.here.some(within(r, c)) ? "read" : ""
            );
        }
      }
      var recent = add(page, "div", "bp-recent"),
        elsewhere = now.asks.filter(function (a) {
          return !now.page || a[0] !== now.page[0];
        }),
        by = now.sections.filter(function (s) {
          return s.name === now.on;
        })[0];
      if (elsewhere.length)
        add(
          recent,
          "p",
          "bp-note",
          "Also to point at: " +
            elsewhere
              .map(function (a) {
                return a[1] + " on page " + a[0];
              })
              .join(", ") +
            "."
        );
      if (now.unseen.length)
        add(
          recent,
          "p",
          "bp-note",
          (now.unseen.length === 1 ? "Page " : "Pages ") +
            now.unseen.join(", ") +
            " not seen in full in this scan yet. Wait a second at the top and at the bottom of each."
        );
      else if (now.page && by && by.read && !now.ask.length && !elsewhere.length)
        add(
          recent,
          "p",
          "bp-note",
          "All of " + now.on + " is read." + (by.again ? " Press Finish " + now.on + "." : "")
        );
      if (now.expired)
        add(
          recent,
          "p",
          "bp-note",
          now.expired +
            (now.expired === 1 ? " expired item is" : " expired items are") +
            " left out. The game shows a padlock on them, and you can remove them during the scan."
        );
      if (by && by.seen) add(recent, "p", "bp-note", by.seen + " of " + by.read + " in " + by.name + " were known by their picture.");
      now.last.forEach(function (s) {
        row(recent, s.name, count(s), s.sure ? "" : "Name not certain", s.sure);
      });
    }
    function draw(value) {
      var text = JSON.stringify(value);
      if (text === last) return;
      last = text;
      now = value;
      steps.textContent = now.box
        ? "Keep the Stor-All open for five seconds, with no filter on. What is in it fills in here and under Stor-Alls. Close it before you open the next one."
        : now.on === "Cargo"
        ? "Sort by name. On each page, wait a second at the top, scroll to the bottom and wait again. Every box in view is read by itself. Boxes to point at have a yellow corner on the game screen, and are yellow here. Rest the mouse on one of them for two seconds. Passing over others does no harm. That can fill in others that look the same."
        : now.on
        ? "Sort by name. On each page, wait a second at the top, scroll to the bottom and wait again. Items Dogleg knows are read by their picture and turn green here. The ones to point at have a yellow corner on the game screen, and are yellow here. Rest the mouse on each of those for half a second. Put nothing in until the section is done."
        : "Press Start, sort the storage terminal by name, turn on one filter, then turn its pages and point at the items marked in yellow. Finish a section in one go, because an item you put in changes the order. Dogleg sees which filter is on and keeps each one apart. You can also open a Stor-All by hand, and what is in it is read as well. It only looks, and moves and presses nothing. For this trial it also keeps up to 60 pictures of the terminal on this PC, to improve the reading.";
      sections.textContent = "";
      var go = add(
        sections,
        "button",
        now.on ? "stop" : "on",
        now.on ? "Stop scan" : "Start scan"
      );
      go.type = "button";
      go.onclick = function () {
        send(
          now.on
            ? { do: "stop" }
            : { do: "start", section: now.sections[0].name }
        );
      };
      if (now.cargo) {
        var redo = add(sections, "button", "", "Scan Cargo again");
        redo.type = "button";
        redo.onclick = function () {
          if (
            window.confirm(
              "Read all pages of Cargo from the start? What you pointed at is remembered, so boxes that look the same fill in by themselves."
            )
          )
            send({ do: "again", section: "Cargo" });
        };
        var empty = add(sections, "button", "", "Clear Cargo (" + now.cargo.boxes + ")");
        empty.type = "button";
        empty.onclick = function () {
          if (window.confirm("Forget all boxes read in Cargo, and what you pointed at?")) send({ do: "clear", section: "Cargo" });
        };
      }
      now.sections.forEach(function (s) {
        if (s.name === "Cargo" || (!s.read && !s.again)) return;
        var again = add(
          sections,
          "button",
          s.again ? "on" : "",
          s.again ? "Finish " + s.name : "Scan " + s.name + " again"
        );
        again.type = "button";
        again.onclick = function () {
          var ask = s.again
            ? s.again.left.length
              ? s.again.left.length +
                " kinds were not found this time. Count them as gone?"
              : "Done with " + s.name + "?"
            : "Read " +
              s.name +
              " from the start? The counts so far are kept to compare with, and items Dogleg knows by their picture fill in by themselves.";
          if (window.confirm(ask))
            send({ do: s.again ? "done" : "again", section: s.name });
        };
        var clear = add(
          sections,
          "button",
          "",
          "Clear " + s.name + " (" + s.read + ")"
        );
        clear.type = "button";
        clear.onclick = function () {
          if (window.confirm("Forget what was read in " + s.name + "?"))
            send({ do: "clear", section: s.name });
        };
      });
      problem.textContent = now.problem || (now.cargo && now.cargo.problem)
        ? "The scan could not be saved."
        : now.mixed && now.box
          ? "What is in this Stor-All changed while it was read. Close it and open it again."
        : now.mixed
          ? "The boxes on this page are not the ones read here before, so the order changed. Nothing was overwritten. Check that it is sorted by name. The game also changes the order when you log in again. Then press Scan Cargo again and turn through the pages from the first. What you pointed at is remembered."
        : now.moved && !now.box && now.unseen.length
          ? "The order at the terminal changed, so Dogleg reads from page " +
            now.moved +
            " on anew. Go on, and look at that page and the ones after it once more. The pictures are remembered."
          : "";
      map();
      sum.textContent = "";
      now.sections.forEach(function (s) {
        if (!s.again) return;
        var a = s.again,
          read = a.same + a.off.length;
        add(sum, "h4", "", s.name + ", scanned again");
        add(
          sum,
          "p",
          "bp-note",
          a.same +
            " of " +
            read +
            " kinds read so far are as expected. " +
            a.left.length +
            " not read yet."
        );
        a.off.forEach(function (o) {
          var d = o.now - o.was;
          row(sum, o.name, (d > 0 ? "+" : "−") + Math.abs(d), "expected " + o.was + ", found " + o.now, false);
        });
      });
      if (!now.on || now.on === "Cargo") materials();
      if (now.on || !now.items.length) return;
      if (now.blank.length) {
        add(sum, "h4", "", now.blank.length + (now.blank.length === 1 ? " count" : " counts") + " to fill in");
        add(sum, "p", "bp-note", "Type the number shown on the item at the terminal. No number there means 1.");
      }
      now.blank.forEach(function (b) {
        var box = add(sum, "div", "bp-row"),
          form = add(box, "div", "bp-count"),
          field;
        add(form, "b", "", b.name);
        add(form, "small", "", b.section + ", page " + b.at[0] + ", row " + (b.at[1] + 1) + ", from column " + (b.at[2] + 1));
        field = add(form, "input", "");
        field.type = "number";
        field.min = 1;
        field.max = 99999;
        field.setAttribute("aria-label", "Count of " + b.name + ", page " + b.at[0] + ", row " + (b.at[1] + 1));
        var save = add(form, "button", "", "Save");
        save.type = "button";
        save.onclick = function () {
          var n = Number(field.value);
          if (n >= 1 && n <= 99999 && n % 1 === 0)
            send({ do: "count", section: b.section, square: b.square, name: b.name, n: n });
          else problem.textContent = "Type a whole number from 1.";
        };
      });
      add(sum, "h4", "", now.items.length + " kinds of item read so far");
      now.items.forEach(function (i) {
        var small = i.stacks + (i.stacks === 1 ? " stack" : " stacks");
        if (i.unread) small += ", " + i.unread + " with no count read";
        if (!i.sure) small += ", name not certain";
        row(sum, i.name, i.unread ? (i.n || "") + "?" : i.n + "×", small, i.sure && !i.unread);
      });
    }
    var waiting = false;
    function poll() {
      if (document.hidden || waiting) return;
      waiting = true;
      request("/api/inventory/scan", null, function (code, value) {
        waiting = false;
        if (!gone && code === 200) draw(value);
      });
    }
    poll();
    var timer = setInterval(poll, 700);
    return function () {
      gone = true;
      clearInterval(timer);
      root.textContent = "";
    };
  }
  function money(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ",") + " aUEC";
  }
  // What was bought and not seen used, and what that cost.
  function spare(s) {
    var n = Math.max(0, s.bought - s.used);
    return { n: n, cost: s.bought ? (s.cost / s.bought) * n : 0 };
  }
  // What is in each storage box, such as a Stor-All.
  function boxes(root, state, words, opened, open, change) {
    root.textContent = "";
    add(
      root,
      "p",
      "bp-note",
      "What you put into and took out of each Stor-All, from the game log. A box starts from the last time the game showed it empty."
    );
    state.boxes.forEach(function (b) {
      var inside = state.items.filter(function (i) {
          return i.place === b.place && (!i.count || i.count.now);
        }),
        kinds = inside.length + b.materials.length + b.held.length,
        text = plain(
          [b.name, b.size]
            .concat(
              b.materials.map(function (m) {
                return m.name;
              })
            )
            .concat(
              b.held.map(function (m) {
                return m.name;
              })
            )
            .concat(
              inside.map(function (i) {
                return i.name;
              })
            )
            .join(" ")
        );
      if (
        !words.every(function (w) {
          return text.indexOf(w) >= 0;
        })
      )
        return;
      var on = opened === b.id,
        row = add(root, "div", "bp-row" + (kinds ? " mine" : "")),
        head = add(row, "button", "bp-head"),
        unsure =
          b.carried ||
          b.loaded ||
          b.put ||
          b.used ||
          b.changed ||
          (!b.empty && inside.length);
      head.type = "button";
      head.setAttribute("aria-expanded", String(on));
      add(
        head,
        "em",
        "",
        kinds
          ? kinds +
              (kinds === 1 ? " kind" : " kinds") +
              (unsure ? "?" : "")
          : b.empty && !unsure
            ? "Empty"
            : "–"
      );
      add(head, "b", "", b.name);
      add(
        head,
        "small",
        "",
        (b.just ? "Opened just now · " : "") +
          (b.named ? b.size + " · " : "") +
          (b.aboard ? "last seen on your " + b.aboard.ship + " · " : "") +
          (b.seen
            ? "last opened " +
              when(b.seen) +
              (b.station ? " at " + b.station : "")
            : "not opened yet")
      );
      head.onclick = function () {
        open(on ? "" : b.id);
      };
      if (!on) return;
      var detail = add(row, "div", "bp-detail");
      if (b.aboard)
        add(detail, "p", "", "You last looked into it " + when(b.aboard.at) + " while in your " + b.aboard.ship + ". What is in it does not count for crafting until a station lists it again.");
      if (b.put)
        add(detail, "p", "", b.put + (b.put === 1 ? " stack" : " stacks") + " went in at a freight elevator since it was last empty. The log does not say what.");
      if (b.carried)
        add(
          detail,
          "p",
          "",
          "Something left this box at a freight elevator " +
            when(b.carried) +
            ". The log does not say what, so this list may show too much until the game shows the box empty again."
        );
      else if (b.loaded && !b.put)
        add(
          detail,
          "p",
          "",
          "A stack left the station by freight elevator " +
            when(b.loaded) +
            ", right after this box was listed there. The log does not say whether it went in here."
        );
      else if (!b.empty && inside.length)
        add(
          detail,
          "p",
          "",
          "The log never showed this box empty, so there may be more in it."
        );
      if (b.used)
        add(
          detail,
          "p",
          "",
          b.used.n + " SCU in it when you last held something over it, " + when(b.used.at) + "."
        );
      if (b.changed)
        add(detail, "p", "", "Materials may have gone in or out since you entered these.");
      if (kinds) add(detail, "h4", "", "Inside");
      b.materials.forEach(function (m) {
        var line = add(detail, "div", "bp-line mine");
        add(line, "i", "", m.amount + " SCU");
        add(line, "span", "", m.name + (m.quality == null ? "" : " " + m.quality));
      });
      b.held.forEach(function (m) {
        var line = add(detail, "div", "bp-line mine");
        add(line, "i", "", Math.round(m.amount * 1000) / 1000 + " SCU");
        add(line, "span", "", m.name + (m.quality == null ? "" : " " + m.quality) + ", " + m.n + (m.n === 1 ? " box" : " boxes") + (m.doubt ? "?" : ""));
      });
      inside.forEach(function (i) {
        var line = add(detail, "div", "bp-line mine");
        add(line, "i", "", i.count ? String(i.count.now) : sum(i));
        add(line, "span", "", i.name);
      });
      if (!kinds)
        add(detail, "p", "", "Nothing logged in it since it was last empty.");
      if (b.moves.length) add(detail, "h4", "", "Latest moves");
      b.moves.forEach(function (m) {
        var line = add(detail, "div", "bp-line" + (m.n > 0 ? " mine" : ""));
        add(line, "i", "", m.n > 0 ? "In" : "Out");
        add(line, "span", "", m.name + ", " + did(m) + ", " + when(m.at));
      });
      if (!state.control) return;
      add(detail, "h4", "", "Your name for it");
      var field = add(detail, "input", ""),
        set = add(detail, "button", "", "Save name");
      field.type = "text";
      field.maxLength = 40;
      field.placeholder = b.name;
      field.value = b.named ? b.name : "";
      field.setAttribute("aria-label", "Name of " + b.name);
      set.type = "button";
      set.onclick = function () {
        change({ id: b.id, name: field.value }, set);
      };
      if (!kinds && !unsure) return;
      var clear = add(detail, "button", "", "It's empty now");
      clear.type = "button";
      clear.onclick = function () {
        if (window.confirm("Start " + b.name + " from empty?"))
          change({ id: b.id, empty: true }, clear);
      };
    });
    if (state.ships.length) ships(root, state, words, opened, open, change);
  }
  // Cargo that goes on a ship or comes off it. The log does not count it.
  function cargo(root, state, load, opened, open) {
    var dock = state.dock,
      up = dock.raised,
      down = dock.lowered,
      stops = Object.keys(dock.places).sort(function (a, b) {
        return dock.places[a] < dock.places[b] ? -1 : 1;
      }),
      aboard = [],
      pickers = [];
    root.textContent = "";
    state.ships.forEach(function (s) {
      if (s.cargo)
        s.items.forEach(function (i) {
          aboard.push({ ship: s.name, name: i.name, n: i.n });
        });
    });
    // A row that opens to a form. An elevator that was just used opens it.
    function part(id, title, asked, text) {
      var on = opened === id,
        row = add(root, "div", "bp-row" + (asked ? " mine" : "")),
        head = add(row, "button", "bp-head");
      head.type = "button";
      head.setAttribute("aria-expanded", String(on));
      add(head, "b", "", title);
      add(head, "small", "", text);
      head.onclick = function () {
        open(on ? "" : id);
      };
      return on ? add(row, "div", "bp-detail bp-dock") : null;
    }
    function stations(box, label, value) {
      var select = add(box, "select", "");
      select.setAttribute("aria-label", label);
      stops.forEach(function (id) {
        add(select, "option", "", dock.places[id]).value = id;
      });
      select.value = value;
      if (select.selectedIndex < 0) select.selectedIndex = 0;
      return select;
    }
    function button(box, text, act) {
      var b = add(box, "button", "", text);
      b.type = "button";
      b.onclick = function () {
        act(b);
      };
    }
    function number(box, label, most) {
      var field = add(box, "input", "bp-few");
      field.type = "text";
      field.setAttribute("pattern", "[0-9]*");
      field.setAttribute("autocomplete", "off");
      field.setAttribute("aria-label", label);
      field.placeholder = most ? "0" : "How many";
      return field;
    }
    function many(field, most) {
      var text = field.value.trim();
      if (!text && most) return 0;
      return /^\d{1,4}$/.test(text) && Number(text) <= (most || 9999) ? Number(text) : -1;
    }
    var box = part(
      "load",
      "Add cargo",
      up,
      up
        ? "The freight elevator at " +
            dock.places[up.place] +
            " brought something up, " +
            when(up.at) +
            ". " +
            (up.sought ? "You had searched for \u201c" + up.sought + "\u201d there. " : "") +
            "If it went on a ship, add it here."
        : "What you put on a ship from a freight elevator."
    );
    if (box) {
      var from = stations(box, "Loaded at", up ? up.place : dock.here),
        name = add(add(box, "div", "pick"), "input", ""),
        ship = add(add(box, "div", "pick"), "input", ""),
        n = number(box, "How many");
      name.type = ship.type = "text";
      name.placeholder = "Cargo";
      name.setAttribute("aria-label", "Cargo");
      ship.placeholder = "Ship";
      ship.setAttribute("aria-label", "Ship");
      name.value = up && up.found.length === 1 ? up.found[0] : "";
      ship.value = dock.ship || "";
      var what = window.DoglegPicker.attach(name, {
          lists: ["items", "goods"],
          pieces: true,
          none: "Nothing has that name. Materials counted by the SCU cannot be added to a ship.",
          first: function () {
            return dock.cases
              .filter(function (c) {
                return c.place === from.value;
              })
              .map(function (c) {
                return { name: c.name, note: c.n + " there" };
              });
          },
        }),
        onto = window.DoglegPicker.attach(ship, {
          lists: ["ships"],
          first: function () {
            return (dock.ship ? [{ name: dock.ship }] : []).concat(
              state.ships.map(function (s) {
                return { name: s.name };
              })
            );
          },
        });
      pickers.push(what, onto);
      button(box, "Add", function (b) {
        if (!what.value()) return load(null, b, "Pick the cargo from the list.");
        if (!onto.value()) return load(null, b, "Pick the ship from the list.");
        if (many(n) < 1) return load(null, b, "Type how many, such as 4.");
        load(
          [{ add: { ship: onto.value(), name: what.value(), n: many(n), place: from.value } }],
          b
        );
      });
      if (up)
        button(box, "Nothing more to add", function (b) {
          load([{ skip: up.at }], b);
        });
    }
    if (!aboard.length) return pickers;
    box = part(
      "unload",
      "Unload cargo",
      down,
      down
        ? "You sent the freight elevator at " +
            dock.places[down.place] +
            " down, " +
            when(down.at) +
            ". " +
            (down.named.length
              ? "Did you unload " + down.named.join(", ") + "? Check how many."
              : "If cargo from a ship was on it, say how many.")
        : "What went from a ship into a station."
    );
    if (box) {
      var to = stations(
          box,
          "Unloaded at",
          down ? down.place : dock.at && dock.places[dock.at] ? dock.at : dock.here
        ),
        fields = aboard.map(function (a) {
          var line = add(box, "div", "bp-off"),
            field = number(line, a.name + " from " + a.ship, a.n);
          if (down && down.named.indexOf(a.name) >= 0) field.value = String(a.n);
          add(line, "span", "", "of " + a.n + " " + a.name + ", " + a.ship);
          return field;
        });
      button(box, "Unload", function (b) {
        var jobs = [],
          wrong = false;
        aboard.forEach(function (a, i) {
          var n = many(fields[i], a.n);
          if (n < 0) wrong = true;
          else if (n)
            jobs.push({
              off: { ship: a.ship, name: a.name, n: n, place: to.value, at: down ? down.at : null },
            });
        });
        if (wrong || !jobs.length)
          return load(null, b, "Type how many came off, up to what is on the ship.");
        if (down) jobs.push({ kept: down.at });
        load(jobs, b);
      });
      if (down)
        button(box, "Nothing unloaded", function (b) {
          load([{ kept: down.at }], b);
        });
    }
    return pickers;
  }
  // What was put in a ship's storage and not taken out again.
  function ships(root, state, words, opened, open, change) {
    add(root, "h4", "", "Left in ships");
    add(
      root,
      "p",
      "bp-note",
      "Things in a ship's storage, and cargo you added. What is inside a bag is not listed. The log does not say when a ship is claimed or destroyed, so clear it here if that happened."
    );
    state.ships.forEach(function (s) {
      var text = plain(
        [s.name]
          .concat(
            s.items.map(function (i) {
              return i.name;
            })
          )
          .join(" ")
      );
      if (
        !words.every(function (w) {
          return text.indexOf(w) >= 0;
        })
      )
        return;
      var on = opened === s.id,
        row = add(root, "div", "bp-row mine"),
        head = add(row, "button", "bp-head");
      head.type = "button";
      head.setAttribute("aria-expanded", String(on));
      add(head, "em", "", s.items.length + (s.items.length === 1 ? " kind" : " kinds"));
      add(head, "b", "", s.name + (s.cargo ? " cargo" : ""));
      add(
        head,
        "small",
        "",
        (s.cargo ? "loaded " : "last opened ") +
          when(s.seen) +
          (s.near ? (s.cargo ? " at " : " near ") + s.near : "")
      );
      head.onclick = function () {
        open(on ? "" : s.id);
      };
      if (!on) return;
      var detail = add(row, "div", "bp-detail");
      if (s.newer)
        add(
          detail,
          "p",
          "",
          "In another ship than the " + s.name.split(" ")[0] + " you used last. It is there until that ship is claimed, destroyed or disappears."
        );
      if (s.doubt)
        add(
          detail,
          "p",
          "",
          "A " + s.name.split(" ")[0] + " of yours " + s.doubt.why + " " + when(s.doubt.at) + ". The log does not say if it was this one."
        );
      s.items.forEach(function (i) {
        var line = add(detail, "div", "bp-line mine");
        add(line, "i", "", String(i.n));
        add(line, "span", "", i.name);
      });
      if (!state.control) return;
      var clear = add(detail, "button", "", "Clear, it's gone");
      clear.type = "button";
      clear.onclick = function () {
        if (window.confirm("Clear what is left in " + s.name + "?"))
          change({ id: s.id, empty: true }, clear);
      };
    });
  }
  // Food, pens and magazines: bought, used, and how many to buy.
  function supplies(root, state, words, opened, open) {
    var data = state.supplies,
      kinds = { food: "Food and drink", medical: "Medical", ammo: "Ammo" };
    root.textContent = "";
    add(
      root,
      "p",
      "bp-note",
      "Bought comes from the game log. Used is an estimate: what you took in hand or fitted, less what you put back within ten minutes. Food you eat where you find it and loose rounds are missed."
    );
    if (!data.items.length)
      add(root, "p", "bp-note", "Nothing bought or used yet in this PC's game logs.");
    else {
      add(root, "h4", "", "Bought but not seen used, by patch");
      data.patches.forEach(function (p, i) {
        var n = 0,
          cost = 0;
        data.items.forEach(function (item) {
          if (!item.by[p.version]) return;
          var s = spare(item.by[p.version]);
          n += s.n;
          cost += s.cost;
        });
        var box = add(root, "div", "bp-row"),
          head = add(box, "div", "bp-head");
        add(head, "em", "", String(n));
        add(head, "b", "", p.version + (i ? "" : ", now"));
        add(
          head,
          "small",
          "",
          "About " +
            money(cost) +
            " · " +
            p.hours +
            " hours with the game open, " +
            day(p.from) +
            " to " +
            (i ? day(p.to) : "now")
        );
      });
    }
    Object.keys(kinds).forEach(function (kind) {
      var rows = data.items.filter(function (i) {
        var text = plain(i.name);
        return (
          i.kind === kind &&
          words.every(function (w) {
            return text.indexOf(w) >= 0;
          })
        );
      });
      if (!rows.length) return;
      add(root, "h4", "", kinds[kind]);
      rows.forEach(function (i) {
        var on = opened === i.item,
          box = add(root, "div", "bp-row"),
          head = add(box, "button", "bp-head");
        head.type = "button";
        head.setAttribute("aria-expanded", String(on));
        add(
          head,
          "em",
          "",
          i.rate == null ? "–" : "≈" + Math.ceil(i.rate)
        );
        add(head, "b", "", i.name);
        add(
          head,
          "small",
          "",
          (i.rate == null ? "Too little use to suggest" : "for 10 hours of play") +
            " · bought " +
            i.all.bought +
            ", used about " +
            i.all.used
        );
        head.onclick = function () {
          open(on ? "" : i.item);
        };
        if (!on) return;
        var detail = add(box, "div", "bp-detail");
        data.patches.forEach(function (p) {
          var s = i.by[p.version];
          if (!s) return;
          var line = add(detail, "div", "bp-line");
          add(line, "i", "", p.version);
          add(
            line,
            "span",
            "",
            "bought " +
              s.bought +
              (s.bought ? " for " + money(s.cost) : "") +
              ", used about " +
              s.used
          );
        });
      });
    });
  }
  // A major patch puts everything in one station and wipes supplies. A
  // hotfix seldom does. The log does not say, so the player does.
  function ask(root, p, done) {
    if (p.major) return question();
    var open = add(
      root,
      "button",
      "",
      "Hotfix " + p.version + ": items moved or wiped?"
    );
    open.type = "button";
    open.onclick = function () {
      root.textContent = "";
      question();
    };
    function question() {
      var box = add(root, "div", "bp-row"),
        body = add(box, "div", "bp-count");
      function kinds(n) {
        return n + (n === 1 ? " kind" : " kinds");
      }
      function choose(label, list, value) {
        var pick = add(body, "select", "");
        pick.setAttribute("aria-label", label);
        list.forEach(function (one) {
          add(pick, "option", "", one[1]).value = one[0];
        });
        pick.value = value;
        return pick;
      }
      add(
        body,
        "b",
        "",
        (p.major ? "Patch " : "Hotfix ") + p.version + ": what happened to your items?"
      );
      add(
        body,
        "small",
        "",
        "This is about counts from before it: " +
          kinds(p.kept) +
          " of item, and " +
          kinds(p.gone) +
          " of ammo, food and medical supplies. What you counted since stays. A copy of the old counts stays on this PC."
      );
      var stations = Object.keys(p.places)
        .sort(function (a, b) {
          return p.places[a] < p.places[b] ? -1 : 1;
        })
        .map(function (id) {
          return [id, "All moved to " + p.places[id]];
        });
      var where = choose(
          "Where items went",
          [["", "Nothing moved"]].concat(stations),
          p.major && p.suggest && p.places[p.suggest] ? p.suggest : ""
        ),
        wiped = choose(
          "Ammo and supplies",
          [
            ["", "Ammo, food and medical supplies kept"],
            ["wiped", "Ammo, food and medical supplies wiped"],
          ],
          p.major ? "wiped" : ""
        );
      function answer(label, plain) {
        var button = add(body, "button", "", label);
        button.type = "button";
        button.onclick = function () {
          var to = plain ? "" : where.value,
            wipe = !plain && wiped.value === "wiped";
          if (
            !window.confirm(
              (to
                ? "Move all counts from before it to " + p.places[to]
                : "Leave all counts where they are") +
                (wipe
                  ? ", and set ammo, food and medical supplies to 0?"
                  : "?") +
                " Dogleg asks once for each patch."
            )
          )
            return;
          button.disabled = true;
          request(
            "/api/inventory/patch",
            { place: to || null, wipe: wipe },
            function (code, value) {
              button.disabled = false;
              done(code, value);
            }
          );
        };
      }
      answer("Save", false);
      answer("Nothing changed", true);
    }
  }
  // `close` is given on the tablet, whose header has the button for it.
  function build(root, close) {
    var state = null,
      gone = false,
      opened = "",
      limit = PAGE,
      typed = "",
      last = "",
      sort = { by: "", down: false };
    root.className = "blueprints";
    var top = add(root, "div", "bp-top"),
      search = add(top, "input", "bp-search"),
      places = add(top, "select", "bp-kind"),
      note = add(root, "p", "bp-note"),
      problem = add(root, "p", "bp-problem"),
      parts = window.DoglegParts.filters(
        root,
        function () {
          limit = PAGE;
          opened = "";
          draw();
        },
        { kinds: true }
      ),
      patched = add(root, "div", ""),
      asked = "",
      list = add(root, "div", "bp-list");
    root.insertBefore(parts.box, note);
    search.type = "text";
    search.placeholder = "Item or place";
    search.setAttribute("aria-label", "Search inventory");
    search.setAttribute("autocomplete", "off");
    search.setAttribute("autocorrect", "off");
    places.setAttribute("aria-label", "Place");
    problem.setAttribute("role", "alert");
    var tabs = add(top, "div", "bp-tabs"),
      stock = add(tabs, "button", "bp-stock", "Supplies"),
      store = add(tabs, "button", "bp-stock", "Stor-Alls"),
      swap = add(tabs, "button", "bp-scan", "Scan");
    stock.type = store.type = swap.type = "button";
    swap.style.display = store.style.display = "none";
    var scan = add(root, "div", "bp-scanner"),
      docked = add(root, "div", "bp-list bp-supplies"),
      used = add(root, "div", "bp-list bp-supplies"),
      part = "",
      asking = "",
      drawn = "",
      pickers = [],
      view = "",
      leave = null;
    scan.style.display = used.style.display = "none";
    // One of "scan", "supplies", "boxes" or "" for the moves.
    function show(next) {
      if (leave) leave();
      leave = next === "scan" ? scanner(scan) : null;
      view = next;
      opened = "";
      swap.textContent = view === "scan" ? "Moves" : "Scan";
      stock.textContent = view === "supplies" ? "Moves" : "Supplies";
      store.textContent = view === "boxes" ? "Moves" : "Boxes and ships";
      search.style.display = view === "scan" ? "none" : "";
      search.placeholder = view ? "Item" : "Item or place";
      scan.style.display = view === "scan" ? "" : "none";
      used.style.display =
        view === "supplies" || view === "boxes" ? "" : "none";
      used.textContent = "";
      docked.style.display = view === "boxes" ? "" : "none";
      drawn = "";
      parts.box.style.display =
        places.style.display =
        note.style.display =
        patched.style.display =
        list.style.display =
        foot.style.display =
          view ? "none" : "";
      problem.textContent = "";
      draw();
    }
    swap.onclick = function () {
      show(view === "scan" ? "" : "scan");
    };
    stock.onclick = function () {
      show(view === "supplies" ? "" : "supplies");
    };
    store.onclick = function () {
      show(view === "boxes" ? "" : "boxes");
    };
    function call(change, button) {
      button.disabled = true;
      request(
        "/api/inventory/box",
        change,
        function (code, value) {
          if (gone) return;
          button.disabled = false;
          problem.textContent =
            code === 200 ? "" : "Not saved. Check the connection.";
          if (code === 200) take(value, true);
        }
      );
    }
    var foot = add(
      root,
      "p",
      "",
      "From this PC's game logs. They name items you move, store, take out or buy, but not what the freight elevator carries. They tell what goes into a Stor-All, but not what a bag you store has in it, or what is used up or lost. Set a count again when it looks wrong."
    );
    search.oninput = places.onchange = function () {
      limit = PAGE;
      opened = "";
      draw();
    };
    function key(item) {
      return item.place + "|" + item.item;
    }
    // The places, the ones with the most items first.
    function options() {
      var many = {};
      state.items.forEach(function (i) {
        many[i.place] = (many[i.place] || 0) + 1;
      });
      var text = JSON.stringify([many, state.places]);
      if (places.shown === text) return;
      var now = places.value;
      places.shown = text;
      places.textContent = "";
      add(places, "option", "", "Every place").value = "";
      Object.keys(many)
        .sort(function (a, b) {
          return many[b] - many[a];
        })
        .forEach(function (id) {
          add(places, "option", "", state.places[id]).value = id;
        });
      places.value = now;
    }
    function save(item, count, button) {
      button.disabled = true;
      request(
        "/api/inventory",
        { place: item.place, item: item.item, count: count },
        function (code, value) {
          if (gone) return;
          problem.textContent =
            code === 200 ? "" : "Not saved. Check the connection.";
          button.disabled = false;
          if (code !== 200) return;
          typed = "";
          take(value, true);
        }
      );
    }
    function patch() {
      var p = state.control && state.patch,
        text = JSON.stringify(p || "");
      // Drawn once, so a new move does not undo what was picked.
      if (text === asked) return;
      asked = text;
      patched.textContent = "";
      if (p)
        ask(patched, p, function (code, value) {
          if (gone) return;
          problem.textContent =
            code === 200 ? "" : "Not saved. Check the connection.";
          if (code === 200) take(value, true);
        });
    }
    function detail(box, item) {
      window.DoglegDetails.draw(box, { name: item.name });
      if (item.count) {
        add(box, "h4", "", "Count");
        add(
          box,
          "p",
          "",
          (item.count.from === "scan"
            ? "The scan read "
            : item.count.from === "patch"
              ? "Carried over the patch: "
              : item.count.from === "start"
                ? "Never scanned here, and empty since the last major patch: "
                : "You counted ") +
            item.count.set +
            " " +
            when(item.count.at) +
            ". Moves since then are added and taken off." +
            (item.count.unread
              ? " One or more stacks had a number that did not read, so there are more."
              : "") +
            (item.count.short
              ? " More came out than that, so the count was too low."
              : "")
        );
      }
      if (item.moves.length) add(box, "h4", "", "Latest moves");
      item.moves.forEach(function (m) {
        var line = add(box, "div", "bp-line" + (m.n > 0 ? " mine" : ""));
        add(line, "i", "", m.n > 0 ? "In" : "Out");
        add(line, "span", "", did(m) + ", " + when(m.at));
      });
      if (!state.control) return;
      add(box, "h4", "", "How many are there now?");
      var field = add(box, "input", ""),
        set = add(box, "button", "", "Set count");
      field.type = "text";
      field.setAttribute("pattern", "[0-9]*");
      field.setAttribute("aria-label", "Count of " + item.name);
      field.value = typed;
      field.oninput = function () {
        typed = field.value;
      };
      set.type = "button";
      set.onclick = function () {
        if (!/^\d{1,6}$/.test(field.value.trim())) {
          problem.textContent = "Type a whole number, such as 12.";
          return;
        }
        save(item, Number(field.value), set);
      };
      if (item.count && item.count.from === "you") {
        var clear = add(box, "button", "", "Remove count");
        clear.type = "button";
        clear.onclick = function () {
          save(item, null, clear);
        };
      }
    }
    function draw() {
      if (!state || gone) return;
      options();
      swap.style.display =
        state.control && DoglegVersion.offers("scan") ? "" : "none";
      store.style.display =
        view === "boxes" || state.boxes.length || state.ships.length || state.control
          ? ""
          : "none";
      if (view === "supplies") {
        supplies(
          used,
          state,
          plain(search.value).split(" ").filter(Boolean),
          opened,
          function (item) {
            opened = item;
            draw();
          }
        );
        return;
      }
      if (view === "boxes") {
        dock();
        boxes(
          used,
          state,
          plain(search.value).split(" ").filter(Boolean),
          opened,
          function (id) {
            opened = id;
            draw();
          },
          call
        );
        return;
      }
      patch();
      var rows = pick(state, places.value, search.value);
      function partOf(item) {
        return window.DoglegParts.of({ name: item.name });
      }
      parts.show(rows.map(partOf));
      rows = rows.filter(function (item) {
        return parts.fits(partOf(item));
      });
      var cols = window.DoglegParts.columns(rows, partOf, {
        size: true,
        most: 3,
        narrow: 1,
      });
      note.textContent = state.left
        ? "Reading your old game logs, " + state.left + " to go."
        : !state.items.length
          ? "Nothing stored or taken out yet in this PC's game logs."
          : rows.length +
            (rows.length === 1 ? " item" : " items") +
            ", newest first. A number there starts from " +
            (DoglegVersion.offers("scan") ? "the scan or from " : "") +
            "your own count, and follows the moves logged since. Others show only what went in (+) and came out (−) since " +
            day(state.since) +
            ".";
      list.textContent = "";
      // The time of the newest thing known about an item: a move or a count.
      function latest(item) {
        var move = item.moves[0];
        return move && !(item.count && item.count.at > move.at)
          ? move.at
          : item.count.at;
      }
      window.DoglegTable.draw(list, {
        label: "Items",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        redraw: draw,
        id: key,
        mark: function (item) {
          return item.count ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          typed = "";
          problem.textContent = "";
          draw();
        },
        columns: [
          {
            name: "Item",
            text: function (item) {
              return item.name;
            },
            by: function (item) {
              return item.name;
            },
            sub: function (item) {
              var p = partOf(item);
              return !p
                ? ""
                : cols.length
                  ? p.kind
                  : p.size + " \u00b7 " + window.DoglegParts.brief(p);
            },
          },
        ].concat(cols, [
          {
            name: "There",
            number: true,
            text: function (item) {
              return item.count ? there(item.count).replace(" there", "") : "";
            },
            by: function (item) {
              return item.count ? item.count.now : null;
            },
          },
          {
            name: "In and out",
            number: true,
            // The parts need its room, and the details have it.
            cls: cols.length ? "line wide" : "line",
            text: function (item) {
              return sum(item);
            },
            by: function (item) {
              return item.in || item.out ? (item.in || 0) - (item.out || 0) : null;
            },
          },
          {
            name: "Where",
            text: function (item) {
              return state.places[item.place];
            },
            by: function (item) {
              return state.places[item.place];
            },
          },
          {
            name: "Last change",
            down: true,
            text: function (item) {
              var move = item.moves[0];
              return move && !(item.count && item.count.at > move.at)
                ? did(move) + ", " + when(move.at)
                : (item.count.from === "scan"
                    ? "scanned "
                    : item.count.from === "patch"
                      ? "carried over the patch "
                      : item.count.from === "start"
                        ? "empty after the patch "
                        : "counted ") + when(item.count.at);
            },
            by: latest,
          },
        ]),
        detail: detail,
      });
      if (rows.length > limit) {
        var more = add(list, "button", "bp-more", "Show more");
        more.type = "button";
        more.onclick = function () {
          limit += PAGE;
          draw();
        };
      }
    }
    // The forms for cargo stay as they are until what they ask changes, so
    // nothing typed is lost to a move in the log.
    function dock(again) {
      var d = state.dock,
        up = d.raised ? d.raised.at : 0,
        down = d.lowered ? d.lowered.at : 0,
        now = JSON.stringify([d.raised, d.lowered, d.ship, d.at, state.ships]);
      if (!state.control || (now === drawn && !again)) return;
      if (asking !== up + "," + down) {
        asking = up + "," + down;
        part = down > up ? "unload" : up ? "load" : part;
      }
      drawn = now;
      pickers.forEach(function (p) {
        p.stop();
      });
      pickers = cargo(docked, state, load, part, function (id) {
        part = id;
        problem.textContent = "";
        dock(true);
      });
    }
    // Sends one after the other, and stops at the first that is refused.
    function load(jobs, button, wrong) {
      problem.textContent = wrong || "";
      if (!jobs) return;
      button.disabled = true;
      (function next(i) {
        request("/api/inventory/cargo", jobs[i], function (code, value) {
          if (gone) return;
          if (code !== 200) {
            button.disabled = false;
            problem.textContent =
              code === 422
                ? "Not saved. Pick cargo that is counted by the piece."
                : "Not saved. Check the numbers and try again.";
            if (i) poll();
            return;
          }
          if (i + 1 < jobs.length) return next(i + 1);
          button.disabled = false;
          drawn = "";
          take(value, true);
        });
      })(0);
    }
    function take(value, saved) {
      if (gone || !value || value.mark === last) return;
      state = value;
      // A new move must not take away the field someone is typing in.
      var at = document.activeElement;
      if (
        !saved &&
        at &&
        at.tagName === "INPUT" &&
        (list.contains(at) || used.contains(at) || docked.contains(at))
      )
        return;
      last = value.mark;
      draw();
    }
    function poll() {
      if (document.hidden) return;
      request("/api/inventory?seen=" + last, null, function (code, value) {
        if (code === 200) take(value);
        else if (!state)
          note.textContent = "The list did not load. Trying again.";
      });
    }
    note.textContent = "Loading";
    window.DoglegParts.load(draw);
    poll();
    var timer = setInterval(poll, 4000);
    return function () {
      gone = true;
      clearInterval(timer);
      if (leave) leave();
      pickers.forEach(function (p) {
        p.stop();
      });
      root.textContent = "";
    };
  }
  window.DoglegInventory = {
    build: build,
    pick: pick,
    scanner: scanner,
    ask: ask,
    when: when,
    did: did,
    there: there,
    money: money,
  };
})();

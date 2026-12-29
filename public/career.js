// Career: the player's whole time in the game, added up from the game's own
// logs on the gaming PC. Hours, contracts, jumps, ships and places, the days
// they fell on and a ribbon for each round number passed. One list for the
// laptop page and for iOS 9 Safari, so it is plain ES5 with no grid.
// It only reads. Sends no game commands.
(function () {
  "use strict";
  var DAY = 86400000,
    WEEKS = 26,
    MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
    // Monday first, as the rows of the calendar go.
    DAYS = "Mon Tue Wed Thu Fri Sat Sun".split(" "),
    LONG =
      "Mondays Tuesdays Wednesdays Thursdays Fridays Saturdays Sundays".split(
        " "
      );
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
  function count(n, one, many) {
    return group(n) + " " + (n === 1 ? one : many || one + "s");
  }
  // "2 h 36 min" for a time played, "45 min" under an hour.
  function span(ms) {
    var m = Math.round(ms / 60000);
    return m < 60
      ? m + " min"
      : group(Math.floor(m / 60)) + " h " + two(m % 60) + " min";
  }
  // A day as the server names it, "2026-12-24", as a time at midnight UTC.
  // Only ever used to count days and to read the date back.
  function stamp(d) {
    var p = d.split("-");
    return Date.UTC(Number(p[0]), Number(p[1]) - 1, Number(p[2]));
  }
  function key(at) {
    var d = new Date(at);
    return (
      d.getUTCFullYear() +
      "-" +
      two(d.getUTCMonth() + 1) +
      "-" +
      two(d.getUTCDate())
    );
  }
  // 0 for Monday to 6 for Sunday.
  function weekday(at) {
    return (new Date(at).getUTCDay() + 6) % 7;
  }
  // "Tue 3 Nov", with the year when it is not this one.
  function dayName(d, today) {
    var at = stamp(d),
      date = new Date(at),
      text =
        DAYS[weekday(at)] +
        " " +
        date.getUTCDate() +
        " " +
        MONTHS[date.getUTCMonth()];
    return today && d.slice(0, 4) !== today.slice(0, 4)
      ? text + " " + date.getUTCFullYear()
      : text;
  }
  // The same for a moment, by this display's own clock.
  function when(at, now) {
    var d = new Date(at),
      text = d.getDate() + " " + MONTHS[d.getMonth()];
    return d.getFullYear() !== new Date(now).getFullYear()
      ? text + " " + d.getFullYear()
      : text;
  }
  // How dark a day is drawn: 0 for none, 4 from six hours on.
  function level(ms) {
    if (!ms || ms < 60000) return 0;
    var h = ms / 3600000;
    return h < 2 ? 1 : h < 4 ? 2 : h < 6 ? 3 : 4;
  }
  // The last `n` weeks as columns of seven days, Monday first, ending with
  // the week of `today`. A day still to come is null.
  function weeks(days, today, n) {
    var by = {},
      end = stamp(today),
      first = end + (6 - weekday(end)) * DAY - (n * 7 - 1) * DAY,
      out = [];
    (days || []).forEach(function (d) {
      by[d.d] = d;
    });
    for (var w = 0; w < n; w++) {
      var column = [];
      for (var r = 0; r < 7; r++) {
        var at = first + (w * 7 + r) * DAY,
          d = key(at);
        column.push(
          at > end ? null : by[d] || { d: d, ms: 0, done: 0, jumps: 0 }
        );
      }
      out.push(column);
    }
    return out;
  }
  // "3 PM" for an hour of the day.
  function hour(h) {
    return (h % 12 || 12) + (h < 12 ? " AM" : " PM");
  }
  // When most of the play falls: "Mostly Fridays, around 2 PM". The hour is
  // the middle of the three in a row with the most time.
  function habit(hours, weekdays) {
    var best = -1,
      at = 0,
      most = 0,
      which = -1;
    for (var h = 0; h < 24; h++) {
      var sum = hours[(h + 23) % 24] + hours[h] + hours[(h + 1) % 24];
      if (sum > best) {
        best = sum;
        at = h;
      }
    }
    // The server counts from Sunday.
    for (var d = 0; d < 7; d++)
      if (weekdays[d] > most) {
        most = weekdays[d];
        which = (d + 6) % 7;
      }
    if (which < 0 || best <= 0) return "";
    return "Mostly " + LONG[which] + ", around " + hour(at) + ".";
  }
  // What a ribbon still asks for, or what was passed last.
  function ahead(r) {
    var got = null;
    r.steps.forEach(function (s) {
      if (s.at) got = s;
    });
    if (r.next == null)
      return { text: "Every ribbon of this kind is yours.", share: 1 };
    var from = got ? got.n : 0,
      share = Math.max(0, Math.min(1, (r.have - from) / (r.next - from)));
    if (r.id === "streak")
      return {
        text:
          (r.have
            ? count(r.have, "day") + " in a row now"
            : "No run of days going") +
          " · " +
          group(r.next) +
          " is next",
        share: Math.max(0, Math.min(1, r.have / r.next)),
      };
    return {
      text: group(r.next - r.have) + " to go for " + group(r.next),
      share: share,
    };
  }
  // A small tree for the three days around Christmas.
  function tree(parent) {
    var ns = "http://www.w3.org/2000/svg",
      svg = document.createElementNS(ns, "svg"),
      path = document.createElementNS(ns, "path");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("class", "cr-tree");
    svg.setAttribute("aria-hidden", "true");
    path.setAttribute(
      "d",
      "M12 2.5L7 9.5H9.5L5 15.5H8L3.5 20.5H20.5L16 15.5H19L14.5 9.5H17ZM12 20.5V23"
    );
    svg.appendChild(path);
    parent.appendChild(svg);
  }
  function build(box, close, wide) {
    var view = null,
      failed = false,
      stopped = false,
      all = false,
      picked = "",
      poll = 0,
      tz = -new Date().getTimezoneOffset();
    box.className = "career" + (wide ? " wide" : "");
    box.textContent = "";
    if (close && !wide) {
      var bar = add(box, "div", "cr-bar");
      add(bar, "b", "", "Career");
      // The tablet has no room for one more button in its top row.
      if (window.DoglegAtlas && window.DoglegAtlas.open) {
        var map = add(bar, "button", "cr-map", "Star map");
        map.type = "button";
        map.onclick = window.DoglegAtlas.open;
      }
    }
    var note = add(box, "p", "cr-note"),
      body = add(box, "div", "cr-body"),
      foot = add(box, "p", "cr-foot");
    foot.textContent =
      "Read from the game's own logs on the gaming PC, as far back as they go. " +
      "A day runs from 6 AM to 6 AM, so a night past midnight stays one day. " +
      "Time is time on a server. A ship counts once your hands were on its controls, " +
      "and a place is where a plotted route started.";
    function tile(parent, name, value, small) {
      var t = add(parent, "div", "cr-tile");
      add(t, "small", "", name);
      add(t, "b", "", value);
      add(t, "span", "", small || "");
      return t;
    }
    function told(d) {
      if (!d.ms && !d.done && !d.jumps) return "not played";
      var parts = [span(d.ms)];
      if (d.done) parts.push(count(d.done, "contract"));
      if (d.jumps) parts.push(count(d.jumps, "jump"));
      return parts.join(" · ");
    }
    function calendar(parent) {
      add(parent, "h3", "", "The last " + WEEKS + " weeks");
      var grid = weeks(view.days, view.today, WEEKS),
        table = add(parent, "table", "cr-heat"),
        head = add(table, "tr", ""),
        line = add(parent, "p", "cr-day"),
        month = -1;
      table.setAttribute("aria-label", "Time played on each day");
      add(head, "th", "");
      grid.forEach(function (column) {
        var m = new Date(stamp(column[0].d)).getUTCMonth(),
          cell = add(head, "th", "");
        if (m !== month) add(cell, "span", "", MONTHS[m]);
        month = m;
      });
      function say(d) {
        line.textContent = "";
        add(line, "b", "", dayName(d.d, view.today));
        add(line, "span", "", " " + told(d));
      }
      for (var r = 0; r < 7; r++) {
        var row = add(table, "tr", "");
        add(row, "th", "", r % 2 ? "" : DAYS[r]);
        grid.forEach(function (column) {
          var d = column[r],
            cell = add(row, "td", "");
          if (!d) return;
          var dot = add(cell, "i", "l" + level(d.ms));
          dot.title = dayName(d.d, view.today) + " · " + told(d);
          if (d.d === picked) dot.className += " on";
          dot.onclick = function () {
            picked = d.d;
            var old = table.querySelector("i.on");
            if (old) old.className = old.className.replace(" on", "");
            dot.className += " on";
            say(d);
          };
        });
      }
      // The line under the calendar starts on the day last played.
      var last = null;
      view.days.forEach(function (d) {
        if (picked ? d.d === picked : d.ms) last = d;
      });
      if (last) say(last);
      else line.textContent = "Tap a day for what it held.";
    }
    function months(parent) {
      add(parent, "h3", "", "Month by month");
      var most = 1;
      view.months.forEach(function (m) {
        most = Math.max(most, m.ms);
      });
      view.months
        .slice()
        .reverse()
        .forEach(function (m) {
          var row = add(parent, "div", "cr-month");
          add(row, "span", "", MONTHS[m.m - 1] + " " + m.y);
          var track = add(row, "div", "cr-track"),
            fill = add(track, "i", "");
          fill.style.width = Math.max(1, (m.ms / most) * 100) + "%";
          add(
            row,
            "em",
            "",
            group(m.ms / 3600000) +
              " h · " +
              count(m.days, "day") +
              " · " +
              count(m.done, "contract")
          );
        });
    }
    function ribbons(parent) {
      add(parent, "h3", "", "Ribbons");
      var rack = add(parent, "div", "cr-ribbons");
      view.ribbons.forEach(function (r) {
        var row = add(rack, "div", "cr-ribbon k-" + r.id),
          name = add(row, "div", "cr-rname"),
          steps = add(row, "div", "cr-steps"),
          next = ahead(r);
        add(name, "span", "", r.name);
        add(name, "b", "", group(r.value));
        r.steps.forEach(function (s) {
          var step = add(steps, "i", s.at ? "got" : "", group(s.n));
          step.title = s.at
            ? "Earned " + when(s.at, view.now)
            : "Not yet earned";
        });
        var track = add(row, "div", "cr-track"),
          fill = add(track, "i", "");
        fill.style.width = Math.round(next.share * 100) + "%";
        add(row, "small", "", next.text);
      });
    }
    function fleet(parent) {
      add(parent, "h3", "", "Ships and vehicles");
      if (!view.ships.length) {
        add(parent, "p", "cr-idle", "No ship flown in the logs yet.");
        return;
      }
      var table = add(parent, "table", "cr-ships"),
        head = add(add(table, "thead", ""), "tr", ""),
        tbody = add(table, "tbody", "");
      ["Ship", "Days", "Jumps", "First", "Last"].forEach(function (name, i) {
        add(head, "th", i ? "num c" + i : "", name);
      });
      (all ? view.ships : view.ships.slice(0, 10)).forEach(function (s) {
        var row = add(tbody, "tr", "");
        add(row, "td", "cr-name", s.name);
        add(row, "td", "num c1", group(s.days));
        add(row, "td", "num c2", s.jumps ? group(s.jumps) : "–");
        add(row, "td", "num c3", when(s.first, view.now));
        add(row, "td", "num c4", when(s.last, view.now));
      });
      if (view.ships.length > 10) {
        var more = add(
          parent,
          "button",
          "cr-more",
          all ? "The ten most flown" : "All " + view.ships.length
        );
        more.type = "button";
        more.onclick = function () {
          all = !all;
          draw();
        };
      }
    }
    function records(parent) {
      var r = view.records,
        list;
      add(parent, "h3", "", "Records");
      list = add(parent, "div", "cr-records");
      function row(name, value, small) {
        var line = add(list, "div", "");
        add(line, "span", "", name);
        add(line, "b", "", value);
        add(line, "em", "", small || "");
      }
      if (r.session)
        row(
          "Longest session",
          span(r.session.ms),
          when(r.session.at, view.now)
        );
      if (r.day)
        row("Most in one day", span(r.day.ms), dayName(r.day.d, view.today));
      if (r.done)
        row(
          "Most contracts in a day",
          group(r.done.n),
          dayName(r.done.d, view.today)
        );
      if (r.jumps)
        row(
          "Most jumps in a day",
          group(r.jumps.n),
          dayName(r.jumps.d, view.today)
        );
      if (r.streak)
        row(
          "Longest run of days",
          count(r.streak.n, "day"),
          "to " + dayName(r.streak.d, view.today)
        );
      row(
        "In a row now",
        count(r.current, "day"),
        r.current ? "" : "Play today to start one"
      );
    }
    function habits(parent) {
      add(parent, "h3", "", "When you play");
      var bars = add(parent, "div", "cr-hours"),
        most = Math.max.apply(null, view.hours.concat([1]));
      view.hours.forEach(function (ms, h) {
        var b = add(bars, "i", "");
        b.style.height = Math.max(2, Math.round((ms / most) * 100)) + "%";
        b.title = hour(h) + " · " + group(ms / 3600000) + " h";
      });
      var axis = add(parent, "div", "cr-axis");
      ["12 AM", "6 AM", "12 PM", "6 PM"].forEach(function (name) {
        add(axis, "span", "", name);
      });
      add(parent, "p", "cr-habit", habit(view.hours, view.weekdays));
    }
    function most(parent) {
      if (view.contracts.length) {
        add(parent, "h3", "", "Contracts finished most");
        var list = add(parent, "div", "cr-tops");
        view.contracts.forEach(function (c) {
          var row = add(list, "div", "");
          add(row, "b", "", group(c.n));
          add(row, "span", "", c.title).title = c.title;
        });
      }
    }
    function ports(parent) {
      if (view.places.length) {
        add(
          parent,
          "h3",
          "",
          "Set out from most" +
            (view.systems.length ? " · " + view.systems.join(", ") : "")
        );
        var list = add(parent, "div", "cr-tops");
        view.places.forEach(function (p) {
          var row = add(list, "div", "");
          add(row, "b", "", group(p.n));
          add(row, "span", "", p.name);
        });
      }
    }
    function timeline(parent) {
      add(parent, "h3", "", "Milestones");
      var list = add(parent, "div", "cr-line");
      if (!view.timeline.length)
        add(list, "p", "cr-idle", "The first one comes with the first flight.");
      view.timeline.forEach(function (t) {
        var row = add(list, "div", t.kind);
        add(row, "span", "", when(t.at, view.now));
        add(row, "b", "", t.text);
      });
    }
    function draw() {
      note.textContent = failed
        ? "Dogleg did not answer. Trying again."
        : view && view.left
          ? "Reading older logs: " +
            view.left +
            " still to go. The numbers grow until then."
          : "";
      note.className = "cr-note" + (failed ? " bad" : "");
      if (!view) return;
      var keep = body.scrollTop,
        line = body.querySelector(".cr-line"),
        lineAt = line ? line.scrollTop : 0;
      body.textContent = "";
      var t = view.totals;
      if (!view.first) {
        add(
          body,
          "p",
          "cr-idle",
          view.left
            ? "Still reading the game's logs."
            : "No play in the game's logs yet. Fly once and your career starts here."
        );
        return;
      }
      if (/-12-2[456]$/.test(view.today)) {
        var hello = add(body, "div", "cr-hello");
        tree(hello);
        add(hello, "b", "", "Merry Christmas, pilot.");
        add(hello, "span", "", " Here is how far you have come.");
      }
      add(
        body,
        "p",
        "cr-since",
        "Since " +
          when(view.first, 0) +
          " · " +
          count(t.span || 0, "day") +
          " ago · from " +
          count(view.logs, "game log")
      );
      var tiles = add(body, "div", "cr-tiles");
      tile(
        tiles,
        "Hours",
        group(Math.floor(t.played / 3600000)),
        count(t.sessions, "session")
      );
      tile(
        tiles,
        "Days played",
        group(t.days),
        t.span ? "of " + group(t.span) : ""
      );
      tile(tiles, "Contracts", group(t.done), "finished");
      tile(tiles, "Quantum jumps", group(t.jumps), "arrived");
      tile(tiles, "Blueprints", group(t.prints), "received");
      tile(tiles, "Ships", group(t.ships), "flown");
      tile(
        tiles,
        "Places",
        group(t.places),
        t.systems ? "in " + count(t.systems, "system") : ""
      );
      tile(
        tiles,
        "Regenerations",
        group(t.deaths),
        t.claims ? count(t.claims, "insurance claim") : ""
      );
      var top = add(body, "div", "cr-row"),
        left = add(top, "div", "cr-col cr-wide"),
        right = add(top, "div", "cr-col cr-slim");
      calendar(left);
      months(left);
      ribbons(right);
      var low = add(body, "div", "cr-row"),
        a = add(low, "div", "cr-col cr-third"),
        b = add(low, "div", "cr-col cr-third"),
        c = add(low, "div", "cr-col cr-third");
      fleet(a);
      most(a);
      records(b);
      habits(b);
      ports(b);
      timeline(c);
      body.scrollTop = keep;
      line = body.querySelector(".cr-line");
      if (line) line.scrollTop = lineAt;
    }
    function load() {
      if (stopped) return;
      var path = "/api/career?tz=" + tz + (view ? "&seen=" + view.mark : "");
      request(path, function (status, value) {
        if (stopped) return;
        var was = failed;
        failed = status !== 200 && status !== 204;
        if (status === 200 && value && value.totals) {
          view = value;
          draw();
        } else if (failed !== was) draw();
      });
    }
    add(body, "p", "cr-idle", "Reading the game logs.");
    load();
    // Old logs come in within a minute of the first start. After that the
    // numbers move slowly.
    poll = window.setInterval(load, 6000);
    return function () {
      stopped = true;
      window.clearInterval(poll);
      box.textContent = "";
    };
  }
  window.DoglegCareer = {
    build: build,
    weeks: weeks,
    level: level,
    habit: habit,
    ahead: ahead,
    span: span,
    // Set by a page that can show the career from somewhere else.
    open: null,
  };
})();

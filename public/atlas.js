// Star map: the three systems as the game files place them, lit up where the
// player has been, with every quantum jump the game's logs name both ends of
// drawn between them. It turns, zooms and plays the whole history back.
// One page for the laptop and for iOS 9 Safari, so it is plain ES5 on a 2D
// canvas, with no grid. It only reads. Sends no game commands.
(function () {
  "use strict";
  var MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
    KIND = {
      star: "Star",
      planet: "Planet",
      moon: "Moon",
      station: "Station",
      city: "Landing zone",
      outpost: "Outpost",
      point: "Lagrange point",
      jump: "Jump point",
      rocks: "Asteroid field",
      site: "Site",
    },
    // The light of each star, and what a dot of each kind measures.
    TINT = { Stanton: "255,233,176", Pyro: "255,146,84", Nyx: "196,214,255" },
    SIZE = { star: 8, planet: 5.5, moon: 3.6, station: 3.2, city: 3.6 },
    TABS = ["Stanton", "Pyro", "Nyx"],
    ICE = "98,228,246",
    MINT = "94,240,198",
    AMBER = "255,185,87",
    // How long the end of a jump waits for the server, which reads the game's
    // log every five seconds and is asked every eight.
    HOLD = 30000,
    // Kilometers to a pixel at the closest look.
    CLOSE = 0.25,
    // Where this display keeps whether the paths flown before are drawn.
    PATHS = "dogleg.atlas.paths",
    TILT = 0.95;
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
  function group(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  function count(n, one, many) {
    return group(n) + " " + (n === 1 ? one : many || one + "s");
  }
  // "14 Sep", with the year when it is not this one.
  function when(at) {
    if (!at) return "";
    var d = new Date(at),
      text = d.getDate() + " " + MONTHS[d.getMonth()];
    return d.getFullYear() !== new Date().getFullYear()
      ? text + " " + d.getFullYear()
      : text;
  }
  // A distance in space: "412 km", "38,200 km", "12.9 million km".
  function far(km) {
    if (km >= 1e9)
      return (km / 1e9).toFixed(km >= 1e10 ? 1 : 2) + " billion km";
    if (km >= 1e6) return (km / 1e6).toFixed(km >= 1e7 ? 1 : 2) + " million km";
    return group(km) + " km";
  }
  function span(a, b) {
    var x = a[0] - b[0],
      y = a[1] - b[1],
      z = a[2] - b[2];
    return Math.sqrt(x * x + y * y + z * z);
  }
  // A place on the ground is only known to be at its planet or moon: turned
  // parents do not turn the positions in the game files. Such a place has no
  // dot of its own and counts for the body it is on.
  function grounded(p, places) {
    var up = p.a == null ? null : places[p.a];
    return (
      !!up &&
      (up.k === "planet" || up.k === "moon") &&
      (p.k === "city" || p.k === "outpost" || p.k === "site")
    );
  }
  /**
   * Reads the server's answer into what the map draws.
   * places: each with `body` (the dot it is drawn at), `kids` (places on its
   *   ground), `all` (visits here and on the ground) and `since` (the first
   *   of those). legs: { at, a, b } by dot, -1 where the log names no place.
   */
  function prep(view) {
    var places = view.places.map(function (p, i) {
      return {
        i: i,
        n: p.n,
        s: p.s,
        k: p.k,
        p: p.p,
        a: p.a,
        h: !!p.h,
        v: p.v || 0,
        f: p.f || 0,
        l: p.l || 0,
        d: p.d || 0,
        kids: [],
        all: p.v || 0,
        since: p.f || 0,
        until: p.l || 0,
        lost: p.d || 0,
      };
    });
    places.forEach(function (p) {
      p.body = grounded(p, places) ? p.a : p.i;
      if (p.body !== p.i) {
        var b = places[p.body];
        b.kids.push(p.i);
        b.all += p.v;
        b.lost += p.d;
        if (p.f && (!b.since || p.f < b.since)) b.since = p.f;
        if (p.l > b.until) b.until = p.l;
      }
    });
    // How deep each dot hangs, so a parent is always worked out first.
    places.forEach(function (p) {
      var depth = 0;
      for (var at = p; at.a != null && depth < 9; at = places[at.a]) depth++;
      p.depth = depth;
    });
    var legs = view.legs.map(function (l) {
      var from = l[1] >= 0 ? places[l[1]] : null,
        to = l[2] >= 0 ? places[l[2]] : null;
      return {
        at: l[0],
        from: l[1],
        to: l[2],
        a: from ? from.body : -1,
        b: to ? to.body : -1,
        s: from ? from.s : to ? to.s : -1,
        ship: view.ships[l[3]] || "",
      };
    });
    return { places: places, legs: legs };
  }
  /**
   * The jumps from `lo` up to `cut` as lanes between dots: { a, b, n, last },
   * a < b. A jump inside one dot, to another system or with an end the log
   * does not name is no lane. `ship` keeps only the jumps flown in that ship.
   */
  function lanes(places, legs, cut, lo, ship) {
    var by = {},
      out = [];
    for (var j = lo || 0; j < cut && j < legs.length; j++) {
      var l = legs[j];
      if (ship && l.ship !== ship) continue;
      if (l.a < 0 || l.b < 0 || l.a === l.b) continue;
      if (places[l.a].s !== places[l.b].s) continue;
      var a = Math.min(l.a, l.b),
        b = Math.max(l.a, l.b),
        key = a + "-" + b;
      if (!by[key]) out.push((by[key] = { a: a, b: b, n: 0, last: 0 }));
      by[key].n++;
      by[key].last = l.at;
    }
    return out;
  }
  // Where a point in space lands on the screen. `yaw` turns the system about
  // its pole and `pitch` tips it toward the eye, 0 being straight down on it.
  function project(cam, p) {
    var x = p[0] - cam.target[0],
      y = p[1] - cam.target[1],
      z = p[2] - cam.target[2],
      c = Math.cos(cam.yaw),
      s = Math.sin(cam.yaw),
      rx = x * c - y * s,
      ry = x * s + y * c,
      cp = Math.cos(cam.pitch),
      sp = Math.sin(cam.pitch);
    return [
      cam.cx + rx * cam.zoom,
      cam.cy - (ry * cp + z * sp) * cam.zoom,
      ry * sp - z * cp,
    ];
  }
  // The first jump of the last sitting: back from the end for as long as no
  // two jumps are more than three hours apart.
  function sitting(legs) {
    var j = legs.length - 1;
    while (j > 0 && legs[j].at - legs[j - 1].at < 3 * 3600000) j--;
    return Math.max(0, j);
  }
  /**
   * Where a jump stands: the point on the line from `start` to `end` with
   * `left` still to go. Null when that is farther than the two are apart, so
   * the jump set out from elsewhere.
   */
  function under(start, end, left) {
    var whole = span(start, end);
    if (!whole || left > whole * 1.02) return null;
    var t = Math.max(0, Math.min(1, left / whole));
    return [0, 1, 2].map(function (i) {
      return end[i] + (start[i] - end[i]) * t;
    });
  }
  function paths(on) {
    try {
      if (on === undefined) return window.localStorage.getItem(PATHS) !== "off";
      window.localStorage.setItem(PATHS, on ? "on" : "off");
    } catch (ignore) {}
    return on === undefined || on;
  }
  // A fixed sky: the same few hundred stars on every start.
  var SKY = (function () {
    var seed = 20261227,
      out = [];
    function roll() {
      seed = (seed * 1103515245 + 12345) % 2147483648;
      return seed / 2147483648;
    }
    for (var i = 0; i < 260; i++) {
      var u = roll() * 2 - 1,
        t = roll() * Math.PI * 2,
        r = Math.sqrt(1 - u * u);
      out.push([r * Math.cos(t), r * Math.sin(t), u, 0.25 + roll() * 0.6]);
    }
    return out;
  })();

  function build(box, close, wide) {
    var root = add(box, "div", "atlas" + (wide ? " wide" : "")),
      stopped = false,
      failed = false,
      view = null,
      data = null,
      poll = 0,
      frames = 0,
      raf = 0,
      // What is shown: the system, the chosen dot, how many jumps are counted.
      sys = -1,
      chosen = -1,
      cut = 0,
      cursor = 0,
      // The first jump counted, and the one ship whose jumps are.
      lo = 0,
      range = "all",
      ship = "",
      told = {},
      storyEnd = 0,
      playing = false,
      pace = 1,
      lastTick = 0,
      ripples = [],
      cam = { yaw: 0.5, pitch: TILT, zoom: 1, target: [0, 0, 0], cx: 0, cy: 0 },
      aim = { yaw: 0.5, pitch: TILT, zoom: 1, target: [0, 0, 0] },
      fit = 1,
      size = { w: 0, h: 0, r: 1 },
      // The jump under way, from the game's own reports.
      live = null,
      // Where that jump ended, until the server's answer says so as well.
      held = null,
      trailing = paths(),
      filter = "all",
      sort = { by: "Visits", down: true },
      limit = 60,
      hold = {},
      drawn = [];
    if (!wide) {
      var bar = add(root, "div", "at-bar");
      add(bar, "h2", "", "Star map");
    }
    var note = add(root, "p", "at-note"),
      main = add(root, "div", "at-main"),
      left = add(main, "div", "at-left"),
      side = add(main, "div", "at-side"),
      tabs = add(left, "div", "at-tabs"),
      stage = add(left, "div", "at-stage"),
      canvas = add(stage, "canvas", ""),
      front = canvas.getContext("2d"),
      // The map at rest is drawn once and kept, so the slow beat of where
      // the player is costs a copy and a ring, not the whole map again.
      back = document.createElement("canvas"),
      ctx = front,
      still = false,
      rough = false,
      youAt = null,
      tools = add(stage, "div", "at-tools"),
      caption = add(stage, "div", "at-caption"),
      status = add(stage, "div", "at-status"),
      story = add(stage, "div", "at-story"),
      tip = add(stage, "div", "at-tip"),
      time = add(left, "div", "at-time"),
      play = add(time, "button", "at-play", "Replay"),
      slider = add(time, "input", "at-slider"),
      date = add(time, "span", "at-date"),
      fast = add(time, "button", "at-pace", "1×"),
      spans = add(left, "div", "at-range"),
      totals = add(side, "div", "at-totals"),
      card = add(side, "div", "at-card"),
      records = add(side, "div", "at-kinds at-records"),
      kinds = add(side, "div", "at-kinds"),
      near = add(side, "div", "at-near"),
      fresh = add(side, "div", "at-near at-fresh"),
      listHead = add(left, "div", "at-filter"),
      list = add(left, "div", "at-list");
    // The tablet is one column: the sums come before the long list.
    if (!wide) left.insertBefore(side, listHead);
    status.setAttribute("role", "status");
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "Star map of the places you have been");
    slider.type = "range";
    slider.min = "0";
    slider.step = "1";
    slider.setAttribute("aria-label", "Point in your history");
    play.type = fast.type = "button";
    [
      [
        "+",
        "Closer",
        function () {
          zoomBy(1.7);
        },
      ],
      [
        "\u2212",
        "Farther",
        function () {
          zoomBy(1 / 1.7);
        },
      ],
      [
        "All",
        "Whole system",
        function () {
          choose(-1);
          frame(true);
        },
      ],
      [
        "You",
        "Where you are",
        function () {
          toYou();
        },
      ],
    ].forEach(function (t) {
      var b = add(tools, "button", "", t[0]);
      b.type = "button";
      b.title = t[1];
      b.setAttribute("aria-label", t[1]);
      b.onclick = t[2];
    });
    // Off, only the jump under way and the one cut short before it are drawn.
    var trails = add(tools, "button", "", "Paths");
    trails.type = "button";
    function sayPaths() {
      trails.className = "at-paths" + (trailing ? " on" : "");
      trails.title = trailing ? "Hide previous paths" : "Show previous paths";
      trails.setAttribute("aria-label", "Previous paths");
      trails.setAttribute("aria-pressed", String(trailing));
    }
    sayPaths();
    trails.onclick = function () {
      trailing = paths(!trailing);
      sayPaths();
      wake();
    };

    function place(i) {
      return data.places[i];
    }
    // The dot a place is drawn at.
    function body(i) {
      return i < 0 ? -1 : place(i).body;
    }
    /**
     * Where the player is when no jump is under way: { s, p }, with `i` for the
     * dot of a place. Without `i` it is a point in open space.
     */
    function stand() {
      if (held) return held;
      if (view.out) return { s: view.out.s, p: view.out.p };
      if (!view.last) return null;
      var b = place(body(view.last.place));
      return { s: b.s, p: b.p, i: b.i };
    }
    function answer() {
      return JSON.stringify([view.last, view.out, view.astray]);
    }
    function all() {
      return !data || cut >= data.legs.length;
    }
    // The moment the map shows: now, or the jump the replay stands at.
    function moment() {
      return all() ? Infinity : cut ? data.legs[cut - 1].at : 0;
    }
    function star(s) {
      for (var i = 0; i < data.places.length; i++)
        if (place(i).s === s && place(i).k === "star") return i;
      return -1;
    }
    // Sets the look that shows the whole system.
    function frame(turn) {
      if (!data || sys < 0) return;
      var far = 1;
      // By the planets and what circles the star with them. A jump point
      // far outside still shows at the edge.
      data.places.forEach(function (p) {
        if (
          p.s === sys &&
          p.body === p.i &&
          p.k !== "jump" &&
          !/Gateway$/.test(p.n)
        )
          far = Math.max(far, Math.sqrt(p.p[0] * p.p[0] + p.p[1] * p.p[1]));
      });
      (view.rings || []).forEach(function (r) {
        if (r.system === view.systems[sys]) far = Math.max(far, r.outer);
      });
      fit = Math.min(size.w * 0.46, (size.h * 0.46) / Math.cos(TILT)) / far;
      aim.zoom = fit;
      aim.target = [0, 0, 0];
      if (turn) aim.pitch = TILT;
      wake();
    }
    function show(s, keep) {
      if (s === sys || s < 0) return;
      sys = s;
      if (!keep) chosen = -1;
      frame(true);
      cam.zoom = aim.zoom * 0.6;
      cam.target = [0, 0, 0];
      limit = 60;
      panels();
    }
    function choose(i) {
      chosen = i;
      if (i >= 0) {
        var p = place(i);
        if (p.s !== sys) show(p.s, true);
        var b = place(p.body);
        aim.target = b.p.slice();
        // Near enough to tell a moon from its planet, and no farther out.
        var want = fit;
        if (b.k !== "star") {
          var up = b.a == null ? null : place(b.a),
            reach = up && up.k !== "star" ? span(b.p, up.p) : 0;
          data.places.forEach(function (q) {
            if (q.a === b.i && q.body === q.i)
              reach = Math.max(reach, span(q.p, b.p));
          });
          want = reach
            ? Math.min(CLOSE, (Math.min(size.w, size.h) * 0.3) / reach)
            : fit * 6;
        }
        aim.zoom = Math.max(aim.zoom, Math.min(want, CLOSE));
      }
      panels();
      wake();
    }
    function zoomBy(k) {
      aim.zoom = Math.max(fit * 0.5, Math.min(CLOSE, aim.zoom * k));
      wake();
    }
    function toYou() {
      var at = live && live.p ? live : stand();
      if (!at) return;
      if (at === live || at.i == null) {
        choose(-1);
        show(at.s, true);
        aim.target = at.p.slice();
        aim.zoom = Math.max(aim.zoom, fit * 2);
        wake();
      } else choose(view.last.place);
    }

    // ---- drawing -------------------------------------------------------
    function measure() {
      var w = stage.clientWidth,
        h = stage.clientHeight,
        r = Math.min(window.devicePixelRatio || 1, 2);
      if (!w || !h) return;
      if (w !== size.w || h !== size.h || r !== size.r) {
        size = { w: w, h: h, r: r };
        canvas.width = back.width = Math.round(w * r);
        canvas.height = back.height = Math.round(h * r);
        still = false;
        canvas.style.width = w + "px";
        canvas.style.height = h + "px";
        frame(false);
      }
      cam.cx = w / 2;
      cam.cy = h / 2;
    }
    function ellipse(x, y, rx, ry) {
      ctx.save();
      ctx.translate(x, y);
      ctx.scale(1, ry / rx);
      ctx.beginPath();
      ctx.arc(0, 0, rx, 0, Math.PI * 2);
      ctx.restore();
    }
    // A lane bends a little, the same way whichever end it is flown from.
    function bend(a, b) {
      var mx = (a[0] + b[0]) / 2,
        my = (a[1] + b[1]) / 2;
      return [mx - (b[1] - a[1]) * 0.12, my + (b[0] - a[0]) * 0.12];
    }
    function along(a, c, b, t) {
      var u = 1 - t;
      return [
        u * u * a[0] + 2 * u * t * c[0] + t * t * b[0],
        u * u * a[1] + 2 * u * t * c[1] + t * t * b[1],
      ];
    }
    function beat(now) {
      if (!youAt) return;
      var t = (now % 1800) / 1800;
      front.setTransform(size.r, 0, 0, size.r, 0, 0);
      front.beginPath();
      front.arc(youAt[0], youAt[1], 7 + t * 13, 0, Math.PI * 2);
      front.lineWidth = 1.6;
      front.strokeStyle = "rgba(" + AMBER + "," + (1 - t) * 0.9 + ")";
      front.stroke();
    }
    function paint(now) {
      var w = size.w,
        h = size.h,
        tint = TINT[view.systems[sys]] || TINT.Nyx,
        at = moment(),
        // A place counts for a stretch of time when it was seen within it.
        from = lo && data.legs[lo] ? data.legs[lo].at - 3600000 : 0,
        places = data.places;
      ctx.setTransform(size.r, 0, 0, size.r, 0, 0);
      ctx.clearRect(0, 0, w, h);
      // The sky turns with the system and stays far away.
      var sky = {
        yaw: cam.yaw,
        pitch: cam.pitch,
        zoom: 1,
        target: [0, 0, 0],
        cx: 0,
        cy: 0,
      };
      SKY.forEach(function (s) {
        var q = project(sky, s);
        if (q[2] < 0) return;
        ctx.fillStyle = "rgba(190,215,235," + s[3] * 0.55 + ")";
        ctx.fillRect(
          w / 2 + q[0] * w * 0.75,
          h / 2 + q[1] * w * 0.75,
          1.2,
          1.2
        );
      });
      var origin = project(cam, [0, 0, 0]),
        flat = Math.cos(cam.pitch),
        belts = [];
      // Belts of rock.
      (view.rings || []).forEach(function (r) {
        if (r.system !== view.systems[sys]) return;
        var mid = ((r.inner + r.outer) / 2) * cam.zoom,
          thick = Math.max(2, (r.outer - r.inner) * cam.zoom);
        if (mid < 8) return;
        ellipse(origin[0], origin[1], mid, Math.max(0.5, mid * flat));
        ctx.lineWidth = thick;
        ctx.strokeStyle = "rgba(150,170,190,0.10)";
        ctx.stroke();
        ctx.lineWidth = 1;
        ctx.setLineDash([2, 5]);
        ctx.strokeStyle = "rgba(170,190,210,0.32)";
        ctx.stroke();
        ctx.setLineDash([]);
        belts.push({
          text: r.name.toUpperCase(),
          x: origin[0],
          y: origin[1] + mid * flat + 12,
        });
      });
      // Where each dot stands, and which of them fold into their parent
      // because they are too close to tell apart at this look.
      var pos = [],
        shown = [],
        rep = [],
        lit = [],
        sum = [],
        order = [];
      places.forEach(function (p) {
        if (p.s !== sys || p.body !== p.i) return;
        pos[p.i] = project(cam, p.p);
        shown[p.i] = true;
        rep[p.i] = p.i;
        sum[p.i] = p.all;
        lit[p.i] = p.since > 0 && p.since <= at && p.until >= from;
        order.push(p);
      });
      order.sort(function (a, b) {
        return a.depth - b.depth;
      });
      for (var o = order.length - 1; o >= 0; o--) {
        var p = order[o],
          up = p.a != null && pos[p.a] ? p.a : -1;
        if (up < 0 || p.i === body(chosen)) continue;
        var dx = pos[p.i][0] - pos[up][0],
          dy = pos[p.i][1] - pos[up][1],
          room = (SIZE[places[up].k] || 2.4) + 5;
        if (dx * dx + dy * dy < room * room) {
          shown[p.i] = false;
          sum[up] += sum[p.i];
          lit[up] = lit[up] || lit[p.i];
        }
      }
      order.forEach(function (p) {
        if (!shown[p.i])
          rep[p.i] = p.a != null && rep[p.a] != null ? rep[p.a] : p.i;
      });
      // Orbits: a planet's about the star, a moon's about its planet.
      order.forEach(function (p) {
        if (!shown[p.i] || (p.k !== "planet" && p.k !== "moon")) return;
        var c = p.k === "moon" && p.a != null && pos[p.a] ? places[p.a] : null,
          mid = c ? pos[c.i] : origin,
          ax = p.p[0] - (c ? c.p[0] : 0),
          ay = p.p[1] - (c ? c.p[1] : 0),
          rad = Math.sqrt(ax * ax + ay * ay) * cam.zoom;
        if (rad < 10 || rad > 6000) return;
        ellipse(mid[0], mid[1], rad, Math.max(0.5, rad * flat));
        ctx.lineWidth = 1;
        ctx.strokeStyle = "rgba(98,228,246," + (c ? 0.13 : 0.16) + ")";
        ctx.stroke();
      });
      // Lanes, the busiest brightest.
      var merged = {},
        ways = [];
      (trailing ? lanesNow() : []).forEach(function (l) {
        var a = rep[l.a],
          b = rep[l.b];
        if (a == null || b == null || a === b) return;
        var key = Math.min(a, b) + "-" + Math.max(a, b);
        if (!merged[key])
          ways.push(
            (merged[key] = { a: Math.min(a, b), b: Math.max(a, b), n: 0 })
          );
        merged[key].n += l.n;
      });
      ways.forEach(function (l) {
        var a = pos[l.a],
          b = pos[l.b],
          c = bend(a, b),
          heat = Math.min(1, Math.log(1 + l.n) / Math.log(60));
        ctx.beginPath();
        ctx.moveTo(a[0], a[1]);
        ctx.quadraticCurveTo(c[0], c[1], b[0], b[1]);
        // The old tablet draws the glow only once the map has come to rest.
        if (!rough) {
          ctx.lineWidth = 3 + heat * 5;
          ctx.strokeStyle = "rgba(" + ICE + "," + (0.05 + heat * 0.09) + ")";
          ctx.stroke();
        }
        ctx.lineWidth = 0.8 + heat * 1.6;
        ctx.strokeStyle = "rgba(" + ICE + "," + (0.3 + heat * 0.6) + ")";
        ctx.stroke();
      });
      // The replay's own jump, and the few before it as a fading tail.
      if (!all() && data.legs.length) {
        for (var back = 6; back >= 0; back--) {
          var j = Math.floor(cursor) - back,
            l = data.legs[j];
          if (!l || l.a < 0 || l.b < 0) continue;
          var a = rep[l.a],
            b = rep[l.b];
          if (a == null || b == null || a === b) continue;
          var from = pos[a],
            to = pos[b],
            swap = a > b,
            c = swap ? bend(to, from) : bend(from, to),
            t = back ? 1 : cursor - Math.floor(cursor),
            steps = Math.max(2, Math.round(24 * t));
          ctx.beginPath();
          ctx.moveTo(from[0], from[1]);
          for (var n = 1; n <= steps; n++) {
            var q = along(from, c, to, (t * n) / steps);
            ctx.lineTo(q[0], q[1]);
          }
          ctx.lineWidth = back ? 1.6 : 2.4;
          ctx.strokeStyle =
            "rgba(" + AMBER + "," + (back ? 0.5 - back * 0.07 : 0.95) + ")";
          ctx.stroke();
          if (!back) {
            var head = along(from, c, to, t),
              glow = ctx.createRadialGradient(
                head[0],
                head[1],
                0,
                head[0],
                head[1],
                14
              );
            glow.addColorStop(0, "rgba(255,240,210,1)");
            glow.addColorStop(0.3, "rgba(" + AMBER + ",0.7)");
            glow.addColorStop(1, "rgba(" + AMBER + ",0)");
            ctx.fillStyle = glow;
            ctx.beginPath();
            ctx.arc(head[0], head[1], 14, 0, Math.PI * 2);
            ctx.fill();
          }
        }
      }
      // Dots, far ones first.
      var dots = order.filter(function (p) {
        return shown[p.i];
      });
      dots.sort(function (a, b) {
        return pos[b.i][2] - pos[a.i][2];
      });
      drawn = [];
      dots.forEach(function (p) {
        var q = pos[p.i],
          r = SIZE[p.k] || 2.4;
        if (q[0] < -40 || q[0] > w + 40 || q[1] < -40 || q[1] > h + 40) return;
        drawn.push({ i: p.i, x: q[0], y: q[1], r: r });
        if (p.k === "star") {
          var sun = ctx.createRadialGradient(q[0], q[1], 0, q[0], q[1], 46);
          sun.addColorStop(0, "rgba(255,255,255,1)");
          sun.addColorStop(0.12, "rgba(" + tint + ",0.95)");
          sun.addColorStop(0.4, "rgba(" + tint + ",0.22)");
          sun.addColorStop(1, "rgba(" + tint + ",0)");
          ctx.fillStyle = sun;
          ctx.beginPath();
          ctx.arc(q[0], q[1], 46, 0, Math.PI * 2);
          ctx.fill();
          return;
        }
        if (lit[p.i]) {
          var halo =
              r + 3 + Math.min(13, 2.4 * (Math.log(1 + sum[p.i]) / Math.LN2)),
            g = ctx.createRadialGradient(q[0], q[1], r * 0.5, q[0], q[1], halo);
          g.addColorStop(0, "rgba(" + MINT + ",0.55)");
          g.addColorStop(1, "rgba(" + MINT + ",0)");
          ctx.fillStyle = g;
          ctx.beginPath();
          ctx.arc(q[0], q[1], halo, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillStyle = "rgb(" + MINT + ")";
          ctx.beginPath();
          ctx.arc(q[0], q[1], r, 0, Math.PI * 2);
          ctx.fill();
        } else {
          ctx.fillStyle = "#0a1620";
          ctx.strokeStyle =
            p.k === "planet" || p.k === "moon" ? "#5f8296" : "#3f5c6c";
          ctx.lineWidth = 1.2;
          ctx.beginPath();
          ctx.arc(q[0], q[1], r, 0, Math.PI * 2);
          ctx.fill();
          ctx.stroke();
        }
      });
      // A ring that widens where a place was seen for the first time.
      ripples = ripples.filter(function (r) {
        return now - r.at < 900;
      });
      ripples.forEach(function (r) {
        var at = rep[r.i] != null ? pos[rep[r.i]] : null,
          t = (now - r.at) / 900;
        if (!at) return;
        ctx.beginPath();
        ctx.arc(at[0], at[1], 6 + t * 26, 0, Math.PI * 2);
        ctx.lineWidth = 2;
        ctx.strokeStyle = "rgba(" + MINT + "," + (1 - t) * 0.9 + ")";
        ctx.stroke();
      });
      // The chosen dot, and where the player is.
      var pick = chosen >= 0 ? rep[body(chosen)] : null;
      if (pick != null && pos[pick]) {
        ctx.beginPath();
        ctx.arc(
          pos[pick][0],
          pos[pick][1],
          (SIZE[places[pick].k] || 2.4) + 7,
          0,
          Math.PI * 2
        );
        ctx.lineWidth = 1.5;
        ctx.strokeStyle = "rgb(" + ICE + ")";
        ctx.stroke();
      }
      var you = null,
        youText = "";
      if (all()) {
        var spot = stand(),
          line = function (a, b, dash) {
            ctx.beginPath();
            ctx.moveTo(a[0], a[1]);
            ctx.lineTo(b[0], b[1]);
            if (dash) ctx.setLineDash([4, 5]);
            ctx.lineWidth = dash ? 1.2 : 1.8;
            ctx.strokeStyle = "rgba(" + AMBER + "," + (dash ? 0.7 : 0.6) + ")";
            ctx.stroke();
            ctx.setLineDash([]);
          },
          cutAt = held ? held.was : view.out;
        // The part flown of a jump that was cut short.
        if (cutAt && cutAt.start && cutAt.s === sys)
          line(project(cam, cutAt.start), project(cam, cutAt.p));
        if (live && live.s === sys && rep[live.to] != null) {
          youText = "IN QUANTUM";
          you = pos[rep[live.to]];
          if (live.p) {
            line(project(cam, live.start), you, true);
            you = project(cam, live.p);
          }
        } else if ((!live || live.to < 0) && spot && spot.s === sys) {
          // On the way to somewhere unknown, or there: this is the last point.
          youText = live || view.astray ? "LAST KNOWN" : "YOU";
          you = spot.i == null ? project(cam, spot.p) : pos[rep[spot.i]];
        }
        if (you) {
          ctx.beginPath();
          ctx.arc(you[0], you[1], 4.2, 0, Math.PI * 2);
          ctx.fillStyle = "rgb(" + AMBER + ")";
          ctx.fill();
        }
      }
      youAt = you;
      // Names, the weightiest first, none over another.
      var taken = [],
        names = drawn.map(function (d) {
          var p = places[d.i],
            score =
              d.i === pick
                ? 1e9
                : p.k === "star"
                  ? 1e8
                  : p.k === "planet"
                    ? 1e7
                    : lit[d.i]
                      ? 1e5 + sum[d.i]
                      : p.k === "moon"
                        ? 900
                        : p.k === "station" || p.k === "city"
                          ? 500
                          : drawn.length < 45
                            ? 100
                            : 0;
          return { d: d, p: p, score: score };
        });
      names.sort(function (a, b) {
        return b.score - a.score;
      });
      ctx.textAlign = "left";
      ctx.textBaseline = "middle";
      if (you) {
        ctx.font = "600 10px 'IBM Plex Mono', Consolas, monospace";
        var tw = ctx.measureText(youText).width;
        taken.push([you[0] - tw / 2 - 3, you[1] - 30, tw + 6, 14]);
        ctx.fillStyle = "rgb(" + AMBER + ")";
        ctx.fillText(youText, you[0] - tw / 2, you[1] - 23);
      }
      names.forEach(function (n) {
        if (!n.score || taken.length > 70) return;
        var big = n.p.k === "star" || n.p.k === "planet",
          on = lit[n.d.i] || n.p.k === "star";
        ctx.font =
          (big ? "600 14px" : "500 12px") +
          " 'Barlow Condensed', Barlow, 'Helvetica Neue', sans-serif";
        var text = big ? n.p.n.toUpperCase() : n.p.n,
          tw = ctx.measureText(text).width,
          x = n.d.x + n.d.r + 7,
          y = n.d.y - (n.p.k === "star" ? 16 : 0),
          rect = [x - 2, y - 8, tw + 4, 16];
        if (x + tw > w - 4) return;
        for (var k = 0; k < taken.length; k++) {
          var o = taken[k];
          if (
            rect[0] < o[0] + o[2] &&
            o[0] < rect[0] + rect[2] &&
            rect[1] < o[1] + o[3] &&
            o[1] < rect[1] + rect[3]
          )
            return;
        }
        taken.push(rect);
        ctx.fillStyle = n.d.i === pick ? "#ffffff" : on ? "#dcecf4" : "#6c8898";
        ctx.fillText(text, x, y);
      });
      // A belt's name, where no place's name is in the way.
      ctx.font = "600 10px 'IBM Plex Mono', Consolas, monospace";
      ctx.fillStyle = "rgba(150,172,190,0.7)";
      belts.forEach(function (b) {
        var tw = ctx.measureText(b.text).width,
          rect = [b.x - tw / 2 - 2, b.y - 7, tw + 4, 14];
        if (b.y > h - 6) return;
        for (var k = 0; k < taken.length; k++) {
          var o = taken[k];
          if (
            rect[0] < o[0] + o[2] &&
            o[0] < rect[0] + rect[2] &&
            rect[1] < o[1] + o[3] &&
            o[1] < rect[1] + rect[3]
          )
            return;
        }
        ctx.fillText(b.text, rect[0] + 2, b.y);
      });
      ctx.textBaseline = "alphabetic";
    }
    var laneCache = { key: "", lanes: [] };
    function lanesNow() {
      var n = all() ? data.legs.length : cut,
        key = [n, lo, ship, view.mark].join("|");
      if (laneCache.key !== key)
        laneCache = {
          key: key,
          lanes: lanes(data.places, data.legs, n, lo, ship),
        };
      return laneCache.lanes;
    }
    // A line of the story the replay tells, over the map for a moment.
    function tell(text, big) {
      var now = Date.now();
      if (!big && now < storyEnd) return;
      storyEnd = now + (big ? 2600 : 1100);
      story.textContent = text;
      story.className = "at-story on" + (big ? " big" : "");
      window.setTimeout(
        function () {
          if (Date.now() >= storyEnd - 50) story.className = "at-story";
        },
        big ? 2600 : 1100
      );
    }
    // One step of the look and of the replay. Draws only while something moves.
    function tick(now) {
      raf = 0;
      if (stopped || !data || sys < 0) return;
      measure();
      var dt = Math.min(80, now - (lastTick || now));
      lastTick = now;
      if (playing) {
        var before = Math.floor(cursor);
        cursor += (dt / 1000) * 7 * pace;
        if (cursor >= data.legs.length) {
          cursor = data.legs.length;
          playing = false;
        }
        var here = Math.floor(cursor);
        for (var j = before; j < here; j++) landed(j, now);
        if (here !== before || !playing) {
          cut = Math.min(data.legs.length, here + (playing ? 0 : 0));
          var l = data.legs[here];
          if (l && l.s >= 0 && l.s !== sys) show(l.s);
          if (l && l.s >= 0 && !lo && !told[l.s]) {
            told[l.s] = true;
            tell(
              "First time in " + view.systems[l.s] + " \u00b7 " + when(l.at),
              true
            );
          }
          clock();
        }
      }
      var ease = 1 - Math.pow(0.002, dt / 1000),
        moving = playing || ripples.length > 0;
      ["yaw", "pitch"].forEach(function (k) {
        if (Math.abs(aim[k] - cam[k]) > 0.0005) moving = true;
        cam[k] += (aim[k] - cam[k]) * ease;
      });
      var z = Math.log(aim.zoom / cam.zoom);
      if (Math.abs(z) > 0.002) moving = true;
      cam.zoom *= Math.exp(z * ease);
      for (var i = 0; i < 3; i++) {
        var gap = aim.target[i] - cam.target[i];
        if (Math.abs(gap) * cam.zoom > 0.3) moving = true;
        cam.target[i] += gap * ease;
      }
      if (moving || !still) {
        rough = moving && !wide;
        ctx = moving ? front : back.getContext("2d");
        paint(now);
        ctx = front;
        still = !moving;
      }
      if (!moving) {
        front.setTransform(1, 0, 0, 1, 0, 0);
        front.clearRect(0, 0, canvas.width, canvas.height);
        front.drawImage(back, 0, 0);
      }
      beat(now);
      // The mark of where the player is beats slowly, so a slow step does.
      if (moving) wake();
      else if (youAt)
        raf = -window.setTimeout(function () {
          raf = 0;
          if (!stopped) raf = window.requestAnimationFrame(tick);
        }, 66);
    }
    function wake() {
      if (stopped) return;
      still = false;
      if (raf < 0) {
        window.clearTimeout(-raf);
        raf = 0;
      }
      if (!raf) raf = window.requestAnimationFrame(tick);
    }
    // A jump of the replay has ended: a place seen then for the first time rings.
    function landed(j, now) {
      var l = data.legs[j];
      if (!l || l.to < 0) return;
      var p = place(l.to),
        b = place(p.body),
        next = data.legs[j + 1] ? data.legs[j + 1].at : Infinity,
        first = function (q) {
          return q.f >= l.at - 1000 && q.f < next;
        };
      if (
        b.s !== sys ||
        !(first(p) || (b.since >= l.at - 1000 && b.since < next))
      )
        return;
      ripples.push({ i: b.i, at: now });
      if (pace < 10) tell("First time at " + (first(p) ? p.n : b.n));
    }

    // ---- the panels beside the map --------------------------------------
    function clock() {
      slider.min = String(Math.min(lo, data.legs.length));
      slider.max = String(data.legs.length);
      slider.value = String(all() ? data.legs.length : cut);
      play.textContent = playing ? "Pause" : all() ? "Replay" : "Play";
      play.className = "at-play" + (playing ? " on" : "");
      if (all())
        date.textContent =
          "Today \u00b7 " + count(Math.max(0, data.legs.length - lo), "jump");
      else {
        var l = data.legs[Math.min(cut, data.legs.length - 1)];
        date.textContent =
          when(l.at) +
          " \u00b7 jump " +
          group(cut + 1) +
          " of " +
          group(data.legs.length) +
          (l.ship ? " \u00b7 " + l.ship : "");
      }
    }
    function tile(parent, label, value, sub) {
      var t = add(parent, "div", "at-tile");
      add(t, "small", "", label);
      add(t, "b", "", value);
      add(t, "span", "", sub || "");
    }
    // Places the star map shows by itself, the star left out.
    function known(p) {
      return !p.h && p.k !== "star";
    }
    function panels() {
      if (!data) return;
      var places = data.places,
        seen = 0,
        of = 0,
        perSeen = [],
        perOf = [];
      places.forEach(function (p) {
        if (p.v > 0 && p.k !== "star") {
          seen++;
          perSeen[p.s] = (perSeen[p.s] || 0) + 1;
        }
        if (known(p) || p.v > 0) {
          if (p.k === "star") return;
          of++;
          perOf[p.s] = (perOf[p.s] || 0) + 1;
        }
      });
      tabs.textContent = "";
      // The home system first, as the game lists them.
      var order = view.systems.map(function (name, s) {
        return s;
      });
      order.sort(function (a, b) {
        return TABS.indexOf(view.systems[a]) - TABS.indexOf(view.systems[b]);
      });
      order.forEach(function (s) {
        var name = view.systems[s];
        if (!perOf[s]) return;
        var b = add(tabs, "button", s === sys ? "on" : "");
        b.type = "button";
        add(b, "b", "", name);
        add(b, "span", "", (perSeen[s] || 0) + " of " + perOf[s]);
        b.setAttribute("aria-pressed", String(s === sys));
        b.onclick = function () {
          show(s);
          wake();
        };
      });
      caption.textContent = "";
      add(caption, "b", "", view.systems[sys]);
      add(
        caption,
        "span",
        "",
        "Drag to turn \u00b7 " +
          (wide ? "wheel" : "pinch") +
          " to zoom \u00b7 press a place"
      );
      totals.textContent = "";
      var t = view.totals,
        reached = (view.reached || []).length;
      tile(
        totals,
        "Places seen",
        group(seen),
        "of " + group(of) + " on the star map"
      );
      tile(totals, "Systems", String(reached), "of " + view.systems.length);
      tile(
        totals,
        "Jumps on the map",
        group(t.drawn),
        "of " + group(t.jumps) + " \u00b7 the rest end in open space"
      );
      tile(
        totals,
        "Flown in quantum",
        far(t.km),
        "at least, between named places"
      );
      var crossed = {};
      (view.crossings || []).forEach(function (c) {
        var a = Math.min(c[1], c[2]),
          b = Math.max(c[1], c[2]);
        crossed[a + "-" + b] = (crossed[a + "-" + b] || 0) + 1;
      });
      var gates = [];
      for (var key in crossed) {
        var ends = key.split("-");
        gates.push(
          view.systems[ends[0]] +
            " \u21c4 " +
            view.systems[ends[1]] +
            " " +
            crossed[key]
        );
      }
      if (gates.length)
        add(
          totals,
          "p",
          "at-gates",
          "Through the jump points: " + gates.join(" \u00b7 ")
        );
      detail(card, chosen);
      best();
      stretch();
      byKind();
      nearest();
      newest();
      said();
      table();
      clock();
    }
    // The stretch of time the map counts, and the ship.
    function stretch() {
      spans.textContent = "";
      var now = Date.now(),
        legs = data.legs;
      function since(ms) {
        for (var j = 0; j < legs.length; j++) if (legs[j].at >= ms) return j;
        return legs.length;
      }
      [
        ["all", "All time", 0],
        ["30", "30 days", since(now - 30 * 86400000)],
        ["7", "7 days", since(now - 7 * 86400000)],
        ["last", "Last session", sitting(legs)],
      ].forEach(function (r) {
        var b = add(spans, "button", range === r[0] ? "on" : "", r[1]);
        b.type = "button";
        b.setAttribute("aria-pressed", String(range === r[0]));
        if (range === r[0]) lo = r[2];
        b.onclick = function () {
          range = r[0];
          lo = r[2];
          playing = false;
          cut = cursor = legs.length;
          stretch();
          clock();
          wake();
        };
      });
      var by = {},
        names = [];
      legs.forEach(function (l) {
        if (!l.ship) return;
        if (!by[l.ship]) names.push(l.ship);
        by[l.ship] = (by[l.ship] || 0) + 1;
      });
      names.sort(function (a, b) {
        return by[b] - by[a];
      });
      if (names.indexOf(ship) < 0) ship = "";
      if (names.length < 2) return;
      var pick = add(spans, "select", "");
      pick.setAttribute("aria-label", "Ship");
      add(pick, "option", "", "Every ship").value = "";
      names.forEach(function (n) {
        add(pick, "option", "", n + " \u00b7 " + count(by[n], "jump")).value =
          n;
      });
      pick.value = ship;
      pick.onchange = function () {
        ship = pick.value;
        wake();
      };
    }
    // The longest jump, the busiest lane and the first jump of all.
    function best() {
      records.textContent = "";
      var legs = data.legs,
        longest = null,
        busy = null;
      legs.forEach(function (l) {
        if (l.a < 0 || l.b < 0 || place(l.a).s !== place(l.b).s) return;
        var km = span(place(l.a).p, place(l.b).p);
        if (!longest || km > longest.km) longest = { km: km, l: l };
      });
      lanes(data.places, legs, legs.length).forEach(function (l) {
        if (!busy || l.n > busy.n) busy = l;
      });
      if (!longest && !busy) return;
      add(records, "h3", "", "Records");
      function row(label, value, sub) {
        var r = add(records, "div", "at-rec");
        add(r, "span", "", label);
        add(r, "b", "", value);
        add(r, "small", "", sub);
      }
      if (longest)
        row(
          "Longest jump",
          far(longest.km),
          place(longest.l.from).n +
            " to " +
            place(longest.l.to).n +
            " \u00b7 " +
            when(longest.l.at)
        );
      if (busy)
        row(
          "Busiest lane",
          count(busy.n, "jump"),
          place(busy.a).n + " \u21c4 " + place(busy.b).n
        );
      if (legs.length)
        row(
          "First jump in the logs",
          when(legs[0].at),
          legs[0].from >= 0 && legs[0].to >= 0
            ? place(legs[0].from).n + " to " + place(legs[0].to).n
            : legs[0].ship
        );
    }
    // Where the player is, in words: under way, or where last seen.
    function said() {
      status.textContent = "";
      if (!data) return;
      if (live && live.to >= 0) {
        add(status, "b", "live", "In quantum");
        add(
          status,
          "span",
          "",
          "to " +
            place(live.to).n +
            (live.left > 0 ? " \u00b7 " + far(live.left) + " to go" : "")
        );
      } else if (live) {
        add(status, "b", "live", "In quantum");
        add(
          status,
          "span",
          "",
          (live.left > 0 ? far(live.left) + " to go" : "under way") +
            " \u00b7 the game does not say where to"
        );
      } else if (view.astray && !held) {
        add(status, "b", "", "Position unknown");
        add(
          status,
          "span",
          "",
          "the mark is the last known point. The next stop the game names puts it right."
        );
      } else if (held) {
        add(status, "b", "", "Jump ended");
        add(status, "span", "", "to " + place(held.was.to).n);
      } else if (view.out) {
        add(status, "b", "", "Dropped out");
        add(
          status,
          "span",
          "",
          (view.out.from == null
            ? "on the way to "
            : "between " + place(view.out.from).n + " and ") +
            place(view.out.to).n +
            " \u00b7 " +
            when(view.out.at)
        );
      } else if (view.last) {
        add(status, "b", "", "Last seen");
        add(
          status,
          "span",
          "",
          "at " + place(view.last.place).n + " \u00b7 " + when(view.last.at)
        );
      }
    }
    // How much of each kind of place has been seen, over all systems.
    function byKind() {
      kinds.textContent = "";
      var seen = {},
        of = {};
      data.places.forEach(function (p) {
        if (!known(p) && !p.v) return;
        of[p.k] = (of[p.k] || 0) + 1;
        if (p.v) seen[p.k] = (seen[p.k] || 0) + 1;
      });
      add(kinds, "h3", "", "Seen of each kind");
      ["planet", "moon", "city", "station", "outpost", "rocks", "site"].forEach(
        function (k) {
          if (!of[k]) return;
          var row = add(kinds, "div", "at-kind"),
            n = seen[k] || 0;
          add(row, "span", "", KIND[k] + "s");
          add(row, "b", "", n + " of " + of[k]);
          add(add(row, "i", ""), "u", "").style.width =
            Math.round((n / of[k]) * 100) + "%";
        }
      );
    }
    // The places seen for the first time most lately.
    function newest() {
      fresh.textContent = "";
      var seen = data.places.filter(function (p) {
        return p.f > 0 && p.k !== "star";
      });
      seen.sort(function (a, b) {
        return b.f - a.f;
      });
      if (!seen.length) return;
      add(fresh, "h3", "", "Newest on your map");
      links(
        fresh,
        seen.slice(0, 5).map(function (p) {
          return { i: p.i, text: p.n, n: when(p.f) };
        })
      );
    }
    function line(parent, label, value) {
      if (value == null || value === "") return;
      var row = add(parent, "div", "at-line");
      add(row, "span", "", label);
      add(row, "b", "", value);
    }
    // What is known of one place.
    function detail(parent, i) {
      parent.textContent = "";
      if (i < 0) {
        add(parent, "h3", "", "A place");
        add(
          parent,
          "p",
          "at-hint",
          "Press a dot on the map or a row in the list."
        );
        return;
      }
      var p = place(i),
        b = place(p.body),
        up = p.a != null ? place(p.a) : null;
      add(parent, "h3", "", KIND[p.k] || "Place");
      add(parent, "h4", "", p.n);
      add(
        parent,
        "p",
        "at-where",
        view.systems[p.s] +
          (up && up.k !== "star"
            ? " \u00b7 " + (p.body !== p.i ? "on " : "at ") + up.n
            : "")
      );
      if (p.v) {
        line(parent, "Times there", group(p.v));
        line(parent, "First", when(p.f));
        line(parent, "Last", when(p.l));
      } else
        add(
          parent,
          "p",
          "at-hint",
          p.k === "star"
            ? "The middle of the map."
            : b.all && b.i === p.i
              ? "Not seen here itself, only on the ground."
              : "Not seen here yet."
        );
      if (p.d) line(parent, "Last stop before dying", count(p.d, "time"));
      if (p.body === p.i && p.k !== "star") {
        var s = star(p.s);
        if (s >= 0) line(parent, "From the star", far(span(p.p, place(s).p)));
        var from = stand();
        if (from && from.i !== p.i && from.s === p.s)
          line(parent, "From where you are", far(span(p.p, from.p)));
        // The busiest lanes from here.
        var ways = [];
        lanes(data.places, data.legs, data.legs.length).forEach(function (l) {
          if (l.a === p.i || l.b === p.i)
            ways.push({ to: l.a === p.i ? l.b : l.a, n: l.n });
        });
        ways.sort(function (x, y) {
          return y.n - x.n;
        });
        if (ways.length) {
          add(parent, "h5", "", "Flown to and from most");
          links(
            parent,
            ways.slice(0, 5).map(function (x) {
              return { i: x.to, text: place(x.to).n, n: x.n };
            })
          );
        }
      }
      if (p.kids.length) {
        var ground = p.kids
            .map(function (k) {
              return place(k);
            })
            .filter(function (k) {
              return k.v > 0;
            }),
          rest = p.kids.length - ground.length;
        ground.sort(function (x, y) {
          return y.v - x.v;
        });
        add(parent, "h5", "", "On the ground here");
        links(
          parent,
          ground.slice(0, 8).map(function (k) {
            return { i: k.i, text: k.n, n: k.v };
          })
        );
        if (ground.length > 8)
          add(
            parent,
            "p",
            "at-hint",
            "and " + (ground.length - 8) + " more seen."
          );
        if (rest)
          add(
            parent,
            "p",
            "at-hint",
            count(rest, "place") + " here not seen yet."
          );
      }
    }
    function links(parent, items) {
      var box = add(parent, "div", "at-links");
      items.forEach(function (x) {
        var b = add(box, "button", "");
        b.type = "button";
        add(b, "span", "", x.text);
        add(
          b,
          "b",
          "",
          x.n == null ? "" : typeof x.n === "number" ? group(x.n) : x.n
        );
        b.onclick = function () {
          choose(x.i);
          if (stage.scrollIntoView && !wide) stage.scrollIntoView();
        };
      });
    }
    // Places not seen yet, the closest to where the player is first.
    function nearest() {
      near.textContent = "";
      var from = stand();
      if (!from) return;
      var open = [];
      data.places.forEach(function (p) {
        if (p.s !== from.s || p.body !== p.i || p.all || !known(p)) return;
        if (p.k === "rocks" || p.k === "point") return;
        open.push({ i: p.i, text: p.n, km: span(p.p, from.p) });
      });
      open.sort(function (a, b) {
        return a.km - b.km;
      });
      if (!open.length) return;
      add(
        near,
        "h3",
        "",
        "Not seen yet, nearest to " +
          (from.i == null ? "you" : place(view.last.place).n)
      );
      links(
        near,
        open.slice(0, 6).map(function (x) {
          return { i: x.i, text: x.text, n: far(x.km) };
        })
      );
    }
    function table() {
      listHead.textContent = "";
      list.textContent = "";
      add(listHead, "h3", "", "Places in " + view.systems[sys]);
      [
        ["all", "All"],
        ["seen", "Seen"],
        ["open", "Not yet"],
      ].forEach(function (f) {
        var b = add(listHead, "button", filter === f[0] ? "on" : "", f[1]);
        b.type = "button";
        b.setAttribute("aria-pressed", String(filter === f[0]));
        b.onclick = function () {
          filter = f[0];
          limit = 60;
          table();
        };
      });
      var rows = data.places.filter(function (p) {
        if (p.s !== sys || p.k === "star") return false;
        if (!known(p) && !p.v) return false;
        return filter === "all" || (filter === "seen") === p.v > 0;
      });
      var total = window.DoglegTable.draw(list, {
        label: "Places",
        cls: "at-table",
        sort: sort,
        rows: rows,
        limit: limit,
        columns: [
          {
            name: "Place",
            text: function (p) {
              return p.n;
            },
            by: function (p) {
              return p.n;
            },
            sub: function (p) {
              var up = p.a != null ? place(p.a) : null;
              return (
                (KIND[p.k] || "") +
                (up && up.k !== "star" ? " \u00b7 " + up.n : "")
              );
            },
          },
          {
            name: "Visits",
            number: true,
            text: function (p) {
              return p.v ? group(p.v) : "";
            },
            by: function (p) {
              return p.v || null;
            },
          },
          {
            name: "First",
            down: true,
            text: function (p) {
              return when(p.f);
            },
            by: function (p) {
              return p.f || null;
            },
          },
          {
            name: "Last",
            down: true,
            text: function (p) {
              return when(p.l);
            },
            by: function (p) {
              return p.l || null;
            },
          },
        ],
        id: function (p) {
          return p.i;
        },
        mark: function (p) {
          return p.v ? "at-seen" : "at-new";
        },
        opened: chosen,
        open: function (id) {
          choose(id === "" ? -1 : id);
        },
        // On the laptop the card beside the map says it. Under the row there.
        side: wide ? add(document.createElement("div"), "div") : null,
        detail: function (boxAt, p) {
          detail(boxAt, p.i);
        },
        redraw: table,
      });
      if (total > limit) {
        var more = add(list, "button", "at-more", "Show all " + total);
        more.type = "button";
        more.onclick = function () {
          limit = total;
          table();
        };
      }
      if (!total) add(list, "p", "at-hint", "Nothing here.");
      window.DoglegTable.hold(hold, chosen >= 0 && wide, function () {
        choose(-1);
      });
    }

    // ---- hands ---------------------------------------------------------
    function hit(x, y, reach) {
      var best = -1,
        d = reach * reach;
      drawn.forEach(function (n) {
        var dx = n.x - x,
          dy = n.y - y,
          q = dx * dx + dy * dy;
        if (q < d) {
          d = q;
          best = n.i;
        }
      });
      return best;
    }
    function turn(dx, dy) {
      aim.yaw += dx * 0.008;
      aim.pitch = Math.max(0.05, Math.min(1.5, aim.pitch + dy * 0.006));
      cam.yaw = aim.yaw;
      cam.pitch = aim.pitch;
      wake();
    }
    function where(e) {
      var r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    }
    var drag = null;
    canvas.onmousedown = function (e) {
      tip.className = "at-tip";
      drag = { x: e.clientX, y: e.clientY, moved: 0 };
      e.preventDefault();
    };
    function mouseMove(e) {
      if (!drag) return;
      drag.moved += Math.abs(e.clientX - drag.x) + Math.abs(e.clientY - drag.y);
      turn(e.clientX - drag.x, e.clientY - drag.y);
      drag.x = e.clientX;
      drag.y = e.clientY;
    }
    function mouseUp(e) {
      if (!drag) return;
      var still = drag.moved < 5;
      drag = null;
      if (still && e.target === canvas) {
        var at = where(e),
          i = hit(at[0], at[1], 16);
        choose(i === chosen ? -1 : i);
      }
    }
    window.addEventListener("mousemove", mouseMove);
    window.addEventListener("mouseup", mouseUp);
    canvas.addEventListener(
      "wheel",
      function (e) {
        e.preventDefault();
        zoomBy(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : 0.0016)));
        cam.zoom += (aim.zoom - cam.zoom) * 0.35;
      },
      false
    );
    var touch = null;
    function reach(t) {
      var x = t[0].clientX - t[1].clientX,
        y = t[0].clientY - t[1].clientY;
      return Math.sqrt(x * x + y * y);
    }
    canvas.addEventListener(
      "touchstart",
      function (e) {
        var t = e.touches;
        touch =
          t.length > 1
            ? { two: reach(t), zoom: aim.zoom, moved: 9 }
            : { x: t[0].clientX, y: t[0].clientY, moved: 0 };
        e.preventDefault();
      },
      false
    );
    canvas.addEventListener(
      "touchmove",
      function (e) {
        var t = e.touches;
        if (!touch) return;
        e.preventDefault();
        if (t.length > 1 && touch.two) {
          aim.zoom = Math.max(
            fit * 0.5,
            Math.min(CLOSE, (touch.zoom * reach(t)) / touch.two)
          );
          cam.zoom = aim.zoom;
          wake();
        } else if (t.length === 1 && !touch.two) {
          touch.moved +=
            Math.abs(t[0].clientX - touch.x) + Math.abs(t[0].clientY - touch.y);
          turn(t[0].clientX - touch.x, t[0].clientY - touch.y);
          touch.x = t[0].clientX;
          touch.y = t[0].clientY;
        }
      },
      false
    );
    canvas.addEventListener(
      "touchend",
      function (e) {
        var was = touch;
        if (e.touches.length) return;
        touch = null;
        if (was && !was.two && was.moved < 10) {
          var r = canvas.getBoundingClientRect(),
            i = hit(was.x - r.left, was.y - r.top, 24);
          choose(i === chosen ? -1 : i);
        }
      },
      false
    );
    play.onclick = function () {
      if (!data || !data.legs.length) return;
      if (playing) {
        playing = false;
        story.className = "at-story";
      } else {
        if (all()) {
          cursor = cut = Math.min(lo, data.legs.length - 1);
          var first = data.legs[cut];
          if (first.s >= 0) show(first.s);
          told = {};
          // Only the whole story starts where it all began.
          if (first.s >= 0 && !lo) {
            told[first.s] = true;
            tell(
              "It starts in " +
                view.systems[first.s] +
                " \u00b7 " +
                when(first.at),
              true
            );
          }
        } else cursor = cut;
        playing = true;
        lastTick = 0;
      }
      clock();
      wake();
    };
    fast.onclick = function () {
      pace = pace === 1 ? 3 : pace === 3 ? 10 : 1;
      fast.textContent = pace + "\u00d7";
    };
    slider.oninput = slider.onchange = function () {
      if (!data) return;
      playing = false;
      cut = Math.max(lo, Number(slider.value));
      cursor = cut;
      story.className = "at-story";
      var l = data.legs[Math.min(cut, data.legs.length - 1)];
      if (!all() && l && l.s >= 0 && l.s !== sys) show(l.s);
      clock();
      wake();
    };
    window.addEventListener("resize", wake);
    // What the pointer rests on, on the laptop.
    canvas.onmousemove = function (e) {
      if (drag) return;
      var at = where(e),
        i = hit(at[0], at[1], 14);
      canvas.style.cursor = i >= 0 ? "pointer" : "";
      tip.className = "at-tip" + (i >= 0 ? " on" : "");
      if (i < 0) return;
      var p = place(i);
      tip.textContent = "";
      add(tip, "b", "", p.n);
      add(
        tip,
        "span",
        "",
        (KIND[p.k] || "") +
          (p.k === "star"
            ? ""
            : p.all
              ? " \u00b7 " + count(p.all, "visit")
              : " \u00b7 not seen yet")
      );
      tip.style.left = Math.min(at[0] + 14, size.w - 220) + "px";
      tip.style.top = Math.max(at[1] - 46, 4) + "px";
    };
    canvas.onmouseleave = function () {
      tip.className = "at-tip";
    };

    // ---- the server ----------------------------------------------------
    function idle(text) {
      main.style.display = "none";
      note.textContent = text;
      note.className = "at-note";
    }
    function draw() {
      if (!view) return;
      if (!view.legs.length && !view.last) {
        idle(
          view.left
            ? "Still reading the game's logs."
            : "No travel in the game's logs yet. Make one quantum jump and your map starts here."
        );
        return;
      }
      main.style.display = "";
      note.textContent = failed
        ? "Dogleg did not answer. Trying again."
        : view.left
          ? "Reading older logs: " +
            view.left +
            " still to go. The map fills in until then."
          : "";
      note.className = "at-note" + (failed ? " bad" : "");
      var first = !data,
        keep =
          chosen >= 0 && data ? place(chosen).n + "|" + place(chosen).s : "",
        whole = !data || all();
      data = prep(view);
      chosen = -1;
      if (keep)
        data.places.forEach(function (p) {
          if (p.n + "|" + p.s === keep) chosen = p.i;
        });
      if (whole) cut = cursor = data.legs.length;
      else cut = Math.min(cut, data.legs.length);
      measure();
      if (first) {
        var s = view.last ? stand().s : view.system;
        sys = -1;
        show(s == null || s < 0 ? 0 : s);
      } else panels();
      wake();
    }
    function load() {
      if (stopped) return;
      request(
        "/api/atlas" + (view ? "?seen=" + view.mark : ""),
        function (status, value) {
          if (stopped) return;
          var was = failed;
          failed = status !== 200 && status !== 204;
          if (status === 200 && value && value.places) {
            // Along to the next system, for a page that shows the player's.
            var moved =
              data &&
              all() &&
              sys === view.system &&
              value.system != null &&
              value.system !== sys;
            view = value;
            if (held && held.answer !== answer()) held = null;
            draw();
            if (moved) show(value.system);
          } else if (failed !== was) draw();
        }
      );
    }
    // The jump under way. The game says where to and how far is left; with
    // the place the player set out from, that is a point on the line between.
    function watch() {
      if (stopped || !data) return;
      request("/api/frame", function (status, value) {
        if (stopped || !data) return;
        var d = (value && value.data) || {},
          // The game's own name, or the one the server worked out.
          goal = d.dest || d.aim,
          to = -1,
          was = live;
        live = null;
        if (status === 200 && d.jumpState === 4) {
          live = {
            s: view.system,
            to: -1,
            start: null,
            left: d.distance == null ? null : d.distance / 1000,
            p: null,
          };
          data.places.forEach(function (p) {
            if (goal && p.n === goal && p.s === view.system)
              to = to < 0 ? p.body : -2;
          });
          if (to >= 0) {
            var end = place(to),
              known = held && held.was.to === to ? held.was : was,
              left =
                d.distance == null
                  ? // The distance goes away first when a jump is cut short.
                    known && known.to === to
                    ? known.left
                    : null
                  : d.distance / 1000,
              from = stand(),
              // One answer that failed is not the end of a jump.
              start =
                held && known === held.was && left <= known.left
                  ? known.start
                  : from && from.s === end.s
                    ? from.p
                    : null,
              p = start && left != null ? under(start, end.p, left) : null;
            live = {
              s: end.s,
              to: to,
              start: p && start,
              left: left,
              p: p,
            };
          }
        }
        if (was && !live && was.p)
          held = {
            s: was.s,
            p: was.p,
            was: was,
            answer: answer(),
            until: Date.now() + HOLD,
          };
        else if (held && Date.now() > held.until) {
          held = null;
          if (!live) was = true;
        }
        if (live || was) {
          said();
          wake();
        }
      });
    }
    idle("Reading the game logs.");
    load();
    poll = window.setInterval(load, 8000);
    frames = window.setInterval(watch, 1500);
    return function () {
      stopped = true;
      window.clearInterval(poll);
      window.clearInterval(frames);
      if (raf > 0) window.cancelAnimationFrame(raf);
      if (raf < 0) window.clearTimeout(-raf);
      window.removeEventListener("mousemove", mouseMove);
      window.removeEventListener("mouseup", mouseUp);
      window.removeEventListener("resize", wake);
      window.DoglegTable.hold(hold, false);
      box.textContent = "";
    };
  }
  window.DoglegAtlas = {
    build: build,
    prep: prep,
    lanes: lanes,
    sitting: sitting,
    project: project,
    far: far,
    under: under,
    // Set by a page that can show the map from somewhere else.
    open: null,
  };
})();

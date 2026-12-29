// What an item is and what it does, from the game files. `lines` is shared by
// the laptop, and `draw` is the short list on iOS 9, under an item in Items and
// Crafting. Sends nothing but the name of the item it asks for.
(function () {
  "use strict";
  // As scripts/pictures.mjs draws them: one turn in so many views.
  var VIEWS = 16;
  // How many figures to show before asking for the rest.
  var FEW = 8,
    all = false,
    known = {};
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  // iOS 9 has no number formats of its own.
  function number(n) {
    var size = Math.abs(n),
      parts = String(
        size >= 1000
          ? Math.round(size)
          : size >= 10
            ? Math.round(size * 10) / 10
            : Math.round(size * 100) / 100
      ).split(".");
    parts[0] = parts[0].replace(/\B(?=(\d{3})+(?!\d))/g, ",");
    return (n < 0 ? "-" : "") + parts.join(".");
  }
  /**
   * The figures of a sheet as rows: { label, value, sub, told, changes, crafted,
   * better, best }. `stats` are those of a craft, as DoglegCrafting.plan gives them.
   * A figure they change also gets what it comes to, by the same rule as the
   * stats, and what the best material would make of it. Without all materials,
   * or all their qualities, that is from the least to the most it can be.
   */
  function lines(sheet, stats) {
    return sheet.facts.map(function (f) {
      var row = {
          // The player's word for it, as in the tables.
          label: f.label === "Class" ? "Type" : f.label,
          value: f.value,
          sub: f.sub || "",
          told: !!f.told,
          changes: false,
          crafted: "",
          better: false,
          best: "",
        },
        n = { value: f.n, low: f.n, high: f.n, best: f.n },
        gain = 0,
        sure = true;
      (stats || []).forEach(function (s) {
        if (!f.by || f.by.indexOf(s.name) < 0) return;
        row.changes = true;
        if (!s.known) sure = false;
        for (var k in n) n[k] = s.adds ? n[k] + s[k] : n[k] * s[k];
        gain += s.gain;
      });
      if (row.changes) {
        var now = number(n.value),
          low = number(n.low),
          high = number(n.high),
          best = number(n.best);
        if (sure || low === high) {
          row.crafted = now === number(f.n) ? "the same" : now + f.unit;
          row.better = gain > 0 && now !== number(f.n);
        } else row.crafted = low + " to " + high + f.unit;
        if (best !== now || !sure) row.best = best + f.unit;
      }
      return row;
    });
  }
  // The first figures, and any later one that the material changes.
  function few(rows, all) {
    return rows.filter(function (r, i) {
      return all || i < FEW || r.changes;
    });
  }
  function ask(query, done) {
    if (known[query] !== undefined) {
      done(known[query]);
      return;
    }
    var x = new XMLHttpRequest();
    x.open("GET", "/api/details?" + query, true);
    x.timeout = 8000;
    x.onload = function () {
      // An item the files say nothing about stays that way.
      if (x.status === 404) known[query] = null;
      else if (x.status !== 200) return;
      else
        try {
          known[query] = JSON.parse(x.responseText).sheet;
        } catch (ignore) {
          return;
        }
      done(known[query]);
    };
    x.send();
  }
  function query(item) {
    return (
      (item.id ? "id=" + encodeURIComponent(item.id) + "&" : "") +
      "name=" +
      encodeURIComponent(item.name)
    );
  }
  // Which way each picture was last turned, which are here, and which items
  // have none.
  var turned = {},
    here = {},
    none = {};
  /**
   * A picture of the item to turn with a finger or the mouse. The first time
   * it can take some seconds, as the PC draws it then. Returns a function that
   * stops waiting for it.
   */
  function picture(parent, item) {
    var path = "/api/details/picture?" + query(item),
      timer = 0,
      gone = false,
      tries = 0,
      from = null,
      // More than one way to hold it: a finger, a mouse and the arrow keys.
      at = turned[path] || 0,
      box;
    function stop() {
      gone = true;
      clearTimeout(timer);
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", drop);
    }
    if (none[path]) return stop;
    box = add(parent, "div", "dd-picture");
    var note = add(box, "span", "", "");
    function show() {
      turned[path] = at;
      box.style.backgroundPosition = "0 " + (at * 100) / (VIEWS - 1) + "%";
    }
    function turn(by) {
      at = (((at + by) % VIEWS) + VIEWS) % VIEWS;
      show();
    }
    function drag(x) {
      // A drag over the whole width is one full turn.
      var step = box.offsetWidth / VIEWS,
        by = Math.round((x - from) / step);
      if (!by) return;
      from += by * step;
      turn(-by);
    }
    function move(e) {
      if (from != null) drag(e.clientX);
    }
    function drop() {
      from = null;
    }
    function ready() {
      here[path] = true;
      box.className = "dd-picture ready";
      box.style.backgroundImage = 'url("' + path + '")';
      box.setAttribute("role", "img");
      box.setAttribute("aria-label", "Picture of " + item.name);
      box.tabIndex = 0;
      note.textContent = "Drag to turn";
      show();
      box.onmousedown = function (e) {
        from = e.clientX;
        e.preventDefault();
      };
      window.addEventListener("mousemove", move);
      window.addEventListener("mouseup", drop);
      box.onkeydown = function (e) {
        var by = e.key === "ArrowLeft" ? 1 : e.key === "ArrowRight" ? -1 : 0;
        if (by) {
          e.preventDefault();
          turn(by);
        }
      };
      // Sideways turns it, up and down still scrolls the page.
      var start = null;
      box.addEventListener("touchstart", function (e) {
        var t = e.touches[0];
        start = { x: t.clientX, y: t.clientY, mine: null };
        from = t.clientX;
      });
      box.addEventListener("touchmove", function (e) {
        var t = e.touches[0];
        if (!start) return;
        if (start.mine === null)
          start.mine =
            Math.abs(t.clientX - start.x) >= Math.abs(t.clientY - start.y);
        if (!start.mine) return;
        e.preventDefault();
        drag(t.clientX);
      });
      box.addEventListener("touchend", drop);
    }
    function look() {
      var x = new XMLHttpRequest();
      x.open("GET", path, true);
      x.timeout = 15000;
      x.onload = function () {
        if (gone) return;
        if (x.status === 200) ready();
        else if (x.status === 202 && tries++ < 40) {
          note.textContent = "Drawing the picture";
          timer = setTimeout(look, 2500);
        } else {
          if (x.status === 404) none[path] = true;
          if (box.parentNode) box.parentNode.removeChild(box);
        }
      };
      x.onerror = x.ontimeout = function () {
        if (!gone && box.parentNode) box.parentNode.removeChild(box);
      };
      x.send();
    }
    if (here[path]) ready();
    else look();
    return stop;
  }
  // Lists are drawn again and again, with one item open at a time.
  var drawn = function () {};
  /** Fills `parent` with the figures of one item, now or once they are here. */
  function draw(parent, item, stats) {
    drawn();
    drawn = picture(parent, item);
    var box = add(parent, "div", "dd-facts");
    function fill(sheet) {
      box.textContent = "";
      add(box, "h4", "", (sheet && sheet.is) || "What it is");
      if (!sheet) {
        add(box, "p", "", "The game files give no figures for it.");
        return;
      }
      var rows = lines(sheet, stats),
        told = false;
      var shown = few(rows, all);
      shown.forEach(function (r) {
        var line = add(
          box,
          "div",
          "bp-line dd-fact" + (r.better ? " mine" : "")
        );
        told = told || r.told;
        add(line, "i", "", r.label + (r.told ? " *" : ""));
        add(
          line,
          "span",
          "",
          r.value +
            (r.crafted ? ", yours " + r.crafted : "") +
            (r.best ? ", at best " + r.best : "") +
            (r.sub ? " (" + r.sub + ")" : "")
        );
      });
      if (sheet.several)
        add(
          box,
          "p",
          "",
          "Several items have this name. This is the usual one."
        );
      if (told)
        add(box, "p", "", "* From the game's description, not its data.");
      if (few(rows, false).length < rows.length) {
        var more = add(
          box,
          "button",
          "",
          all ? "Fewer figures" : "All " + rows.length + " figures"
        );
        more.type = "button";
        more.onclick = function () {
          all = !all;
          fill(sheet);
        };
      }
    }
    ask(
      (item.id ? "id=" + encodeURIComponent(item.id) + "&" : "") +
        "name=" +
        encodeURIComponent(item.name),
      fill
    );
  }
  window.DoglegDetails = { lines: lines, few: few, draw: draw, picture: picture };
})();

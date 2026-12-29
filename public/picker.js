// The one way to enter a name, on the laptop and the iPad: type a part of it
// and pick from the list. A name that is not on the list is not taken.
(function () {
  "use strict";
  var MOST = 40,
    asked = null,
    waiting = [];
  function plain(text) {
    var s = String(text).toLowerCase();
    if (s.normalize) s = s.normalize("NFD").replace(/[\u0300-\u036f]/g, "");
    return s
      .replace(/['’"“”.]/g, "")
      .replace(/[^a-z0-9]+/g, " ")
      .trim();
  }
  // Whether one letter more, less, other or swapped makes `a` the start of `b`.
  function near(a, b) {
    var i = 0;
    while (i < a.length && a.charAt(i) === b.charAt(i)) i++;
    if (i === a.length) return true;
    function rest(x, y) {
      return b.slice(y).indexOf(a.slice(x)) === 0;
    }
    return (
      rest(i + 1, i + 1) ||
      rest(i + 1, i) ||
      rest(i, i + 1) ||
      (a.charAt(i) === b.charAt(i + 1) &&
        a.charAt(i + 1) === b.charAt(i) &&
        rest(i + 2, i + 2))
    );
  }
  // Lower is better, -1 is no match. `loose` allows one wrong letter a word.
  function score(name, text, words, loose) {
    if (!loose) {
      if (name === text) return 0;
      if (name.indexOf(text) === 0) return 1;
    }
    var parts = name.split(" "),
      worst = 2;
    // Initials, such as RMC, and words written as one, such as StorAll.
    if (!loose && words.length === 1 && text.length > 1) {
      var first = parts
        .map(function (p) {
          return p.charAt(0);
        })
        .join("");
      if (first === text) return 2;
      if (text.length > 3 && parts.join("").indexOf(text) === 0) return 2;
    }
    for (var i = 0; i < words.length; i++) {
      var w = words[i],
        best = name.indexOf(w) >= 0 ? 3 : -1;
      for (var j = 0; j < parts.length; j++) {
        if (parts[j].indexOf(w) === 0) best = 2;
        else if (loose && best < 0 && w.length > 3 && near(w, parts[j])) best = 4;
      }
      if (best < 0) return -1;
      worst = Math.max(worst, best);
    }
    return worst;
  }
  // The rows that fit, best first. Rows given first win over equal ones.
  function find(rows, typed) {
    var text = plain(typed),
      words = text.split(" ");
    if (!text) return rows.slice();
    function pass(loose) {
      var hits = [];
      rows.forEach(function (r, i) {
        if (r.plain === undefined) r.plain = plain(r.name);
        var s = score(r.plain, text, words, loose);
        if (s >= 0) hits.push({ row: r, s: s, i: i });
      });
      hits.sort(function (a, b) {
        return (
          (b.row.near ? 1 : 0) - (a.row.near ? 1 : 0) ||
          a.s - b.s ||
          (a.row.near ? 0 : a.row.name.length - b.row.name.length) ||
          a.i - b.i
        );
      });
      return hits.map(function (h) {
        return h.row;
      });
    }
    var sure = pass(false);
    return sure.length ? sure : pass(true);
  }
  // All names the game has, asked for once a page.
  function names(done) {
    if (asked && asked.items) return done(asked);
    waiting.push(done);
    if (asked) return;
    asked = {};
    var x = new XMLHttpRequest();
    function end(value) {
      var all = waiting;
      waiting = [];
      asked = value;
      all.forEach(function (f) {
        f(value);
      });
    }
    x.open("GET", "/api/names");
    x.timeout = 20000;
    x.onload = function () {
      var value = null;
      if (x.status === 200)
        try {
          value = JSON.parse(x.responseText);
        } catch (ignore) {}
      end(value && value.items ? value : null);
    };
    x.onerror = x.ontimeout = function () {
      end(null);
    };
    x.send();
  }
  // Turns a text field into a picker. `lists` names what to search, such as
  // ["goods", "items"], the likeliest first. `first` gives what is at hand as
  // {name, note}, and is asked again each time. `pieces` leaves out what is
  // counted by the SCU. Returns what checks the field.
  function attach(input, options) {
    var box = document.createElement("div"),
      all = null,
      failed = false,
      shown = [],
      at = -1,
      gone = false,
      kept = plain(input.value);
    box.className = "picker";
    box.setAttribute("role", "listbox");
    box.style.display = "none";
    input.parentNode.insertBefore(box, input.nextSibling);
    input.setAttribute("autocomplete", "off");
    input.setAttribute("autocorrect", "off");
    input.setAttribute("autocapitalize", "off");
    input.setAttribute("role", "combobox");
    input.setAttribute("aria-expanded", "false");
    function rows() {
      var seen = {},
        out = [];
      function put(r) {
        if (seen["=" + r.name]) return;
        seen["=" + r.name] = true;
        out.push(r);
      }
      ((options.first && options.first()) || []).forEach(function (r) {
        put({ name: r.name, note: r.note, near: true });
      });
      (all || []).forEach(put);
      return out;
    }
    // The name as the list spells it, or "" when it is not on the list.
    function value() {
      var text = plain(input.value),
        hit = "";
      if (!text) return "";
      rows().some(function (r) {
        if (r.name === input.value || plain(r.name) === text) hit = r.name;
        return hit;
      });
      // What was there before stays allowed.
      return hit || (text === kept ? input.value : "");
    }
    function check() {
      var ok = !input.value.trim() || value();
      if (input.setCustomValidity)
        input.setCustomValidity(ok ? "" : "Pick a name from the list.");
      return ok;
    }
    function hide() {
      box.style.display = "none";
      input.setAttribute("aria-expanded", "false");
      at = -1;
    }
    function take(row) {
      input.value = row.name;
      check();
      hide();
      if (options.done) options.done(row.name);
    }
    function note(text) {
      var p = document.createElement("p");
      p.textContent = text;
      box.appendChild(p);
    }
    function show() {
      if (gone) return;
      var typed = input.value,
        hits = typed.trim() ? find(rows(), typed) : rows();
      if (!typed.trim())
        hits = hits.filter(function (r) {
          return r.near;
        });
      // The whole name is there, and it can be nothing else.
      if (hits.length === 1 && plain(hits[0].name) === plain(typed)) return hide();
      box.textContent = "";
      shown = hits.slice(0, MOST);
      if (at >= shown.length) at = shown.length - 1;
      shown.forEach(function (r, i) {
        var b = document.createElement("button"),
          name = document.createElement("span");
        b.type = "button";
        b.tabIndex = -1;
        b.setAttribute("role", "option");
        b.setAttribute("aria-selected", String(i === at));
        if (i === at) b.className = "on";
        name.textContent = r.name;
        b.appendChild(name);
        if (r.note) {
          var small = document.createElement("small");
          small.textContent = r.note;
          b.appendChild(small);
        }
        // Keeps the field in focus, so the list is still there for the click.
        b.onmousedown = function (e) {
          e.preventDefault();
        };
        b.onclick = function (e) {
          e.preventDefault();
          take(r);
        };
        box.appendChild(b);
      });
      if (hits.length > MOST) note(hits.length - MOST + " more. Type more of the name.");
      else if (!hits.length) {
        if (failed) note("The list of names did not load.");
        else if (!all) note("Loading the names");
        else if (typed.trim()) note(options.none || "Nothing has that name.");
        else note("Type a part of the name.");
      }
      box.style.display = "";
      input.setAttribute("aria-expanded", "true");
      var on = box.querySelector(".on");
      if (on) box.scrollTop = Math.max(0, on.offsetTop - box.clientHeight / 2);
    }
    function load() {
      if (all) return;
      names(function (value) {
        if (gone) return;
        failed = !value;
        if (value) {
          all = [];
          options.lists.forEach(function (list) {
            value[list].forEach(function (name) {
              if (!options.pieces || value.bulk.indexOf(name) < 0)
                all.push({ name: name });
            });
          });
        }
        check();
        if (document.activeElement === input && box.style.display === "") show();
      });
    }
    input.addEventListener("focus", function () {
      load();
      show();
    });
    input.addEventListener("click", function () {
      if (box.style.display === "none") show();
    });
    input.addEventListener("input", function () {
      at = -1;
      check();
      show();
    });
    input.addEventListener("blur", function () {
      var name = value();
      if (name) input.value = name;
      // A tap on the iPad takes the focus before it counts as a click.
      setTimeout(function () {
        if (document.activeElement !== input) hide();
      }, 250);
    });
    input.addEventListener("keydown", function (e) {
      var open = box.style.display === "";
      if (e.keyCode === 40 || e.keyCode === 38) {
        e.preventDefault();
        if (open) at = Math.max(0, Math.min(shown.length - 1, at + (e.keyCode === 40 ? 1 : -1)));
        show();
      } else if (e.keyCode === 13 && open && shown.length && !(at < 0 && value())) {
        // Enter takes the best match first, and only then sends the form.
        e.preventDefault();
        take(shown[Math.max(0, at)]);
      } else if (e.keyCode === 27 && open) {
        e.preventDefault();
        e.stopPropagation();
        hide();
      }
    });
    load();
    check();
    return {
      value: value,
      stop: function () {
        gone = true;
        if (box.parentNode) box.parentNode.removeChild(box);
      },
    };
  }
  window.DoglegPicker = { attach: attach, find: find };
})();

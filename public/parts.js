// What a ship part is in one line of a table: its kind, size, type (the game's
// Military, Civilian, Industrial, Stealth or Competition), grade and the main
// figures of that kind. Shared by the laptop and iOS 9. The figures come from
// the game files, one list for all pages that is read once.
(function () {
  "use strict";
  // The figures of each kind: what to call them all together, the fact that
  // gives the kind away, then [fact, heading], the ones that matter most first.
  // The first is also the one figure shown where kinds are mixed.
  var KINDS = [
      [
        "Cooler",
        [
          ["Cooling"],
          ["Power pips used", "Pips used"],
          ["EM signature", "EM"],
          ["IR signature", "IR"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Power plant",
        [
          ["Power pips made", "Pips made"],
          ["EM signature", "EM"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Shield",
        [
          ["Shield strength", "Strength"],
          ["Regeneration", "Regen a second"],
          ["Wait after a hit", "Hit delay"],
          ["Power pips used", "Pips used"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Quantum drive",
        [
          ["Quantum speed", "Speed"],
          ["Spool up"],
          ["Cooldown"],
          ["Fuel burn"],
          ["Power pips used", "Pips used"],
        ],
      ],
      [
        "Radar",
        [
          ["Aim assist to", "Aim assist"],
          ["Power pips used", "Pips used"],
          ["EM signature", "EM"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Mining laser",
        [
          ["Laser power", "Power"],
          ["Extraction power", "Extraction"],
          ["Best range"],
          ["Module Slots", "Slots"],
        ],
      ],
      [
        "Tractor beam",
        [
          ["Pull"],
          ["Full strength up to", "Full strength"],
          ["Longest range", "Range"],
        ],
      ],
      [
        "Scraper module",
        [
          ["Extraction Speed", "Speed"],
          ["Radius"],
          ["Extraction Efficiency", "Efficiency"],
        ],
      ],
      [
        "Fuel nozzle",
        [
          ["Hydrogen Flow Speed", "Hydrogen"],
          ["Quantum Flow Speed", "Quantum"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Ship weapon",
        [
          ["Damage a second", "DPS"],
          ["Damage a shot", "Per shot"],
          ["Longest range", "Range"],
          ["Fire rate", "Shots a minute"],
          ["Shot speed"],
        ],
      ],
      [
        "Missile",
        [["Damage"], ["Speed"], ["Lock time", "Lock"], ["Blast"]],
        /missile|torpedo/i,
      ],
      ["Bomb", [["Damage"], ["Blast"]], /bomb/i],
      [
        "Missile rack",
        [
          ["Missiles", "Holds"],
          ["Integrity", "HP"],
        ],
      ],
      [
        "Missile rack",
        [
          ["Torpedoes", "Holds"],
          ["Integrity", "HP"],
        ],
      ],
    ],
    // Said by the heading of a column already.
    UNIT = /( a second| a minute| HP)$/,
    // The figures that are better when they are lower.
    LESS =
      /^(Power pips used|EM signature|IR signature|Wait after a hit|Spool up|Cooldown|Fuel burn|Lock time)$/,
    book = null,
    waiting = null;
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  // As plain() in src/details.rs. iOS 9 knows no letter classes, so this takes
  // out what is not a letter.
  function plain(name) {
    return String(name)
      .replace(/\[[^\]]*\]/g, "")
      .toLowerCase()
      .replace(/[\s!-\/:-@\[-`{-\u00bf\u2000-\u206f\u2122]/g, "");
  }
  function amount(text) {
    var found = /-?\d[\d,]*(\.\d+)?/.exec(text);
    return found ? Number(found[0].replace(/,/g, "")) : null;
  }
  // One sheet of details.json as a part, or null for what goes on no ship.
  function describe(sheet) {
    if (!sheet || !/^S\d/.test(sheet.size || "")) return null;
    if (sheet.part !== undefined) return sheet.part;
    var facts = {},
      part = {
        kind: sheet.is,
        sort: sheet.is || "Ship part",
        size: sheet.size,
        type: "",
        grade: "",
        stats: [],
      };
    sheet.facts.forEach(function (f) {
      facts[f.label] = f.value;
    });
    // A sight or a barrel has a size too.
    if (facts["Takes up"]) return (sheet.part = null);
    part.type = facts["Class"] || "";
    part.grade = facts.Grade || "";
    var kind = KINDS.filter(function (k) {
      return facts[k[1][0][0]] && (!k[2] || k[2].test(sheet.is));
    })[0];
    if (kind) part.sort = kind[0];
    else if (/^mining module/i.test(sheet.is)) part.sort = "Mining module";
    (kind ? kind[1] : [["Integrity", "HP"]]).forEach(function (s) {
      var text = facts[s[0]];
      if (text)
        part.stats.push({
          fact: s[0],
          name: s[1] || s[0],
          text: text,
          n: amount(text),
        });
    });
    return (sheet.part = part);
  }
  function stat(part, name) {
    return (
      (part &&
        part.stats.filter(function (s) {
          return s.name === name;
        })[0]) ||
      null
    );
  }
  // Each figure of a part against another's: { fact, name, text, was, by, good }.
  // `by` is the difference as a share of what it was, and `good` is 1 when that
  // is better, -1 when it is worse and 0 when it is the same or not known.
  function compare(part, old) {
    if (!part || !old) return [];
    return part.stats
      .map(function (s) {
        var o = stat(old, s.name);
        if (!o || s.n == null || o.n == null) return null;
        var diff = s.n - o.n;
        return {
          fact: s.fact,
          name: s.name,
          text: s.text,
          was: o.text,
          diff: diff,
          by: o.n ? diff / Math.abs(o.n) : 0,
          good: !diff ? 0 : diff > 0 === !LESS.test(s.fact) ? 1 : -1,
        };
      })
      .filter(Boolean);
  }
  function share(by) {
    var n = Math.round(Math.abs(by) * 100);
    return (by < 0 ? "\u2212" : "+") + (n || "<1") + "%";
  }
  // The part in few words, under its name in a list of all sorts of things.
  function brief(part) {
    return part
      ? [part.kind, part.type, part.grade ? "grade " + part.grade : ""]
          .filter(Boolean)
          .join(" \u00b7 ")
      : "";
  }
  // The columns of public/table.js for a list, from the parts of its rows.
  // Only a list that is mostly parts has any. One kind of part gets a column
  // for each of its main figures, and mixed kinds share one.
  // o.size: also a size column. o.most: how many figures there is room for.
  // Past o.narrow of them they show on a wide screen only.
  function columns(rows, get, o) {
    var parts = rows.map(get).filter(Boolean),
      sorts = {},
      out = [];
    if (!parts.length || parts.length * 2 < rows.length) return out;
    function has(key) {
      return parts.some(function (p) {
        return p[key];
      });
    }
    function word(name, key) {
      out.push({
        name: name,
        text: function (r) {
          var p = get(r);
          return p ? p[key] : "";
        },
        by: function (r) {
          var p = get(r);
          return p ? p[key] : "";
        },
      });
    }
    if (o.size) word("Size", "size");
    if (has("type")) word("Type", "type");
    if (has("grade")) word("Grade", "grade");
    parts.forEach(function (p) {
      sorts[p.sort] = p;
    });
    if (Object.keys(sorts).length > 1) {
      if (o.most)
        out.push({
          name: "Main figure",
          text: function (r) {
            var p = get(r),
              s = p && p.stats[0];
            return s ? s.fact + " " + s.text : "";
          },
          // The same kind stays together, the most first.
          by: function (r) {
            var p = get(r),
              s = p && p.stats[0];
            return s ? p.sort + " " + (1e12 - (s.n || 0)) : "";
          },
        });
      return out;
    }
    var names = [];
    parts.forEach(function (p) {
      p.stats.forEach(function (s) {
        if (names.indexOf(s.name) < 0) names.push(s.name);
      });
    });
    names.slice(0, o.most).forEach(function (name, i) {
      out.push({
        name: name,
        stat: name,
        number: true,
        cls: o.narrow != null && i >= o.narrow ? "wide" : "",
        text: function (r) {
          var s = stat(get(r), name);
          return s ? s.text.replace(UNIT, "") : "";
        },
        by: function (r) {
          var s = stat(get(r), name);
          return s ? s.n : null;
        },
      });
    });
    return out;
  }
  // Reads the list and calls back once it is here, or at once if it is.
  function load(done) {
    if (book) {
      done();
      return;
    }
    if (waiting) {
      waiting.push(done);
      return;
    }
    waiting = [done];
    (function ask() {
      var x = new XMLHttpRequest();
      x.open("GET", "/api/details/parts", true);
      x.timeout = 15000;
      function again() {
        setTimeout(ask, 5000);
      }
      x.onload = function () {
        try {
          if (x.status !== 200) throw 0;
          book = JSON.parse(x.responseText);
        } catch (ignore) {
          again();
          return;
        }
        var all = waiting;
        waiting = null;
        all.forEach(function (f) {
          f();
        });
      };
      x.onerror = x.ontimeout = again;
      x.send();
    })();
  }
  // The part of an item { id, name }, where id is its blueprint, or null.
  function of(item) {
    if (!book) return null;
    var at = item.id == null ? null : book.crafted[item.id];
    if (at == null) at = book.names[plain(item.name)];
    return at == null ? null : describe(book.sheets[at]);
  }
  // Lists to pick the part, type and grade from, for the pages without
  // filters on the left. Each shows only while there is something to pick.
  // `fits` says whether a part passes, and `show` fills the lists from the
  // parts of all rows there would be without them.
  function filters(parent, change, o) {
    var box = add(parent, "div", "bp-parts"),
      all = [
        ["sort", "Part", "Every part"],
        ["type", "Type", "Every type"],
        ["grade", "Grade", "Every grade"],
      ]
        .filter(function (f) {
          return (o && o.kinds) || f[0] !== "sort";
        })
        .map(function (f) {
          var field = add(box, "select", "");
          field.setAttribute("aria-label", f[1]);
          field.style.display = "none";
          field.onchange = change;
          return { key: f[0], every: f[2], field: field, shown: "" };
        });
    function fits(part, but) {
      return all.every(function (f) {
        return (
          f.key === but ||
          !f.field.value ||
          (!!part && part[f.key] === f.field.value)
        );
      });
    }
    return {
      box: box,
      fits: fits,
      clear: function () {
        all.forEach(function (f) {
          f.field.value = "";
        });
      },
      on: function () {
        return all.some(function (f) {
          return f.field.value;
        });
      },
      show: function (parts) {
        all.forEach(function (f) {
          var seen = {},
            now = f.field.value;
          parts.forEach(function (p) {
            if (p && p[f.key] && fits(p, f.key)) seen[p[f.key]] = true;
          });
          // What is picked stays, or nothing would say why the list is empty.
          if (now) seen[now] = true;
          var names = Object.keys(seen).sort(),
            text = names.join("|");
          f.field.style.display = names.length ? "" : "none";
          if (text === f.shown) return;
          f.shown = text;
          f.field.textContent = "";
          [""].concat(names).forEach(function (n) {
            add(
              f.field,
              "option",
              "",
              !n ? f.every : f.key === "grade" ? "Grade " + n : n
            ).value = n;
          });
          f.field.value = now;
        });
      },
    };
  }
  window.DoglegParts = {
    describe: describe,
    brief: brief,
    compare: compare,
    share: share,
    columns: columns,
    load: load,
    of: of,
    filters: filters,
  };
})();

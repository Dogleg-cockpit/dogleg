// What can be crafted from what is owned, at what quality, and where to get
// the rest. The sums are shared by the laptop's Crafting page, and `build` is
// the narrow list on iOS 9. Uses the look of blueprints.css. Sends no game
// commands.
(function () {
  "use strict";
  var PAGE = 30,
    STOCK = 500,
    FLOORS = [0, 500, 600, 700, 800, 900];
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
  // Amounts are small fractions, and sums of them must still compare.
  function round(n) {
    return Math.round(n * 1e6) / 1e6;
  }
  function group(n) {
    return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  // "0.35 SCU", or "42×" for gems.
  function amount(n, loose) {
    var three = Math.round(n * 1000) / 1000,
      halves = String(three || round(n)).split(".");
    return (
      group(halves[0]) +
      (halves[1] ? "." + halves[1] : "") +
      (loose ? "×" : " SCU")
    );
  }
  // The blueprints with the parts of each, and how many of it are owned.
  function join(table, prints) {
    return prints.items
      .filter(function (i) {
        return table.items[i.id] != null;
      })
      .map(function (i) {
        return {
          id: i.id,
          name: i.name,
          plain: plain(i.name),
          kind: i.kind,
          seconds: i.seconds,
          needs: i.needs,
          solid: i.solid,
          from: i.from.map(function (n) {
            return prints.sources[n];
          }),
          recipe: table.recipes[table.items[i.id]],
        };
      });
  }
  // What there is of each material, the best first and unknown quality last.
  // Knows how much of it is in the storage, and which Stor-Alls have the rest.
  function pool(stock) {
    var all = {};
    stock.forEach(function (lot) {
      var list = (all[lot.name] = all[lot.name] || []),
        same = list.filter(function (l) {
          return l.quality === lot.quality;
        })[0];
      if (!same) {
        same = { quality: lot.quality, left: 0, stored: 0, boxes: [] };
        list.push(same);
      }
      same.left = round(same.left + lot.amount);
      if (!lot.box) same.stored = round(same.stored + lot.amount);
      else {
        var one = same.boxes.filter(function (b) {
          return b.name === lot.box;
        })[0];
        if (one) one.doubt = one.doubt || lot.doubt;
        else same.boxes.push({ name: lot.box, doubt: lot.doubt });
      }
    });
    Object.keys(all).forEach(function (name) {
      all[name].sort(function (a, b) {
        return (
          (b.quality == null ? -1 : b.quality) -
          (a.quality == null ? -1 : a.quality)
        );
      });
    });
    return all;
  }
  // Which Stor-Alls a part can take from, if any. `sure` is false when it needs
  // one that may have changed since the player entered what is in it.
  function kept(f) {
    var lot = f.uses[0] && f.uses[0].lot;
    if (!lot || !lot.boxes.length) return null;
    var needs = lot.stored < f.need;
    return {
      text:
        (needs ? (lot.stored ? "partly in " : "in ") : "also in ") +
        lot.boxes
          .map(function (b) {
            return b.name + (b.doubt ? " (may have changed)" : "");
          })
          .join(", "),
      sure:
        !needs ||
        !lot.boxes.some(function (b) {
          return b.doubt;
        }),
    };
  }
  // Only what is at the station picked. The fabricator reaches nothing else.
  function here(state) {
    return state.stock.filter(function (lot) {
      return lot.place === state.at;
    });
  }
  // The other stations that have some of a material, by quality, the most first.
  function elsewhere(name, q, state) {
    var all = [];
    state.stock.forEach(function (lot) {
      if (lot.name !== name || lot.place === state.at) return;
      if (q && !(lot.quality >= q)) return;
      var same = all.filter(function (a) {
        return (
          a.place === lot.place &&
          a.quality === lot.quality &&
          a.box === lot.box
        );
      })[0];
      if (same) same.amount = round(same.amount + lot.amount);
      else
        all.push({
          place: lot.place,
          box: lot.box,
          quality: lot.quality,
          amount: lot.amount,
        });
    });
    return all.sort(function (a, b) {
      return b.amount - a.amount;
    });
  }
  function quality(lot) {
    return lot.quality == null ? "" : ", quality " + lot.quality;
  }
  // How much to break down. That gives quality 500, so it adds to what there
  // is of 500 already.
  function topped(bits, short) {
    var have = (bits || []).filter(function (b) {
      return b.quality === STOCK;
    })[0];
    return have ? Math.max(round(short - have.left), 0) : short;
  }
  // What has to be found, after what only has to be moved here.
  function lost(short) {
    return short.filter(function (s) {
      return round(s.have + s.away) < s.need;
    });
  }
  // The lots of a material that are good enough for a part, the best first.
  function fitting(option, from, floor) {
    var least = Math.max(option.min || 0, floor || 0);
    return (from[option.name] || []).filter(function (l) {
      return (
        l.left > 0 && (!least || (l.quality != null && l.quality >= least))
      );
    });
  }
  // One part from one lot: the fabricator takes a single quality for a part.
  // `lot` is the one to use, or the best with enough of it.
  function fill(option, from, floor, lot) {
    var lots = fitting(option, from, floor),
      one =
        lot ||
        lots.filter(function (l) {
          return l.left >= option.amount;
        })[0];
    return {
      name: option.name,
      need: option.amount,
      loose: option.unit !== "SCU",
      min: Math.max(option.min || 0, floor || 0),
      uses: one
        ? [{ lot: one, quality: one.quality, amount: option.amount }]
        : [],
      ok: !!one,
      short: one ? 0 : option.amount,
      // What there is too little of, the most first.
      bits: one
        ? []
        : lots
            .map(function (l) {
              return { quality: l.quality, left: l.left };
            })
            .sort(function (a, b) {
              return b.left - a.left;
            }),
      quality: one ? one.quality : null,
    };
  }
  // Two parts can want the same material. The best for the first of them must
  // not leave the other without. Gives a lot for each part, or null.
  function share(options, from, floor) {
    var picked = [];
    function next(n) {
      if (n === options.length) return true;
      var o = options[n];
      return fitting(o, from, floor).some(function (l) {
        if (l.left < o.amount) return false;
        l.left = round(l.left - o.amount);
        picked[n] = l;
        var ok = next(n + 1);
        l.left = round(l.left + o.amount);
        return ok;
      });
    }
    return next(0) ? picked : null;
  }
  function better(a, b) {
    return (
      b.ok - a.ok ||
      (b.quality == null ? -1 : b.quality) -
        (a.quality == null ? -1 : a.quality)
    );
  }
  // What a quality does to one stat, from the ranges in the game's files.
  function effect(ranges, q) {
    var last = ranges[ranges.length - 1],
      r =
        ranges.filter(function (r) {
          return q <= r[1];
        })[0] || last;
    return r[1] === r[0]
      ? r[3]
      : r[2] + ((r[3] - r[2]) * (Math.max(q, r[0]) - r[0])) / (r[1] - r[0]);
  }
  // Each stat of the item against one as it is sold. The files do not say how
  // two parts that change the same stat add up, so those are marked.
  function results(parts, names) {
    var all = [];
    parts.forEach(function (p) {
      (p.fx || []).forEach(function (f) {
        var one = all.filter(function (s) {
            return s.id === f[0];
          })[0],
          first = f[2],
          last = f[f.length - 1],
          known = p.fill.quality != null,
          value = known ? effect(f.slice(2), p.fill.quality) : f[1] ? 0 : 1,
          // What a quality nobody knows, or a material still to be found, can
          // do at the least and at the most.
          top = effect(f.slice(2), last[1]),
          low = known ? value : effect(f.slice(2), p.fill.min || first[0]),
          high = known ? value : top;
        if (!one)
          all.push(
            (one = {
              id: f[0],
              name: names[f[0]],
              adds: !!f[1],
              up: last[3] >= first[2],
              value: f[1] ? 0 : 1,
              low: f[1] ? 0 : 1,
              high: f[1] ? 0 : 1,
              best: f[1] ? 0 : 1,
              all: 0,
              parts: 0,
              known: true,
            })
          );
        [
          ["value", value],
          ["low", low],
          ["high", high],
          ["best", top],
        ].forEach(function (v) {
          one[v[0]] = f[1] ? one[v[0]] + v[1] : one[v[0]] * v[1];
        });
        one.all++;
        // A part at the quality of a sold item changes nothing, so it does
        // not matter how it adds up.
        if (!known || Math.abs(value - (f[1] ? 0 : 1)) > 1e-9) one.parts++;
        one.known = one.known && known;
      });
    });
    all.forEach(function (s) {
      s.percent = s.adds ? 0 : (s.value - 1) * 100;
      s.gain = (s.adds ? s.value : s.percent) * (s.up ? 1 : -1);
      if (Math.abs(s.gain) < 0.05) s.gain = 0;
    });
    return all;
  }
  // With two decimals, as the fabricator shows it. It counts these two up where
  // the files lower the recoil behind them.
  var TURNED = ["Recoil Smoothness", "Recoil Handling"];
  function told(s, value) {
    var v = value == null ? s.value : value,
      n = s.adds ? v : Math.round((v - 1) * 10000) / 100;
    if (TURNED.indexOf(s.name) >= 0) n = -n;
    return (
      (n > 0 ? "+" : n < 0 ? "−" : "±") + Math.abs(n) + (s.adds ? "" : "%")
    );
  }
  // What the craft makes of a stat: one figure, or from the least to the most
  // when a material is missing or its quality is not known.
  function reach(s) {
    return s.known || told(s, s.low) === told(s, s.high)
      ? told(s)
      : told(s, s.low) + " to " + told(s, s.high);
  }
  // What the best material makes of it, or nothing when it is that already.
  function utmost(s) {
    var top = told(s, s.best);
    return s.known && top === told(s) ? "" : top;
  }
  // What the material of one part does to the item, now and at its best. For
  // one still to be found, what each of a few qualities would do.
  function does(p, names) {
    return (p.fx || [])
      .map(function (f) {
        var ranges = f.slice(2),
          q = p.fill.quality,
          s = { name: names[f[0]], adds: !!f[1] },
          now = q == null ? null : effect(ranges, q),
          steps = ranges.filter(function (r) {
            return s.adds && r[2] === r[3] && r[2] > (now || 0);
          });
        if (s.adds)
          return (
            s.name +
            (now == null ? "" : " " + told(s, now)) +
            steps
              .map(function (r) {
                return ", " + told(s, r[2]) + " from " + r[0];
              })
              .join("")
          );
        if (now == null)
          return (
            s.name +
            " by quality: " +
            [STOCK, 750, 1000]
              .filter(function (n) {
                return n >= p.fill.min;
              })
              .map(function (n) {
                return told(s, effect(ranges, n)) + " at " + n;
              })
              .join(", ")
          );
        var end = ranges[ranges.length - 1],
          top = told(s, end[3]);
        return (
          s.name +
          " " +
          told(s, now) +
          (told(s, now) === top ? "" : " now, " + top + " at " + end[1])
        );
      })
      .join("; ");
  }
  // Why a stat has no single figure yet. With `names`, also what the quality
  // of a missing material would give.
  function gaps(parts, names) {
    var lack = [],
      dim = [];
    parts.forEach(function (p) {
      if (!p.fx || p.fill.quality != null) return;
      var list = p.fill.ok ? dim : lack;
      if (list.indexOf(p.fill.name) < 0) list.push(p.fill.name);
    });
    return (
      (lack.length
        ? "Still missing: " +
          lack.join(", ") +
          (names
            ? ". " +
              parts
                .filter(function (p) {
                  return p.fx && !p.fill.ok;
                })
                .map(function (p) {
                  return does(p, names);
                })
                .join("; ") +
              ". "
            : ". Its quality decides where in the range you end up. ")
        : "") +
      (dim.length
        ? "No quality known for: " +
          dim.join(", ") +
          ". Enter it under Items, Materials, if you know it."
        : "")
    ).trim();
  }
  // One craft. With `spend`, what it takes is gone from the pool after.
  function plan(recipe, from, floor, names, spend) {
    var held = [],
      lots = [];
    recipe.parts.forEach(function (p, n) {
      var same = [];
      recipe.parts.forEach(function (other, m) {
        if (
          other.any.length === 1 &&
          p.any.length === 1 &&
          other.any[0].name === p.any[0].name
        )
          same.push(m);
      });
      if (same.length < 2 || same[0] !== n) return;
      var picked = share(
        same.map(function (m) {
          return recipe.parts[m].any[0];
        }),
        from,
        floor
      );
      same.forEach(function (m, i) {
        if (picked) lots[m] = picked[i];
      });
    });
    var parts = recipe.parts.map(function (p, n) {
        var fills = p.any.map(function (o) {
            return fill(o, from, floor, lots[n]);
          }),
          best = fills.sort(better)[0];
        if (best.ok)
          best.uses.forEach(function (u) {
            u.lot.left = round(u.lot.left - u.amount);
            held.push(u);
          });
        return { slot: p.slot, fx: p.fx, fill: best, any: p.any };
      }),
      out;
    if (recipe.pick && recipe.pick < parts.length) {
      var order = parts.slice().sort(function (a, b) {
        return better(a.fill, b.fill);
      });
      parts = parts.filter(function (p) {
        return order.indexOf(p) < recipe.pick;
      });
    }
    held.forEach(function (u) {
      var used = parts.some(function (p) {
        return p.fill.uses.indexOf(u) >= 0;
      });
      if (!spend || !used) u.lot.left = round(u.lot.left + u.amount);
    });
    var known = parts
        .map(function (p) {
          return p.fill.quality;
        })
        .filter(function (q) {
          return q != null;
        }),
      stats = results(parts, names),
      gains = stats.filter(function (s) {
        return !s.adds && s.known;
      }),
      missing = [];
    parts.forEach(function (p) {
      if (!p.fill.ok && missing.indexOf(p.fill.name) < 0)
        missing.push(p.fill.name);
    });
    out = {
      parts: parts,
      ok: !missing.length,
      missing: missing,
      low: known.length ? Math.min.apply(null, known) : null,
      high: known.length ? Math.max.apply(null, known) : null,
      unknown: known.length < parts.length,
      stats: stats,
      // How much better its stats are on average, to sort by.
      gain:
        !missing.length && gains.length
          ? gains.reduce(function (sum, s) {
              return sum + s.gain;
            }, 0) / gains.length
          : 0,
    };
    return out;
  }
  // How many there is enough material for, each part from one quality. Counts
  // to 100, which the pages show as 99+.
  function times(recipe, from, floor) {
    var need = {},
      most = 100;
    if (recipe.pick) return null;
    recipe.parts.forEach(function (p) {
      var o = p.any[0];
      (need[o.name] = need[o.name] || []).push(o);
    });
    Object.keys(need).forEach(function (name) {
      var parts = need[name],
        n = 0;
      if (parts.length === 1)
        n = fitting(parts[0], from, floor).reduce(function (sum, l) {
          return sum + Math.floor(round(l.left / parts[0].amount));
        }, 0);
      else {
        // The largest part first, from the smallest lot that has enough.
        var own = {};
        own[name] = (from[name] || []).map(function (l) {
          return { quality: l.quality, left: l.left };
        });
        parts = parts.slice().sort(function (a, b) {
          return b.amount - a.amount;
        });
        while (
          n < most &&
          parts.every(function (o) {
            var lot = fitting(o, own, floor)
              .filter(function (l) {
                return l.left >= o.amount;
              })
              .sort(function (a, b) {
                return a.left - b.left;
              })[0];
            if (lot) lot.left = round(lot.left - o.amount);
            return lot;
          })
        )
          n++;
      }
      most = Math.min(most, n);
    });
    return most;
  }
  // What the player tells the server was used.
  function used(made) {
    var all = [];
    made.parts.forEach(function (p) {
      p.fill.uses.forEach(function (u) {
        var same = all.filter(function (a) {
          return a.name === p.fill.name && a.quality === u.quality;
        })[0];
        if (same) same.amount = round(same.amount + u.amount);
        else
          all.push({ name: p.fill.name, quality: u.quality, amount: u.amount });
      });
    });
    return all;
  }
  // Items owned that give a material back when broken down, the fewest to
  // break first. Names are all the scan knows, so the poorest recipe of a name
  // counts. What comes back is taken to have the quality of a sold item.
  function breakdown(name, short, owned, items, rule) {
    var many = {},
      rows = [];
    owned.forEach(function (o) {
      var id = plain(o.name),
        one = (many[id] = many[id] || { name: o.name, n: 0, places: [] });
      one.n += o.n;
      if (one.places.indexOf(o.place) < 0) one.places.push(o.place);
    });
    Object.keys(many).forEach(function (id) {
      var one = many[id],
        kinds = items.filter(function (i) {
          return i.plain === id;
        }),
        gives = Infinity;
      if (!kinds.length || !one.n) return;
      kinds.forEach(function (i) {
        var sum = 0;
        if (!window.DoglegPrices.barred(i, rule))
          window.DoglegPrices.pieces(i, 1, rule).forEach(function (p) {
            if (p.name === name) sum += p.loose ? p.n : p.amount;
          });
        gives = Math.min(gives, round(sum));
      });
      if (!gives) return;
      var need = Math.ceil(round(short / gives));
      rows.push({
        name: one.name,
        n: one.n,
        places: one.places,
        gives: gives,
        need: Math.min(need, one.n),
        enough: need <= one.n,
        spare: one.n > need,
      });
    });
    return rows.sort(function (a, b) {
      return (
        b.enough - a.enough ||
        b.spare - a.spare ||
        a.need - b.need ||
        b.gives * b.n - a.gives * a.n
      );
    });
  }
  // The numbers a scan shows for it, for each size of cluster.
  function signals(name, table) {
    var called = name === "Pressurized Ice" ? "Ice" : name,
      rock = table.rocks.rocks.concat(table.rocks.gems).filter(function (r) {
        return r.name === called;
      })[0];
    if (!rock || !rock.signature) return [];
    var kind = table.rocks.clusters[rock.rarity];
    return (kind ? kind.sizes : [1]).map(function (n) {
      return rock.signature * n;
    });
  }
  function named(place) {
    return place.name + (place.vague ? " (at some of them)" : "");
  }
  // Where each of them is mined, by the share of rocks there.
  function where(name, table) {
    return (table.where[name] || []).map(function (w) {
      var p = table.places[w[0]];
      return { name: named(p), system: p.system, how: p.how, share: w[1] };
    });
  }
  // The places that have the most of the list, so one trip covers it.
  function trips(names, table) {
    var all = {};
    names.forEach(function (name) {
      where(name, table).forEach(function (w) {
        var id = w.name + "|" + w.system,
          one = (all[id] = all[id] || {
            id: id,
            name: w.name,
            system: w.system,
            finds: [],
            sum: 0,
          }),
          same = one.finds.filter(function (f) {
            return f.name === name;
          })[0];
        if (same) {
          if (w.share > same.share) {
            same.share = w.share;
            same.how = w.how;
          }
          return;
        }
        one.finds.push({ name: name, share: w.share, how: w.how });
        one.sum += w.share;
      });
    });
    return Object.keys(all)
      .map(function (id) {
        all[id].finds.sort(function (a, b) {
          return b.share - a.share;
        });
        return all[id];
      })
      .sort(function (a, b) {
        return b.finds.length - a.finds.length || b.sum - a.sum;
      });
  }
  // Where it is sold, the cheapest first and old reports last.
  function shops(name, prices, now) {
    var old = 14 * 86400000;
    return (((prices || {}).shops || {})[name] || [])
      .map(function (o) {
        return {
          name: prices.places[o.place].name,
          system: prices.places[o.place].system,
          price: o.price,
          at: o.at,
          old: now - o.at > old,
        };
      })
      .sort(function (a, b) {
        return a.old - b.old || a.price - b.price;
      });
  }
  var ways = {
    ship: "by ship",
    roc: "with a ROC",
    hand: "by hand",
    pick: "picked up",
  };
  // Each thing on the build list in turn, with what the ones before it left.
  function line(wants, items, stock, names) {
    var from = pool(stock),
      list = [];
    items.forEach(function (i) {
      var want = wants[i.id];
      if (!want) return;
      var ready = 0,
        first = null;
      for (var n = 0; n < want.n; n++) {
        var one = plan(i.recipe, from, want.q, names, false);
        if (one.ok) plan(i.recipe, from, want.q, names, true);
        first = first || one;
        if (!one.ok) break;
        ready++;
      }
      list.push({ item: i, want: want, ready: ready, plan: first });
    });
    return list;
  }

  // The narrow list. `close` takes it down, from the button in the header.
  // What was read without a quality: enter one for all of it, or for parts.
  // `lots` are the parts of one material at one place, and `send` gives back
  // whether it was saved.
  function grades(root, lots, send) {
    var loose = lots[0].loose,
      total = 0,
      rows = [];
    root.textContent = "";
    lots.forEach(function (l) {
      total = round(total + l.amount);
    });
    var known = lots.filter(function (l) {
        return l.hand;
      }),
      rest = lots.filter(function (l) {
        return !l.hand;
      })[0],
      fell = known.some(function (l) {
        return l.fell;
      });
    add(
      root,
      "p",
      "",
      amount(total, loose) +
        " there. " +
        (loose ? "The quality of these was not scanned, so " : "The quality was not read, so ") +
        "enter it here if you know it, for all or for parts. Crafting then uses it."
    );
    if (fell)
      add(
        root,
        "p",
        "bp-problem",
        "There is less now than you entered. What is gone was taken off the lowest quality, so check these."
      );
    var list = add(root, "div", "");
    function line(n, q) {
      var box = add(list, "div", "bp-grade"),
        many = add(box, "input", "bp-few"),
        what = add(box, "span", "", (loose ? "× " : "SCU ") + "of quality "),
        good = add(box, "input", "bp-few");
      many.type = good.type = "text";
      if (loose) many.setAttribute("pattern", "[0-9]*");
      good.setAttribute("pattern", "[0-9]*");
      many.setAttribute("autocomplete", "off");
      good.setAttribute("autocomplete", "off");
      many.setAttribute("aria-label", "Amount " + (rows.length + 1));
      good.setAttribute("aria-label", "Quality " + (rows.length + 1));
      good.placeholder = "1 to 1000";
      many.value = n;
      good.value = q;
      what.className = "";
      rows.push([many, good]);
    }
    known.forEach(function (l) {
      line(String(l.amount), String(l.quality));
    });
    if (rest) line(String(rest.amount), "");
    var bad = add(root, "p", "bp-problem");
    bad.setAttribute("role", "alert");
    function button(text, act) {
      var b = add(root, "button", "", text);
      b.type = "button";
      b.onclick = function () {
        act(b);
      };
    }
    function save(parts, b) {
      b.disabled = true;
      send(
        { op: "grade", name: lots[0].name, place: lots[0].place, id: lots[0].id, list: parts },
        function (ok) {
          b.disabled = false;
          bad.textContent = ok ? "" : "Not saved. The amount there may have changed, so check it and try again.";
        }
      );
    }
    button("Save qualities", function (b) {
      var parts = [],
        sum = 0,
        wrong = "";
      rows.forEach(function (r) {
        var n = r[0].value.trim().replace(/,/g, ""),
          q = r[1].value.trim();
        // A row without a quality stays unknown.
        if (!q || !n || Number(n) === 0) return;
        if (!/^\d{1,4}$/.test(q) || Number(q) < 1 || Number(q) > 1000)
          wrong = "Type a quality from 1 to 1000.";
        else if (!(loose ? /^\d{1,6}$/ : /^\d{0,6}(\.\d{1,6})?$/).test(n))
          wrong = loose ? "Type the amount as a whole number." : "Type the amount in SCU, such as 0.35.";
        else {
          sum = round(sum + Number(n));
          parts.push({ quality: Number(q), amount: Number(n) });
        }
      });
      if (!wrong && !parts.length) wrong = "Type a quality first.";
      if (!wrong && sum > total) wrong = "There is only " + amount(total, loose) + ".";
      bad.textContent = wrong;
      if (!wrong) save(parts, b);
    });
    button("Add another quality", function () {
      line("", "");
      rows[rows.length - 1][0].focus();
    });
    if (known.length)
      button("Clear, not known", function (b) {
        save([], b);
      });
  }
  function build(root, close) {
    var table = null,
      items = null,
      rule = null,
      state = null,
      last = "",
      gone = false,
      view = "today",
      opened = "",
      // The quality picked for what is not on the list yet.
      floors = {},
      sort = { by: "", down: false },
      limit = PAGE;
    root.className = "blueprints";
    var top = add(root, "div", "bp-top"),
      search = add(top, "input", "bp-search"),
      station = add(top, "select"),
      tabs = add(top, "div", "bp-tabs"),
      parts = window.DoglegParts.filters(
        root,
        function () {
          limit = PAGE;
          opened = "";
          draw();
        },
        { kinds: true }
      ),
      note = add(root, "p", "bp-note", "Loading"),
      problem = add(root, "p", "bp-problem"),
      list = add(root, "div", "bp-list"),
      buttons = {};
    search.type = "text";
    search.placeholder = "Item or material";
    search.setAttribute("aria-label", "Search crafting");
    search.setAttribute("autocomplete", "off");
    search.setAttribute("autocorrect", "off");
    problem.setAttribute("role", "alert");
    station.setAttribute("aria-label", "Craft at");
    station.style.display = "none";
    station.onchange = function () {
      send({ op: "at", place: station.value }, station);
    };
    [
      ["today", "Can build"],
      ["short", "Short"],
      ["list", "Build list"],
      ["mine", "Where to mine"],
      ["stock", "Materials"],
    ].forEach(function (t) {
      var b = (buttons[t[0]] = add(tabs, "button", "", t[1]));
      b.type = "button";
      b.onclick = function () {
        view = t[0];
        opened = "";
        limit = PAGE;
        draw();
      };
    });
    search.oninput = function () {
      limit = PAGE;
      opened = "";
      draw();
    };
    function send(body, button) {
      button.disabled = true;
      request("/api/crafting", body, function (code, value) {
        if (gone) return;
        button.disabled = false;
        problem.textContent =
          code === 200 ? "" : "Not saved. Check the connection.";
        if (code === 200) take(value);
      });
    }
    function row(value, name, small, good, id) {
      var on = id && opened === id,
        box = add(list, "div", "bp-row" + (good ? " mine" : "")),
        head = add(box, id ? "button" : "div", "bp-head");
      add(head, "em", "", value);
      add(head, "b", "", name);
      if (small) add(head, "small", "", small);
      if (id) {
        head.type = "button";
        head.setAttribute("aria-expanded", String(on));
        head.onclick = function () {
          opened = on ? "" : id;
          draw();
        };
      }
      return on ? add(box, "div", "bp-detail") : null;
    }
    function lines(box, title, rows) {
      if (!rows.length) return;
      add(box, "h4", "", title);
      rows.forEach(function (r) {
        var one = add(box, "div", "bp-line" + (r[2] ? " mine" : ""));
        add(one, "i", "", r[0]);
        add(one, "span", "", r[1]);
      });
    }
    // How to get a material that is short.
    function sources(box, need, short, floor) {
      var name = need.name,
        loose = need.loose,
        broke =
          floor > STOCK
            ? []
            : breakdown(
                name,
                topped(need.bits, short),
                state.items,
                items,
                rule
              ).slice(0, 4),
        mined = where(name, table).slice(0, 4);
      lines(
        box,
        name + ": at another station",
        elsewhere(name, floor, state).map(function (e) {
          return [amount(e.amount, loose), e.place + (e.box ? ", in " + e.box : "") + quality(e), true];
        })
      );
      lines(
        box,
        name + ": break down",
        broke.map(function (b) {
          return [
            b.need + " of " + b.n,
            b.name + ", gives " + amount(b.gives, loose) + " each",
            b.enough,
          ];
        })
      );
      lines(
        box,
        name + ": mine",
        mined.map(function (w) {
          return [w.share + "%", w.name + ", " + w.system + ", " + ways[w.how]];
        })
      );
    }
    function detail(box, item, made) {
      window.DoglegDetails.draw(box, item, made.stats);
      lines(
        box,
        "Parts",
        made.parts.map(function (p) {
          var f = p.fill;
          return [
            f.ok ? (f.quality == null ? "?" : String(f.quality)) : "short",
            (p.slot ? p.slot + ": " : "") +
              amount(f.need, f.loose) +
              " " +
              f.name +
              (f.ok
                ? kept(f)
                  ? ", " + kept(f).text
                  : ""
                : f.bits.length
                  ? ", you have only " +
                    amount(f.bits[0].left, f.loose) +
                    " of one quality"
                  : " missing") +
              (p.fx ? ". " + does(p, table.stats) : ""),
            f.ok,
          ];
        })
      );
      lines(
        box,
        "With your materials, against one as it is sold",
        made.stats.map(function (s) {
          return [
            reach(s),
            s.name +
              (utmost(s) ? ", " + utmost(s) + " with the best material" : "") +
              (s.all > 1 ? " (from " + s.all + " parts, estimated)" : ""),
            s.known && s.gain > 0,
          ];
        })
      );
      if (!made.stats.length)
        add(box, "p", "", "The game files give no numbers for what quality does to it.");
      else if (gaps(made.parts)) add(box, "p", "", gaps(made.parts));
      if (!made.ok)
        made.parts.forEach(function (p) {
          if (!p.fill.ok) sources(box, p.fill, p.fill.short, p.fill.min);
        });
      if (!state.control) return;
      var want = state.wants[item.id],
        least = add(box, "select", "bp-least"),
        now = want ? want.q : floors[item.id] || 0,
        more = add(
          box,
          "button",
          "",
          want ? "One more on the list" : "Add to build list"
        );
      least.setAttribute("aria-label", "Lowest quality to use");
      (FLOORS.indexOf(now) < 0 ? FLOORS.concat(now) : FLOORS).forEach(
        function (q) {
          var o = add(
            least,
            "option",
            "",
            q ? "Quality " + q + " or better" : "Any quality"
          );
          o.value = String(q);
        }
      );
      least.value = String(now);
      // On the list it changes at once. Before that it waits for the button.
      least.onchange = function () {
        var q = Number(least.value);
        if (want) send({ op: "want", id: item.id, n: want.n, q: q }, least);
        else floors[item.id] = q;
      };
      more.type = "button";
      more.onclick = function () {
        send(
          {
            op: "want",
            id: item.id,
            n: (want ? want.n : 0) + 1,
            q: Number(least.value),
          },
          more
        );
      };
      if (want) {
        var off = add(box, "button", "", "Off the list");
        off.type = "button";
        off.onclick = function () {
          send({ op: "want", id: item.id, n: 0, q: 0 }, off);
        };
      }
      if (made.ok) {
        var done = add(box, "button", "", "I made one");
        done.type = "button";
        done.onclick = function () {
          if (
            window.confirm(
              "Take what one " +
                item.name +
                " uses off your materials, until the next scan?"
            )
          )
            send(
              {
                op: "made",
                id: item.id,
                n: 1,
                uses: used(made),
                place: state.at,
              },
              done
            );
        };
      }
    }
    function grade(made) {
      return made.low == null
        ? "quality not shown"
        : made.low === made.high
          ? "quality " + made.low
          : "quality " + made.low + " to " + made.high;
    }
    // Which station to craft at, once there is more than one to pick from.
    function pickers() {
      station.style.display =
        state && state.stations.length > 1 && view !== "mine" ? "" : "none";
      if (!state) return;
      station.textContent = "";
      state.stations.forEach(function (name) {
        var o = add(station, "option", "", "At " + name);
        o.value = name;
      });
      station.value = state.at;
      station.disabled = !state.control;
    }
    function draw() {
      if (!state || !items || !table || gone) return;
      pickers();
      var words = plain(search.value).split(" ").filter(Boolean),
        lacks = state.short.filter(function (s) {
          return s.have < s.need;
        });
      Object.keys(buttons).forEach(function (k) {
        buttons[k].setAttribute("aria-pressed", String(k === view));
      });
      list.textContent = "";
      search.style.visibility = view === "mine" ? "hidden" : "";
      if (view !== "today" && view !== "short") parts.show([]);
      if (view === "stock") return materials();
      function fits(item) {
        var text =
          item.plain +
          " " +
          plain(
            item.needs
              .map(function (n) {
                return n.name;
              })
              .join(" ")
          );
        return words.every(function (w) {
          return text.indexOf(w) >= 0;
        });
      }
      if (view === "mine") {
        var names = [];
        lost(state.short).forEach(function (s) {
          if (names.indexOf(s.name) < 0) names.push(s.name);
        });
        note.textContent = names.length
          ? "Places with the most of what your build list lacks. The share is how many of the rocks there hold it."
          : lacks.length
            ? "Nothing to mine. What is missing is at another station."
            : "Nothing is missing. Add something to the build list first.";
        trips(names, table)
          .slice(0, 12)
          .forEach(function (t) {
            var box = row(
              t.finds.length + " of " + names.length,
              t.name,
              t.system,
              t.finds.length === names.length,
              t.id
            );
            if (box)
              lines(
                box,
                "What is there",
                t.finds.map(function (f) {
                  var scan = signals(f.name, table);
                  return [
                    f.share + "%",
                    f.name +
                      ", " +
                      ways[f.how] +
                      (scan.length ? ". Scans as " + scan.join(", ") : ""),
                    true,
                  ];
                })
              );
          });
        return;
      }
      if (view === "list") {
        var wanted = line(state.wants, items, here(state), table.stats).filter(
          function (w) {
            return fits(w.item);
          }
        );
        note.textContent = wanted.length
          ? lacks.length
            ? lacks.length +
              (lacks.length === 1 ? " material is" : " materials are") +
              " short for all of it."
            : "You have the materials for all of it."
          : "Nothing on it yet. Open an item and press Add to build list.";
        wanted.forEach(function (w) {
          var box = row(
            w.ready + " of " + w.want.n,
            w.item.name,
            (w.want.q ? "From quality " + w.want.q + " · " : "") +
              (w.plan.ok
                ? grade(w.plan)
                : "short of " + w.plan.missing.join(", ")),
            w.ready === w.want.n,
            w.item.id
          );
          if (box) detail(box, w.item, w.plan);
        });
        lacks.forEach(function (s) {
          var id = "need|" + s.name + "|" + s.q,
            box = row(
              amount(s.need - s.have, s.loose),
              s.name + (s.q ? ", quality " + s.q + " or better" : ""),
              "need " +
                amount(s.need, s.loose) +
                ", have " +
                amount(s.have, s.loose) +
                (s.bits.length
                  ? ". Too little of one quality: " +
                    amount(s.bits[0].left, s.loose)
                  : ""),
              false,
              id
            );
          if (box) sources(box, s, s.need - s.have, s.q);
        });
        return;
      }
      var from = pool(here(state)),
        rows = items
          .filter(function (i) {
            return state.have[i.id] != null && fits(i);
          })
          .map(function (i) {
            return {
              item: i,
              part: window.DoglegParts.of(i),
              plan: plan(i.recipe, from, 0, table.stats, false),
            };
          })
          .filter(function (r) {
            return r.plan.ok === (view === "today");
          });
      function partOf(r) {
        return r.part;
      }
      parts.show(rows.map(partOf));
      rows = rows
          .filter(function (r) {
            return parts.fits(r.part);
          })
          .sort(function (a, b) {
            return (
              a.plan.missing.length - b.plan.missing.length ||
              b.plan.gain - a.plan.gain ||
              (a.item.name < b.item.name ? -1 : 1)
            );
          });
      note.textContent = !state.at
        ? "No materials scanned yet. Scan the Cargo section at a storage terminal, from Items."
        : view === "today"
          ? rows.length +
            " of your blueprints can be built at " +
            state.at +
            ". Each part takes your best material that there is enough of."
          : rows.length +
            " of your blueprints lack a material at " +
            state.at +
            ", the nearest first.";
      function best(r) {
        return r.plan.stats
          .filter(function (s) {
            return s.known && s.gain > 0;
          })
          .sort(function (x, y) {
            return y.gain - x.gain;
          })[0];
      }
      var cols = window.DoglegParts.columns(rows, partOf, {
        size: true,
        most: 3,
        narrow: 1,
      });
      window.DoglegTable.draw(list, {
        label: "Blueprints you can build",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        redraw: draw,
        id: function (r) {
          return r.item.id;
        },
        mark: function (r) {
          return r.plan.ok ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Blueprint",
            text: function (r) {
              return r.item.name;
            },
            by: function (r) {
              return r.item.name;
            },
            sub: function (r) {
              return !r.part
                ? ""
                : cols.length
                  ? r.part.kind
                  : r.part.size + " \u00b7 " + window.DoglegParts.brief(r.part);
            },
          },
        ].concat(cols, [
          // The parts say theirs under the name.
          !cols.length && {
            name: "Kind",
            text: function (r) {
              return r.item.kind;
            },
            by: function (r) {
              return r.item.kind;
            },
          },
          view === "today"
            ? {
                name: "Best gain",
                text: function (r) {
                  var top = best(r);
                  return top
                    ? told(top) + " " + top.name
                    : r.plan.stats.some(function (s) {
                          return !s.known;
                        })
                      ? "quality not known"
                      : "as sold";
                },
                by: function (r) {
                  var top = best(r);
                  return top ? top.gain : null;
                },
                down: true,
                tone: function (r) {
                  return best(r) ? "good" : "dim";
                },
              }
            : {
                name: "Short",
                number: true,
                text: function (r) {
                  return String(r.plan.missing.length);
                },
                by: function (r) {
                  return r.plan.missing.length;
                },
                tone: function () {
                  return "warn";
                },
              },
          view === "today"
            ? {
                name: "Comes out",
                text: function (r) {
                  return grade(r.plan);
                },
                by: function (r) {
                  return r.plan.low;
                },
                down: true,
              }
            : {
                name: "Missing",
                text: function (r) {
                  return r.plan.missing.join(", ");
                },
              },
        ]).filter(Boolean),
        detail: function (box, r) {
          detail(box, r.item, r.plan);
        },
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
    // Every material there is. What has no quality from the scan can get one.
    function materials() {
      var groups = {},
        words = plain(search.value).split(" ").filter(Boolean),
        all = [];
      state.stock.forEach(function (l) {
        var ask = l.hand || l.quality == null,
          key = "stock|" + [l.name, l.place, l.id, ask ? "" : l.quality].join("|");
        if (!groups[key]) all.push((groups[key] = { key: key, ask: ask, lots: [] }));
        groups[key].lots.push(l);
      });
      all = all.filter(function (g) {
        var text = plain(g.lots[0].name + " " + g.lots[0].place + " " + (g.lots[0].box || ""));
        return words.every(function (w) {
          return text.indexOf(w) >= 0;
        });
      });
      all.sort(function (a, b) {
        return (
          (b.ask ? 1 : 0) - (a.ask ? 1 : 0) ||
          (a.lots[0].name < b.lots[0].name ? -1 : a.lots[0].name > b.lots[0].name ? 1 : 0) ||
          b.lots[0].quality - a.lots[0].quality
        );
      });
      note.textContent =
        "What the scan and your Stor-Alls have. The first ones have no quality from the scan yet. For gems, scan the Other section again, or tap one to enter it.";
      all.slice(0, limit).forEach(function (g) {
        var l = g.lots[0],
          sum = 0;
        g.lots.forEach(function (x) {
          sum = round(sum + x.amount);
        });
        var box = row(
          amount(sum, l.loose),
          l.name,
          (g.ask
            ? g.lots
                .map(function (x) {
                  return x.hand
                    ? amount(x.amount, x.loose) + " quality " + x.quality + " by you" + (x.fell ? ", fewer now" : "")
                    : (g.lots.length > 1 ? amount(x.amount, x.loose) + " " : "") + "quality not known";
                })
                .join(", ")
            : "Quality " + l.quality) +
            " · " +
            l.place +
            (l.box ? ", in " + l.box : ""),
          !g.ask || g.lots.every(function (x) {
            return x.hand;
          }),
          g.ask && state.control ? g.key : ""
        );
        if (box)
          grades(box, g.lots, function (body, done) {
            request("/api/crafting", body, function (code, value) {
              if (gone) return;
              done(code === 200);
              if (code === 200) take(value, true);
            });
          });
      });
      if (all.length > limit) {
        var more = add(list, "button", "bp-more", "Show more");
        more.type = "button";
        more.onclick = function () {
          limit += PAGE;
          draw();
        };
      }
    }
    function take(value, saved) {
      if (gone || !value || value.mark === last) return;
      var at = document.activeElement;
      // Something new must not take away the field someone is typing in.
      if (!saved && state && at && at.tagName === "INPUT" && list.contains(at)) return;
      last = value.mark;
      state = value;
      draw();
    }
    // The two tables change only with a new build of Dogleg.
    function load() {
      if (!table)
        request("/api/crafting/table", null, function (code, value) {
          if (gone || code !== 200) return;
          table = value;
          load();
        });
      else if (!items)
        request("/api/blueprints/table", null, function (code, value) {
          if (gone || code !== 200) return;
          items = join(table, value);
          rule = value.dismantle;
          draw();
        });
    }
    function poll() {
      if (document.hidden) return;
      if (!items) load();
      request("/api/crafting?seen=" + last, null, function (code, value) {
        if (code === 200) take(value);
        else if (!state && !gone)
          note.textContent = "The list did not load. Trying again.";
      });
    }
    window.DoglegParts.load(function () {
      if (state && items && !gone) draw();
    });
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      clearInterval(timer);
      root.textContent = "";
    };
  }
  window.DoglegCrafting = {
    build: build,
    grades: grades,
    join: join,
    pool: pool,
    here: here,
    kept: kept,
    elsewhere: elsewhere,
    lost: lost,
    topped: topped,
    plan: plan,
    times: times,
    used: used,
    told: told,
    reach: reach,
    utmost: utmost,
    does: does,
    gaps: gaps,
    amount: amount,
    breakdown: breakdown,
    signals: signals,
    where: where,
    trips: trips,
    shops: shops,
    line: line,
    ways: ways,
  };
})();

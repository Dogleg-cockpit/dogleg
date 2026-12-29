// Contracts that take goods the player owns already, and how far along each of
// Wikelo's trades is. The sums are shared by the laptop's Hand-ins page, and
// `build` is the narrow list on iOS 9. Uses the look of blueprints.css. Sends
// no game commands.
(function () {
  "use strict";
  var PAGE = 30,
    MANY = 50,
    // Hangar vehicles are not in any storage the terminal shows.
    VEHICLES = ["Argo ATLS"];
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
  function round(n) {
    return Math.round(n * 1e6) / 1e6;
  }
  function group(n) {
    return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  }
  // "12.5 SCU", or "8×" for things that are counted.
  function amount(n, scu) {
    var halves = String(Math.round(n * 100) / 100).split(".");
    return (
      group(halves[0]) +
      (halves[1] ? "." + halves[1] : "") +
      (scu ? " SCU" : "×")
    );
  }
  function say(need) {
    if (need.ways)
      return (
        "either " +
        need.ways
          .map(function (way) {
            return way.map(say).join(" with ");
          })
          .join(" or ")
      );
    return amount(need.n, !!need.unit) + " " + need.name;
  }
  // A title without the marks a language pack puts behind it.
  function clean(title) {
    return title.replace(/\s*\[[^\]]*\]/g, "").trim();
  }
  // Everything a need names, for the search.
  function named(need) {
    if (need.ways)
      return need.ways
        .map(function (way) {
          return way.map(named).join(" ");
        })
        .join(" ");
    return need.name + " " + (need.any || []).join(" ");
  }
  function given(g) {
    return g.oneOf
      ? "one of: " +
          g.oneOf
            .map(function (set) {
              return set.map(given).join(" and ");
            })
            .join(", ")
      : (g.n > 1 ? group(g.n) + "× " : "") + g.name;
  }
  // The rewards as one flat list, with every choice.
  function gifts(contract) {
    var all = [];
    (contract.gives || []).forEach(function (g) {
      if (!g.oneOf) all.push(g);
      else
        g.oneOf.forEach(function (set) {
          all = all.concat(set);
        });
    });
    return all;
  }
  function prepare(table) {
    return table.contracts.map(function (c) {
      var all = gifts(c),
        ship = all.filter(function (g) {
          return g.ship;
        })[0],
        lead = ship || all[0],
        out = {};
      for (var key in c) out[key] = c[key];
      out.id = c.ids[0];
      out.org = c.org || "Event";
      out.ship = !!ship;
      out.reward = lead ? given(lead) : "Reward not in the game files";
      out.plain = plain(
        [
          c.title,
          c.org,
          c.wants.map(named).join(" "),
          all
            .map(function (g) {
              return g.name;
            })
            .join(" "),
          c.where.spots.join(" "),
          c.where.systems.join(" "),
          (c.from.areas || []).concat(c.from.systems).join(" "),
        ].join(" ")
      );
      return out;
    });
  }
  function fits(contract, search) {
    return plain(search)
      .split(" ")
      .every(function (word) {
        return contract.plain.indexOf(word) >= 0;
      });
  }
  // What can be loaded at a place. Things left in a ship go where it goes. An
  // empty place is all of them together.
  function pool(stock, place) {
    return stock
      .filter(function (lot) {
        return !place || lot.ship || lot.place === place;
      })
      .map(function (lot) {
        return { lot: lot, left: lot.n };
      });
  }
  function serves(need, lot) {
    return (
      !!need.unit === lot.scu &&
      (need.any ? need.any.indexOf(lot.name) >= 0 : need.name === lot.name)
    );
  }
  function one(need, from) {
    var open = need.n,
      uses = [];
    from.forEach(function (p) {
      if (open <= 0 || p.left <= 0 || !serves(need, p.lot)) return;
      var n = Math.min(open, p.left);
      p.left = round(p.left - n);
      open = round(open - n);
      uses.push({ lot: p.lot, n: n });
    });
    return {
      name: need.name,
      any: need.any || null,
      need: need.n,
      scu: !!need.unit,
      have: round(need.n - open),
      short: open,
      ok: open <= 0,
      vehicle: VEHICLES.indexOf(need.name) >= 0,
      uses: uses,
    };
  }
  function share(rows) {
    var sum = 0;
    rows.forEach(function (r) {
      sum += r.have / r.need;
    });
    return rows.length ? sum / rows.length : 0;
  }
  function copy(from) {
    return from.map(function (p) {
      return { lot: p.lot, left: p.left };
    });
  }
  // One hand-in out of `from`, which loses what it takes. What asks for one
  // thing by name goes before what takes one of many, so neither gets the
  // other's goods.
  function fill(contract, from) {
    var rows = [],
      order = contract.wants
        .map(function (need, at) {
          return {
            need: need,
            at: at,
            by: need.ways ? 1e6 : need.any ? need.any.length : 0,
          };
        })
        .sort(function (a, b) {
          return a.by - b.by || a.at - b.at;
        });
    order.forEach(function (o) {
      if (!o.need.ways) {
        rows[o.at] = [one(o.need, from)];
        return;
      }
      var best = null;
      o.need.ways.forEach(function (way) {
        var trial = copy(from),
          got = way.map(function (need) {
            return one(need, trial);
          }),
          part = share(got);
        if (!best || part > best.part)
          best = { part: part, rows: got, trial: trial };
      });
      best.trial.forEach(function (p, n) {
        from[n].left = p.left;
      });
      best.rows[0].instead = say(o.need);
      rows[o.at] = best.rows;
    });
    rows = Array.prototype.concat.apply([], rows);
    return {
      rows: rows,
      part: share(rows),
      ok: rows.every(function (r) {
        return r.ok;
      }),
    };
  }
  function places(stock) {
    var all = [];
    stock.forEach(function (lot) {
      if (lot.place && !lot.ship && all.indexOf(lot.place) < 0)
        all.push(lot.place);
    });
    return all;
  }
  function there(contract, place) {
    return !!place && contract.where.spots.indexOf(place) >= 0;
  }
  // Whether one trip does it: `ready` from one station, `spread` when the
  // goods are at several, `part` when some are missing, `none`.
  function judge(contract, stock) {
    var all = fill(contract, pool(stock, "")),
      out = { state: "none", at: "", times: 0, plan: all, there: false };
    if (!all.part) return out;
    out.state = all.ok ? "spread" : "part";
    if (!all.ok) return out;
    var spots = places(stock);
    (spots.length ? spots : [""]).forEach(function (place) {
      var from = pool(stock, place),
        first = null,
        n = 0;
      while (n < MANY) {
        var next = fill(contract, from);
        if (!next.ok) break;
        first = first || next;
        n++;
      }
      var near = there(contract, place);
      // The destination itself beats a station with more.
      if (!n || (near === out.there ? n <= out.times : out.there)) return;
      out = { state: "ready", at: place, times: n, plan: first, there: near };
    });
    return out;
  }
  function where(contract) {
    var w = contract.where,
      spots = w.spots.join(" or ");
    return spots
      ? spots.charAt(0).toUpperCase() + spots.slice(1)
      : w.near
        ? "Near where you accept it" +
          (w.systems.length ? " (" + w.systems.join(", ") + ")" : "")
        : w.systems.length
          ? "Somewhere in " + w.systems.join(" or ")
          : "Named when you accept it";
  }
  // Where the goods are, one line for each lot used.
  function kept(use) {
    var lot = use.lot;
    return (
      (lot.ship
        ? "in your " + lot.ship + (lot.place ? " near " + lot.place : "")
        : "at " + (lot.place || "an unnamed place")) +
      (lot.box ? ", in " + lot.box : "") +
      (lot.doubt ? " (may have changed)" : "")
    );
  }
  // What the contract paid the last time. Titles hold words the game fills in,
  // and several contracts can share one, so it is only a guide.
  function paid(contract, list) {
    var best = null,
      words = contract.title.split("…").map(function (part) {
        return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      }),
      like = new RegExp("^" + words.join(".+") + "$", "i");
    for (var title in list)
      if (like.test(title) && (!best || list[title].at > best.at))
        best = list[title];
    return best;
  }
  // What the same goods sell for, when every one of them has a price.
  function worth(plan, prices) {
    var goods = {},
      sum = 0;
    ((prices || {}).goods || []).forEach(function (g) {
      goods[g.name] = g;
    });
    for (var i = 0; i < plan.rows.length; i++) {
      var r = plan.rows[i],
        offers = r.scu && goods[r.name] ? goods[r.name].offers || [] : [],
        best = offers.reduce(function (most, o) {
          return Math.max(most, o.price);
        }, 0);
      if (!best) return null;
      sum += best * r.need;
    }
    return Math.round(sum);
  }
  // Every thing a trade asks for, by name. A choice counts as its first way.
  function asks(contract) {
    var all = {};
    contract.wants.forEach(function (need) {
      (need.ways ? need.ways[0] : [need]).forEach(function (n) {
        all[n.name] = {
          name: n.name,
          any: n.any,
          unit: n.unit,
          n: ((all[n.name] || {}).n || 0) + n.n,
        };
      });
    });
    return all;
  }
  // All the goals together: the same goods cannot go to two of them.
  function total(goals, stock) {
    var sum = {};
    goals.forEach(function (c) {
      var all = asks(c);
      for (var name in all) {
        var row = (sum[name] = sum[name] || {
          name: name,
          n: 0,
          any: all[name].any,
          unit: all[name].unit,
          by: [],
        });
        row.n += all[name].n;
        row.by.push(c);
      }
    });
    var from = pool(stock, "");
    return Object.keys(sum)
      .map(function (name) {
        var row = one(sum[name], from);
        row.by = sum[name].by;
        return row;
      })
      .sort(function (a, b) {
        return a.ok - b.ok || (a.name < b.name ? -1 : 1);
      });
  }
  // The other contracts that want the same thing.
  function rivals(contract, name, others) {
    return others.filter(function (c) {
      return c.id !== contract.id && asks(c)[name];
    });
  }
  // The trades that give a thing, such as a Wikelo Favor.
  function sources(name, trades) {
    return trades.filter(function (c) {
      return gifts(c).some(function (g) {
        return g.name === name;
      });
    });
  }
  // The last time a storage was read.
  function counted(stock) {
    return stock.reduce(function (at, lot) {
      return !lot.ship && !lot.box && lot.at && (!at || lot.at > at)
        ? lot.at
        : at;
    }, 0);
  }
  // What is short, the first few by name.
  // Every way to get it: a trade with Wikelo, crafting, or a trip. "best" puts
  // the ones first that are sure to work.
  function ways(name, table, state) {
    var known = table.sources,
      all = [];
    sources(
      name,
      table.contracts.filter(function (c) {
        return c.wikelo;
      })
    ).forEach(function (c) {
      all.push({
        id: "trade",
        how: "Trade",
        name: c.title,
        where: "Wikelo takes " + c.wants.map(say).join(" and ") + " for it",
        wants: c.wants,
      });
    });
    if (state.crafts[name])
      all.push({
        id: "craft",
        how: "Crafting",
        name: "You have the blueprint",
        where: "The Crafting page has the parts",
      });
    (known.items[name] || []).forEach(function (s) {
      var trip = known.trips.filter(function (t) {
        return t.id === s.trip;
      })[0];
      all.push(
        trip || {
          id: s.how,
          how: s.how,
          name: "",
          where: s.where,
          from: s.from,
        }
      );
    });
    if (state.crafts[name] === false)
      all.push({
        id: "blueprint",
        how: "Crafting",
        name: "You need the blueprint first",
        where: "The Blueprints page has the missions that give it",
      });
    if (!all.length)
      all.push({
        id: "none",
        how: "Unknown",
        name: "No reliable source is known",
        where: "",
      });
    return all;
  }
  // "Hand mining: Caves under the orbital lasers. Aberdeen and Daymar"
  function way(w) {
    return w.how + ": " + [w.name, w.where].filter(Boolean).join(". ").trim();
  }
  // Those that the player's rank gets come first, then the ones to work for.
  function open(jobs, state) {
    return (jobs || [])
      .filter(function (j) {
        return !state.closed[j.id];
      })
      .concat(
        (jobs || []).filter(function (j) {
          return state.closed[j.id];
        })
      );
  }
  function job(j) {
    return (
      j.title +
      " (" +
      j.org +
      (j.systems.length ? ", " + j.systems.join(", ") : "") +
      (j.rank ? ", needs " + j.rank : "") +
      ")"
    );
  }
  // Where to go for what is missing. The trips that help the most goals come
  // first. A favor counts for the trips that bring what Wikelo takes for it.
  function trips(lines, table, state) {
    var all = [],
      later = { blueprint: 1, none: 1 };
    function put(w, item, goals) {
      var key = table.sources.trips.indexOf(w) >= 0 ? w.id : way(w),
        t = all.filter(function (x) {
          return x.key === key;
        })[0];
      if (!t) all.push((t = { key: key, way: w, items: [], goals: [] }));
      if (t.items.indexOf(item) < 0) t.items.push(item);
      goals.forEach(function (g) {
        if (t.goals.indexOf(g) < 0) t.goals.push(g);
      });
    }
    lines.forEach(function (line) {
      if (line.ok) return;
      var what = amount(line.short, line.scu) + " " + line.name;
      ways(line.name, table, state).forEach(function (w) {
        if (w.id !== "trade") return put(w, what, line.by);
        w.wants.forEach(function (need) {
          ways(need.name, table, state).forEach(function (x) {
            if (x.id !== "trade" && !later[x.id])
              put(
                x,
                amount(need.n, need.scu) +
                  " " +
                  need.name +
                  " for each " +
                  line.name,
                line.by
              );
          });
        });
      });
    });
    return all.sort(function (a, b) {
      return (
        (later[a.way.id] || 0) - (later[b.way.id] || 0) ||
        b.goals.length - a.goals.length ||
        b.items.length - a.items.length
      );
    });
  }
  // What one trade still misses, in the shape that trips takes.
  function lacks(plan, contract) {
    return plan.rows.map(function (r) {
      return {
        name: r.name,
        ok: r.ok,
        short: r.short,
        scu: r.scu,
        by: [contract],
      };
    });
  }
  function missing(plan, most) {
    var all = plan.rows
        .filter(function (r) {
          return !r.ok;
        })
        .map(function (r) {
          return amount(r.short, r.scu) + " " + r.name;
        }),
      more = all.length - (most || all.length);
    return (
      all.slice(0, most || all.length).join(", ") +
      (more > 0 ? " and " + more + " more" : "")
    );
  }
  // What a mission asks for, one for each company: its own and a guild.
  function limits(contract) {
    var own =
      !contract.wikelo && (contract.least || contract.below)
        ? [
            {
              who: contract.org,
              rank: contract.rank,
              least: contract.least,
              top: contract.top,
              below: contract.below,
            },
          ]
        : [];
    return own.concat(contract.guild || []);
  }
  // Whether the player's ranks fit: "yes", "past" when they are too high for
  // it, and "above" when they are too low.
  function offered(contract, state) {
    return limits(contract).reduce(function (so, l) {
      var known = state.ranks[l.who],
        points = known ? known.points : 0;
      return so !== "yes"
        ? so
        : l.below && points >= l.below
          ? "past"
          : l.least && points < l.least
            ? "above"
            : "yes";
    }, "yes");
  }
  // How far off the rank is, for one that is too low: "You have about 110 of
  // the 340 reputation it takes with Wikelo Emporium".
  function gap(contract, state) {
    var l = limits(contract).filter(function (l) {
      var known = state.ranks[l.who];
      return l.least && (known ? known.points : 0) < l.least;
    })[0];
    return l
      ? "You have about " +
          group((state.ranks[l.who] || { points: 0 }).points) +
          " of the " +
          group(l.least) +
          " reputation it takes with " +
          l.who
      : "";
  }
  // The reputation that is still short, as one more missing thing.
  function owed(contract, state) {
    var most = 0;
    limits(contract).forEach(function (l) {
      var known = state.ranks[l.who];
      most = Math.max(most, (l.least || 0) - (known ? known.points : 0));
    });
    return most > 0 ? "about " + group(most) + " reputation" : "";
  }
  // "Jr. Contractor only", with the guild's after it.
  function needs(contract) {
    return limits(contract)
      .map(function (l) {
        var from = l.rank || "Applicant";
        return (
          (!l.below
            ? from + " or higher"
            : from === l.top
              ? from + " only"
              : from + " to " + l.top) +
          (l.who === contract.org ? "" : " with " + l.who)
        );
      })
      .join(", ");
  }
  // The rank that a number of points stands for.
  function standing(ladder) {
    var at = ladder.steps[0];
    ladder.steps.forEach(function (r) {
      if (ladder.points >= r[1]) at = r;
    });
    return { name: at[0], least: at[1] };
  }
  // The companies that fit a search. The ones the player has worked for come
  // first, then those with the most missions.
  function companies(ladders, search) {
    return ladders
      .filter(function (l) {
        return plain(search)
          .split(" ")
          .every(function (word) {
            return plain(l.who).indexOf(word) >= 0;
          });
      })
      .sort(function (a, b) {
        return (
          !!b.known - !!a.known || b.all - a.all || (a.who < b.who ? -1 : 1)
        );
      });
  }
  // What the ranks decide on the pages: "Hand-ins and Blueprints".
  function pages(ladder) {
    return (ladder.pages || []).join(" and ") || "Runs and plans only";
  }
  // Where the player has to be to be offered a mission.
  function pickup(from) {
    var systems = from.systems.join(" or ");
    if (from.areas)
      return (
        "Around " +
        from.areas.join(" or ").replace("Around parts", "Parts") +
        " (" +
        systems +
        ")"
      ).replace("Around parts of Pyro (Pyro)", "Parts of Pyro");
    if (from.board)
      return (
        from.board +
        " in a settlement on Nyx I" +
        (from.wide ? ", maybe also at Levski" : "")
      );
    return systems ? "Anywhere in " + systems : "Not in the game files";
  }
  function known(from) {
    return !!(from.areas || from.board || from.systems.length);
  }
  // Whether it can be offered in a system. One that names none could be.
  function near(contract, system) {
    var all = contract.from.systems;
    return !system || !all.length || all.indexOf(system) >= 0;
  }
  // The mission that has to be done first, while the log does not have it done.
  function before(contract, table, state) {
    var first = contract.first && table.firsts[contract.first];
    return first && state.opened.indexOf(contract.first) < 0 ? first : null;
  }
  // Where the rank comes from, in words.
  function basis(mine) {
    return mine.set
      ? "Set by you " +
          window.DoglegInventory.when(mine.set) +
          ". Contracts since then count on"
      : mine.known
        ? "From your logs, about " + group(mine.points) + " reputation"
        : "Not started. The REP page leaves it out until you work for them";
  }
  var states = {
    ready: "Ready",
    spread: "At several stations",
    part: "Some missing",
    none: "Nothing yet",
  };
  var weight = { ready: 3, spread: 2, part: 1, none: 0 };
  // What the mission can give of the blueprints, and how many are missing.
  function prints(contract, state) {
    var gives = contract.prints == null ? null : state.prints[contract.prints];
    return {
      gives: gives || null,
      lacks: gives
        ? gives.items.filter(function (i) {
            return !i.have;
          }).length
        : 0,
    };
  }
  // The most reputation with one faction, or with the one named.
  function rep(contract, who) {
    return (contract.rep || []).reduce(function (most, r) {
      return !who || r.who === who ? Math.max(most, r.n) : most;
    }, 0);
  }
  function told(contract) {
    return (contract.rep || [])
      .map(function (r) {
        return "+" + group(r.n) + " " + r.who;
      })
      .join(", ");
  }
  function lacking(n) {
    return n + (n === 1 ? " missing blueprint" : " missing blueprints");
  }
  // What it pays, as worked out from the game files: "93,500 aUEC".
  function pay(contract) {
    var p = contract.pay;
    if (!p) return "";
    return (p[0] === p[1] ? "" : group(p[0]) + " to ") + group(p[1]) + " aUEC";
  }
  // The easiest first: already at the destination, then ready, then closest.
  function easiest(a, b) {
    return (
      weight[b.judged.state] - weight[a.judged.state] ||
      b.judged.there - a.judged.there ||
      b.judged.plan.part - a.judged.plan.part ||
      (b.contract.pay || [0, 0])[1] - (a.contract.pay || [0, 0])[1] ||
      (a.contract.title < b.contract.title ? -1 : 1)
    );
  }

  // The narrow list. `close` takes it down, from the button in the header.
  function build(root, close) {
    var contracts = null,
      table = null,
      state = null,
      board = null,
      rows = [],
      last = "",
      gone = false,
      view = "easy",
      opened = "",
      sort = { by: "", down: false },
      limit = PAGE,
      shown = { easy: "ready", wikelo: "all", ranks: "" };
    root.className = "blueprints";
    var top = add(root, "div", "bp-top bp-sorted"),
      search = add(top, "input", "bp-search"),
      order = add(top, "select"),
      show = add(top, "select"),
      tabs = add(top, "div", "bp-tabs"),
      note = add(root, "p", "bp-note", "Loading"),
      problem = add(root, "p", "bp-problem"),
      list = add(root, "div", "bp-list"),
      buttons = {},
      choices = {
        easy: [
          ["ready", "Ready now"],
          ["spread", "At several stations"],
          ["part", "Some missing"],
          ["event", "Event missions"],
          ["all", "All missions"],
          ["other", "Not at my rank"],
        ],
        wikelo: [
          ["all", "All trades"],
          ["goals", "My goals"],
          ["ready", "Ready now"],
          ["ships", "Ships"],
        ],
        ranks: [],
      };
    search.type = "text";
    search.placeholder = "Mission, item or reward";
    search.setAttribute("aria-label", "Search hand-ins");
    search.setAttribute("autocomplete", "off");
    search.setAttribute("autocorrect", "off");
    problem.setAttribute("role", "alert");
    show.setAttribute("aria-label", "Show");
    order.setAttribute("aria-label", "Order");
    [
      ["", "Easiest first"],
      ["prints", "Missing blueprints"],
      ["rep", "Most reputation"],
      ["pay", "Best pay"],
    ].forEach(function (o) {
      add(order, "option", "", o[1]).value = o[0];
    });
    order.onchange = reset;
    [
      ["easy", "Easy missions"],
      ["wikelo", "Wikelo"],
      ["ranks", "My ranks"],
    ].forEach(function (t) {
      var b = (buttons[t[0]] = add(tabs, "button", "", t[1]));
      b.type = "button";
      b.onclick = function () {
        view = t[0];
        search.value = "";
        choose();
        reset();
        poll();
      };
    });
    function choose() {
      show.textContent = "";
      choices[view].forEach(function (c) {
        add(show, "option", "", c[1]).value = c[0];
      });
      show.value = shown[view];
      [order, show].forEach(function (x) {
        x.style.display = view === "ranks" ? "none" : "";
      });
      search.placeholder =
        view === "ranks" ? "Company or contact" : "Mission, item or reward";
    }
    function reset() {
      opened = "";
      limit = PAGE;
      draw();
    }
    show.onchange = function () {
      shown[view] = show.value;
      reset();
    };
    search.oninput = reset;
    choose();
    function goal(id) {
      return state.goals.indexOf(id) >= 0;
    }
    function lines(box, title, all) {
      if (!all.length) return;
      add(box, "h4", "", title);
      all.forEach(function (r) {
        var line = add(box, "div", "bp-line" + (r[2] ? " mine" : ""));
        add(line, "i", "", r[0]);
        add(line, "span", "", r[1]);
      });
    }
    function detail(box, r) {
      var c = r.contract,
        goals = contracts.filter(function (o) {
          return goal(o.id);
        }),
        rest = [],
        last = paid(c, state.paid);
      lines(
        box,
        "Hand in",
        r.judged.plan.rows.map(function (n) {
          var also = c.wikelo ? rivals(c, n.name, goals) : [];
          return [
            amount(n.have, n.scu).replace(/ SCU|×/, "") +
              "/" +
              amount(n.need, n.scu).replace("×", ""),
            n.name +
              (n.vehicle ? ". Dogleg cannot count vehicles" : "") +
              n.uses
                .map(function (u) {
                  return (
                    ". " +
                    amount(u.n, n.scu) +
                    (n.any ? " " + u.lot.name : "") +
                    " " +
                    kept(u)
                  );
                })
                .join("") +
              (n.instead ? ". You choose: " + n.instead : "") +
              (also.length
                ? ". Also needed for your goal " +
                  also
                    .map(function (o) {
                      return o.reward;
                    })
                    .join(", ")
                : ""),
            n.ok,
          ];
        })
      );
      if (c.wikelo)
        lines(
          box,
          "Where to get what is missing",
          trips(lacks(r.judged.plan, c), table, state).map(function (t) {
            return [t.way.how, spell(t.way) + ". For " + t.items.join(", ")];
          })
        );
      if (!c.wikelo) rest.push(["Offered", pickup(c.from)]);
      var first = before(c, table, state);
      if (first)
        rest.push([
          "First",
          'Do "' +
            clean(first.title) +
            '" once. ' +
            (known(first.from) ? pickup(first.from) + ". " : "") +
            "Your logs do not have it done",
        ]);
      rest.push(["To", where(c)]);
      if (needs(c))
        rest.push([
          "Rank",
          [needs(c), gap(c, state)].filter(Boolean).join(". "),
        ]);
      (c.gives || []).forEach(function (g) {
        rest.push(["Get", given(g)]);
      });
      if (c.paid)
        rest.push([
          "Pays",
          (pay(c)
            ? pay(c) + ", worked out from the game files"
            : "aUEC, shown in the mobiGlas") +
            (last
              ? ". A mission with this title paid you " +
                group(last.paid) +
                " the last time"
              : ""),
        ]);
      rest.push(["Rep", told(c) || "Not given in the game files"]);
      lines(box, "Mission", rest);
      if (r.gives) {
        if (c.chance)
          add(box, "p", "", "Gives a blueprint " + c.chance + "% of the time.");
        window.DoglegBlueprints.mission(
          add(box, "div", ""),
          r.gives,
          "hand " + c.id,
          true
        );
      }
      if (c.wikelo && state.control) {
        var on = goal(c.id),
          b = add(box, "button", "", on ? "Remove goal" : "Make it a goal");
        b.type = "button";
        b.onclick = function () {
          b.disabled = true;
          request("/api/handins", { goal: c.id, on: !on }, function (code, v) {
            if (gone) return;
            b.disabled = false;
            problem.textContent =
              code === 200 ? "" : "Not saved. Check the connection.";
            if (code === 200) take(v);
          });
        };
      }
    }
    function spell(w) {
      return [
        w.name,
        w.where,
        open(w.jobs, state)
          .slice(0, 3)
          .map(function (j) {
            return (
              j.n +
              "× " +
              job(j) +
              (state.closed[j.id] ? ", not at your rank" : "")
            );
          })
          .join("; "),
        w.tip,
        w.from ? "From " + w.from : "",
      ]
        .filter(Boolean)
        .join(". ")
        .replace(/\.\. /g, ". ");
    }
    // The trips that help the most goals, on top of the goals.
    function first() {
      var goals = contracts.filter(function (c) {
          return goal(c.id);
        }),
        all = trips(total(goals, state.stock), table, state).slice(0, 5);
      if (!all.length) return;
      var box = add(list, "div", "bp-row"),
        inner = add(box, "div", "bp-detail");
      lines(
        inner,
        "Go here first",
        all.map(function (t) {
          return [
            t.goals.length + (t.goals.length === 1 ? " goal" : " goals"),
            t.way.how + ": " + spell(t.way) + ". For " + t.items.join(", "),
          ];
        })
      );
    }
    // One picker for each company.
    function ranks() {
      note.textContent =
        "Missions on every page follow these ranks. The REP page in the mobiGlas has your real ones, but only for those you have worked for.";
      if (!board) {
        list.textContent = "";
        return;
      }
      // An open picker would close when the list is drawn again.
      if (document.activeElement && document.activeElement.tagName === "SELECT")
        return;
      list.textContent = "";
      var rest = false;
      companies(board.ladders, search.value).forEach(function (c) {
        if (!c.known && !rest) {
          rest = true;
          add(
            list,
            "h4",
            "bp-note",
            "Not started, as far as your logs go. The REP page leaves these out until you work for them."
          );
        }
        var row = add(list, "div", "bp-row bp-rank"),
          pick = add(row, "select"),
          mine = standing(c);
        add(row, "b", "", c.who);
        add(
          row,
          "small",
          "",
          (c.known ? basis(c) + ". " : "") +
            c.open +
            " of " +
            c.all +
            " missions that go by rank are offered" +
            (c.pages && c.pages.length ? ". Listed under " + pages(c) : "")
        );
        pick.setAttribute("aria-label", "Rank with " + c.who);
        if (c.set)
          add(pick, "option", "", "Go by my logs again").value = "none";
        c.steps.forEach(function (r) {
          add(pick, "option", "", r[0]).value = r[1];
        });
        pick.value = mine.least;
        pick.disabled = !board.control;
        pick.onchange = function () {
          pick.disabled = true;
          pick.blur();
          request(
            "/api/ranks",
            {
              who: c.who,
              least: pick.value === "none" ? null : Number(pick.value),
            },
            function (code, v) {
              if (gone) return;
              problem.textContent =
                code === 200 ? "" : "Not saved. Check the connection.";
              if (code === 200) board = v;
              draw();
              if (code === 200) poll();
            }
          );
        };
      });
    }
    function draw() {
      for (var name in buttons)
        buttons[name].setAttribute("aria-pressed", String(name === view));
      if (!contracts || !state) return;
      if (view === "ranks") return ranks();
      var pick = shown[view],
        wikelo = view === "wikelo",
        some = rows.filter(function (r) {
          var c = r.contract;
          return (
            !!c.wikelo === wikelo &&
            fits(c, search.value) &&
            (order.value !== "prints" || r.lacks) &&
            (wikelo
              ? pick === "all" ||
                (pick === "goals" && goal(c.id)) ||
                (pick === "ships" && c.ship) ||
                (pick === "ready" &&
                  weight[r.judged.state] >= weight.spread &&
                  offered(c, state) === "yes")
              : pick === "event"
                ? !!c.event
                : !c.event &&
                  (offered(c, state) === "yes") === (pick !== "other") &&
                  (pick === "all" ||
                    pick === "other" ||
                    r.judged.state === pick))
          );
        });
      if (order.value)
        some.sort(function (a, b) {
          var more = b.lacks - a.lacks,
            higher = rep(b.contract) - rep(a.contract);
          if (order.value === "pay")
            return (
              (b.contract.pay || [0, 0])[1] - (a.contract.pay || [0, 0])[1] ||
              higher
            );
          return order.value === "prints" ? more || higher : higher || more;
        });
      else if (wikelo)
        some.sort(function (a, b) {
          return (
            goal(b.contract.id) - goal(a.contract.id) ||
            b.judged.plan.part - a.judged.plan.part
          );
        });
      var at = counted(state.stock);
      note.textContent = !state.stock.length
        ? "Nothing counted yet. Open Items, then Scan, at a storage terminal."
        : (wikelo
            ? some.length +
              " trades. Each is counted on its own, so the same goods can count for several."
            : some.length +
              (pick === "event"
                ? " missions, only while their event runs."
                : pick === "other"
                  ? " missions that your ranks do not get. My ranks has them."
                  : " missions at your rank. Check the mobiGlas for which are offered now.")) +
          (at ? " Storage read " + window.DoglegInventory.when(at) + "." : "");
      list.textContent = "";
      if (wikelo && pick === "goals") first();
      // Large orders seldom have everything ready.
      var short =
        !wikelo && pick === "ready"
          ? rows.filter(function (r) {
              return (
                !r.contract.wikelo &&
                !r.contract.event &&
                r.judged.state === "part" &&
                offered(r.contract, state) === "yes" &&
                fits(r.contract, search.value)
              );
            }).length
          : 0;
      if (short) {
        var other = add(
          list,
          "button",
          "bp-more",
          short + (short === 1 ? " more has" : " more have") + " some missing"
        );
        other.type = "button";
        other.onclick = function () {
          shown.easy = show.value = "part";
          reset();
        };
      }
      function status(r) {
        var j = r.judged;
        return wikelo || j.state === "part"
          ? Math.floor(j.plan.part * 100) + "%"
          : j.state === "ready"
            ? j.there
              ? "Goods are there"
              : j.at
                ? "Goods at " + j.at
                : "In your ship"
            : states[j.state];
      }
      window.DoglegTable.draw(list, {
        label: wikelo ? "Wikelo trades" : "Hand-in missions",
        sort: sort,
        rows: some,
        limit: limit,
        opened: opened,
        redraw: draw,
        id: function (r) {
          return r.contract.id;
        },
        mark: function (r) {
          return weight[r.judged.state] >= weight.spread ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: wikelo ? "Reward" : "Mission",
            text: function (r) {
              var c = r.contract;
              return wikelo
                ? (goal(c.id) ? "\u2605 " : "") + c.reward
                : c.title;
            },
            sub: function (r) {
              var c = r.contract;
              return wikelo
                ? c.title +
                    (offered(c, state) === "yes" ? "" : ". Needs " + needs(c))
                : [
                    pick === "other" ? "Needs " + needs(c) : "",
                    before(c, table, state)
                      ? "First: " + clean(before(c, table, state).title)
                      : "",
                    r.lacks ? lacking(r.lacks) : "",
                    c.rep ? "Reputation " + told(c) : "",
                  ]
                    .filter(Boolean)
                    .join(". ");
            },
            by: function (r) {
              return wikelo ? r.contract.reward : r.contract.title;
            },
          },
          {
            name: "You have",
            text: status,
            by: function (r) {
              return r.judged.plan.part;
            },
            down: true,
            tone: function (r) {
              return weight[r.judged.state] >= weight.spread ? "good" : "";
            },
          },
          wikelo
            ? {
                name: "Missing",
                text: function (r) {
                  return [
                    r.judged.plan.ok ? "" : missing(r.judged.plan, 3),
                    owed(r.contract, state),
                  ]
                    .filter(Boolean)
                    .join(", ");
                },
              }
            : {
                name: "Wants",
                text: function (r) {
                  return r.contract.wants.map(say).join(" and ");
                },
              },
          wikelo
            ? null
            : {
                name: "Pick up",
                text: function (r) {
                  return pickup(r.contract.from);
                },
                by: function (r) {
                  return pickup(r.contract.from);
                },
              },
          wikelo
            ? null
            : {
                name: "To",
                text: function (r) {
                  return where(r.contract);
                },
                by: function (r) {
                  return where(r.contract);
                },
              },
          wikelo
            ? null
            : {
                name: "Pays",
                number: true,
                text: function (r) {
                  return r.contract.pay ? pay(r.contract) : "";
                },
                by: function (r) {
                  return r.contract.pay ? r.contract.pay[1] : null;
                },
              },
        ].filter(Boolean),
        detail: detail,
      });
      if (some.length > limit) {
        var more = add(list, "button", "bp-more", "Show more");
        more.type = "button";
        more.onclick = function () {
          limit += PAGE;
          draw();
        };
      }
    }
    function sum() {
      if (!contracts || !state) return;
      rows = contracts
        .map(function (c) {
          var p = prints(c, state);
          return {
            contract: c,
            judged: judge(c, state.stock),
            gives: p.gives,
            lacks: p.lacks,
          };
        })
        .sort(easiest);
      draw();
    }
    function take(value) {
      if (gone || !value || value.mark === last) return;
      last = value.mark;
      state = value;
      sum();
    }
    function poll() {
      if (document.hidden) return;
      if (view === "ranks")
        request(
          "/api/ranks?seen=" + (board ? board.mark : ""),
          null,
          function (code, value) {
            if (gone || code !== 200 || !value) return;
            board = value;
            draw();
          }
        );
      if (!contracts)
        request("/api/handins/table", null, function (code, value) {
          if (gone || code !== 200 || contracts) return;
          table = value;
          contracts = prepare(value);
          sum();
        });
      request("/api/handins?seen=" + last, null, function (code, value) {
        if (code === 200) take(value);
        else if (!state && !gone)
          note.textContent = "The list did not load. Trying again.";
      });
    }
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      clearInterval(timer);
      root.textContent = "";
    };
  }
  window.DoglegHandins = {
    build: build,
    prepare: prepare,
    fits: fits,
    judge: judge,
    fill: fill,
    pool: pool,
    total: total,
    rivals: rivals,
    say: say,
    given: given,
    where: where,
    kept: kept,
    paid: paid,
    worth: worth,
    counted: counted,
    missing: missing,
    prints: prints,
    pay: pay,
    ways: ways,
    lacks: lacks,
    job: job,
    trips: trips,
    rep: rep,
    offered: offered,
    needs: needs,
    gap: gap,
    owed: owed,
    standing: standing,
    companies: companies,
    pages: pages,
    pickup: pickup,
    known: known,
    near: near,
    before: before,
    clean: clean,
    open: open,
    basis: basis,
    amount: amount,
    easiest: easiest,
    states: states,
  };
})();

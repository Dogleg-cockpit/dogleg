// Session plan: the player says how long they have, and this fills the time
// with what Dogleg knows already: contracts by their own times and pay from
// Mission runs, hand-ins whose goods are in storage, and what the build list
// lacks. One page for the laptop and for iOS 9 Safari, so it is plain ES5 with
// no grid. It only reads. Sends no game commands.
(function () {
  "use strict";
  var MIN = 60000,
    TIMES = [
      [30, "30 min"],
      [60, "1 hour"],
      [90, "1½ hours"],
      [120, "2 hours"],
      [180, "3 hours"],
      [240, "4 hours"],
    ],
    AIMS = [
      ["mix", "A mix"],
      ["pay", "Pay"],
      ["rep", "Reputation"],
      ["prints", "Blueprints"],
      ["goods", "Build list"],
    ],
    // A time from fewer runs than this is a guess, not a habit.
    SURE = 3,
    // Minutes set aside where nothing was ever timed. The page says so.
    GUESS = { there: 10, hand: 30, held: 15, fetch: 25, breaks: 10, mine: 45 },
    HANDS = 2,
    // For blueprints a few of each beat many of one.
    TURNS = 4;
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
  // Sums of guesses are shown in round numbers.
  function money(n) {
    return "≈ " + group(Math.round(n / 1000) * 1000) + " aUEC";
  }
  function points(n) {
    return "+" + group(Math.round(n / 10) * 10) + " rep";
  }
  function two(n) {
    return (n < 10 ? "0" : "") + n;
  }
  function at(ms) {
    var d = new Date(ms);
    return two(d.getHours()) + ":" + two(d.getMinutes());
  }
  // "45 min", "2 h" or "1 h 05 min".
  function span(min) {
    min = Math.max(0, Math.round(min));
    var h = Math.floor(min / 60),
      m = min % 60;
    return !h ? m + " min" : h + " h" + (m ? " " + two(m) + " min" : "");
  }
  function runs(n) {
    return n + (n === 1 ? " run" : " runs");
  }
  function has(list, one) {
    return list.indexOf(one) >= 0;
  }
  function median(list) {
    var s = list.slice().sort(function (a, b) {
        return a - b;
      }),
      mid = Math.floor(s.length / 2);
    return !s.length ? 0 : s.length % 2 ? s[mid] : (s[mid - 1] + s[mid]) / 2;
  }
  // The game renames a contract's marks between patches: "300 Rep" became
  // "300 Rep (Contractor)", and "Blueprint" reads "BP Complete" once all are
  // owned. For a plan those are one mission. The times are the latest twelve.
  function merge(kinds) {
    var by = {},
      all = [];
    kinds.forEach(function (k) {
      var level = k.tags.filter(function (t) {
          return !/\bRep\b|^Blueprint|^BP |^ACE/.test(t);
        }),
        key = [k.title, k.rep || 0].concat(level).join("|"),
        one = by[key];
      if (!one) {
        one = by[key] = {
          key: key,
          title: k.title,
          level: level,
          rep: k.rep,
          paid: null,
          pool: null,
          link: k.link || null,
          closed: k.closed || null,
          done: 0,
          failed: 0,
          timed: 0,
          times: [],
          last: k.last,
        };
        all.push(one);
      }
      one.done += k.done;
      one.failed += k.failed;
      one.timed += k.timed;
      one.times = one.times.concat(k.times).slice(0, 12);
      one.pool = one.pool || k.pool;
      if (k.paid && (!one.paid || k.paid.at > one.paid.at)) one.paid = k.paid;
    });
    all.forEach(function (k) {
      k.usual = median(k.times);
    });
    return all;
  }
  // Minutes from the end of one contract to the start of the next, from the
  // latest runs. The server sends eight of each kind, so only the time in which
  // none is missing counts. Null when there is too little to go by.
  function between(kinds) {
    var from = 0,
      all = [],
      gaps = [],
      end = 0;
    kinds.forEach(function (k) {
      var r = k.recent;
      if (k.n > r.length && r.length) from = Math.max(from, r[r.length - 1].at);
      r.forEach(function (run) {
        if (run.took) all.push([run.at, run.at + run.took]);
      });
    });
    all
      .filter(function (run) {
        return run[0] >= from;
      })
      .sort(function (a, b) {
        return a[0] - b[0];
      })
      .forEach(function (run) {
        // A longer break is something else than the way to the next one.
        if (end && run[0] - end < 30 * MIN)
          gaps.push(Math.max(0, run[0] - end));
        end = Math.max(end, run[1]);
      });
    if (gaps.length < 5) return null;
    return Math.ceil(
      gaps.reduce(function (sum, g) {
        return sum + g;
      }, 0) /
        gaps.length /
        MIN
    );
  }
  // Titles in the hand-in table have a "…" where the game puts a word in.
  function like(title) {
    return new RegExp(
      "^" +
        title
          .split("…")
          .map(function (part) {
            return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
          })
          .join(".+") +
        "$",
      "i"
    );
  }
  // How much an aim gets out of an hour of it. Null where nothing is known.
  function score(o, aim) {
    var what = aim === "rep" ? o.rep : aim === "prints" ? o.fresh : o.paid;
    return what
      ? (what * (o.works == null ? 1 : o.works) * 60) / o.minutes
      : null;
  }
  function ranked(list, aim) {
    return list
      .filter(function (o) {
        return score(o, aim) !== null;
      })
      .sort(function (a, b) {
        return score(b, aim) - score(a, aim);
      });
  }
  // The missions the player has times for, without those that take goods: they
  // cannot be run again and again, so they come from the hand-ins. When the
  // player said which mission gives the goods, the two are one round of both.
  function missions(kinds, gap, takes) {
    return kinds
      .filter(function (k) {
        return (
          k.done &&
          k.usual &&
          !k.closed &&
          (!k.link || k.link.feed.usual) &&
          (k.link ||
            !takes.some(function (t) {
              return t.test(k.title);
            }))
        );
      })
      .map(function (k) {
        return k.link
          ? round(k, gap)
          : {
              id: "run|" + k.key,
              kind: "run",
              go: "runs",
              title: k.title,
              tags: k.level,
              minutes: k.usual / MIN + gap,
              usual: k.usual / MIN,
              works: k.done / (k.done + k.failed),
              failed: k.failed,
              tries: k.done + k.failed,
              n: k.timed,
              thin: k.timed < SURE,
              paid: k.paid ? k.paid.paid : null,
              rep: k.rep || null,
              lacks: k.pool && k.pool.of ? k.pool.of - k.pool.have : 0,
              // The share of what it can give that would be new.
              fresh: k.pool && k.pool.of ? 1 - k.pool.have / k.pool.of : 0,
            };
      });
  }
  // One turn-in with the runs that give its goods, as Mission runs counts it.
  function round(k, gap) {
    var R = window.DoglegRuns,
      l = k.link,
      feed = l.feed,
      n = R.before(l),
      sum = R.whole(k, n),
      // A failed run has to be made up for, and each has a way to the next.
      tries = (n * (feed.done + feed.failed)) / feed.done,
      timed = Math.min(k.timed, feed.timed);
    return {
      id: "run|" + k.key,
      kind: "run",
      go: "runs",
      title: k.title,
      tags: k.level.concat("with " + n + "× " + l.from),
      minutes: sum.time / MIN + (tries + 1) * gap,
      usual: k.usual / MIN,
      link: l,
      before: n,
      // The sums have the share that worked in them.
      works: 1,
      failed: k.failed + feed.failed,
      tries: k.done + k.failed + feed.done + feed.failed,
      n: timed,
      thin: timed < SURE,
      paid: k.paid ? sum.paid : null,
      rep: sum.rep || null,
      lacks: k.pool && k.pool.of ? k.pool.of - k.pool.have : 0,
      fresh: k.pool && k.pool.of ? 1 - k.pool.have / k.pool.of : 0,
    };
  }
  // What is held now comes first, with the time it still needs.
  function holding(clock, kinds, now) {
    return clock.map(function (c, i) {
      var k = kinds.filter(function (k) {
          return k.title === c.title;
        })[0],
        spent = (now - c.since) / MIN,
        usual = k ? k.usual / MIN : c.usual ? c.usual / MIN : 0,
        over = usual && spent >= usual;
      return {
        id: "held|" + c.title + "|" + c.since,
        kind: "held",
        go: "runs",
        title: c.title,
        tags: [],
        minutes: usual && !over ? Math.max(1, usual - spent) : GUESS.held,
        guess: !usual || over,
        spent: spent,
        usual: usual,
        n: k ? k.timed : c.n || 0,
        works: 1,
        paid: k && k.paid ? k.paid.paid : null,
        rep: k ? k.rep : null,
        lacks: 0,
        order: i,
      };
    });
  }
  // Copies, so that a plan can take goods out without touching the answer.
  function copied(stock) {
    return stock.map(function (lot) {
      var one = {};
      for (var key in lot) one[key] = lot[key];
      return one;
    });
  }
  function take(judged) {
    judged.plan.rows.forEach(function (row) {
      row.uses.forEach(function (u) {
        u.lot.n = Math.round((u.lot.n - u.n) * 1e6) / 1e6;
      });
    });
  }
  // Names the build list or a goal with Wikelo is after. Those stay.
  function wanted(data) {
    var all = {};
    ((data.craft || {}).short || []).forEach(function (s) {
      all[s.name] = "your build list";
    });
    data.contracts.forEach(function (c) {
      if (!has(data.hand.goals || [], c.id)) return;
      c.wants.forEach(function (need) {
        (need.ways ? [].concat.apply([], need.ways) : [need]).forEach(
          function (n) {
            all[n.name] = "a goal with Wikelo";
          }
        );
      });
    });
    return all;
  }
  // Which hand-ins could be done now. It goes through every contract and all
  // of the storage, which is slow on the tablet, so it runs once an answer.
  function judged(data) {
    var c = data.cache;
    if (!c || c.hand !== data.hand || c.contracts !== data.contracts)
      c = data.cache = {
        hand: data.hand,
        contracts: data.contracts,
        ready: data.contracts
          .filter(function (c) {
            return (
              !c.event &&
              (!c.wikelo || has(data.hand.goals || [], c.id)) &&
              window.DoglegHandins.offered(c, data.hand) === "yes" &&
              // One that comes after a mission the log does not have done.
              (!c.first || has(data.hand.opened || [], c.first))
            );
          })
          .map(function (c) {
            return {
              contract: c,
              judged: window.DoglegHandins.judge(c, data.hand.stock),
            };
          })
          .filter(function (r) {
            return r.judged.state === "ready";
          }),
      };
    return c.ready;
  }
  // Hand-ins with all the goods at one station. `kept` counts those left out
  // because something else needs the goods, `poor` those that pay less than
  // the goods sell for.
  function deliveries(data, kinds, gap) {
    var H = window.DoglegHandins,
      out = { list: [], kept: 0, poor: 0 },
      hold = wanted(data);
    judged(data).forEach(function (r) {
      var c = r.contract,
        j = r.judged,
        goal = has(data.hand.goals || [], c.id);
      if (
        !goal &&
        j.plan.rows.some(function (r) {
          return r.uses.some(function (u) {
            return hold[u.lot.name];
          });
        })
      ) {
        out.kept++;
        return;
      }
      var title = like(c.title),
        k = kinds.filter(function (k) {
          return k.usual && title.test(k.title);
        })[0],
        last = H.paid(c, data.hand.paid || {}),
        paid = last ? last.paid : c.paid && c.pay ? c.pay[0] : null,
        sells = H.worth(j.plan, data.prices),
        prints = H.prints(c, data.hand);
      if (paid && sells > paid) {
        out.poor++;
        return;
      }
      out.list.push({
        id: "hand|" + c.id,
        kind: "hand",
        go: "handins",
        title: c.title,
        tags: [],
        goal: goal,
        contract: c,
        judged: j,
        minutes: k ? k.usual / MIN + gap : j.there ? GUESS.there : GUESS.hand,
        guess: !k,
        n: k ? k.timed : 0,
        usual: k ? k.usual / MIN : 0,
        works: 1,
        paid: paid,
        worked: !last && !!paid,
        rep: H.rep(c) || null,
        lacks: prints.lacks,
        fresh: prints.lacks ? prints.lacks / prints.gives.items.length : 0,
      });
    });
    return out;
  }
  // How to get what the build list lacks: bring it, break something down, or
  // one trip to the place that has the most of the rest.
  function materials(data) {
    var C = window.DoglegCrafting,
      state = data.craft,
      all = [],
      places = {},
      open = [];
    if (!state) return all;
    state.short.forEach(function (s) {
      if (s.have >= s.need) return;
      var need = Math.round((s.need - s.have) * 1e6) / 1e6;
      if (s.away > 0)
        C.elsewhere(s.name, s.q, state)
          .slice(0, 1)
          .forEach(function (e) {
            (places[e.place] = places[e.place] || []).push(
              C.amount(Math.min(s.away, need), s.loose) + " " + s.name
            );
          });
      if (s.have + s.away >= s.need) return;
      need = Math.round((need - s.away) * 1e6) / 1e6;
      var broke =
        data.items && s.q <= 500
          ? C.breakdown(
              s.name,
              C.topped(s.bits, need),
              state.items,
              data.items,
              data.rule
            ).filter(function (b) {
              return b.enough;
            })[0]
          : null;
      if (broke)
        all.push({
          id: "goods|break|" + s.name,
          kind: "goods",
          how: "breaks",
          go: "crafting",
          title: "Break down " + broke.need + "× " + broke.name,
          tags: [],
          minutes: GUESS.breaks,
          guess: true,
          why:
            "Gives the " +
            C.amount(need, s.loose) +
            " " +
            s.name +
            " your build list lacks. You have " +
            broke.n +
            (broke.places.length ? ", at " + broke.places.join(" and ") : "") +
            ".",
        });
      else open.push({ name: s.name, need: need, loose: s.loose, q: s.q });
    });
    Object.keys(places).forEach(function (place) {
      all.push({
        id: "goods|fetch|" + place,
        kind: "goods",
        how: "fetch",
        go: "crafting",
        title: "Bring materials from " + place,
        tags: [],
        minutes: GUESS.fetch,
        guess: true,
        why:
          places[place].join(", ") +
          (state.at ? ", to " + state.at : "") +
          " for your build list.",
      });
    });
    if (!open.length || !data.ctable) return all;
    var names = open.map(function (o) {
        return o.name;
      }),
      trips = C.trips(
        names.filter(function (n, i) {
          return names.indexOf(n) === i;
        }),
        data.ctable
      ),
      trip = trips[0],
      finds = trip
        ? trip.finds.map(function (f) {
            return f.name;
          })
        : [];
    if (trip)
      all.push({
        id: "goods|mine|" + trip.id,
        kind: "goods",
        how: "mine",
        go: "crafting",
        title: "Mine at " + trip.name + ", " + trip.system,
        tags: [],
        minutes: GUESS.mine,
        guess: true,
        why:
          trip.finds
            .map(function (f) {
              return (
                f.name +
                " (in " +
                f.share +
                "% of the rocks, " +
                C.ways[f.how] +
                ")"
              );
            })
            .join(", ") +
          ". Your build list lacks " +
          open
            .filter(function (o) {
              return has(finds, o.name);
            })
            .map(function (o) {
              return C.amount(o.need, o.loose) + " " + o.name;
            })
            .join(" and ") +
          "." +
          shop(open, data),
      });
    else {
      var sold = shop(open, data);
      all.push({
        id: "goods|find|" + names.join("|"),
        kind: "goods",
        how: "mine",
        go: "crafting",
        title: "Find " + names.join(" and "),
        tags: [],
        minutes: GUESS.mine,
        guess: true,
        why:
          "Your build list lacks it, and the game files name no place to mine it." +
          sold,
      });
    }
    return all;
  }
  // A shop is quicker than a rock, when players reported one lately.
  function shop(open, data) {
    return open
      .map(function (o) {
        var one = window.DoglegCrafting.shops(
          o.name,
          data.prices,
          (data.prices || {}).now || data.now
        ).filter(function (s) {
          return !s.old;
        })[0];
        return one && !o.loose
          ? " " +
              o.name +
              " is also sold at " +
              one.name +
              " for " +
              group(one.price) +
              " aUEC an SCU."
          : "";
      })
      .join("");
  }
  // The plan itself. `minutes` is what is left, `skip` the ids put aside.
  function plan(data, minutes, aim, skip) {
    var raw = data.runs ? data.runs.kinds : [],
      kinds = merge(raw),
      found = between(raw),
      gap = found === null ? 5 : Math.max(1, found),
      takes = data.contracts
        .filter(function (c) {
          return !c.event;
        })
        .map(function (c) {
          return like(c.title);
        }),
      free = function (o) {
        return !has(skip, o.id);
      },
      every = missions(kinds, gap, takes),
      runnable = every.filter(free),
      left = minutes,
      out = {
        steps: [],
        others: [],
        notes: [],
        gap: gap,
        gapKnown: found !== null,
      },
      stock = data.hand ? copied(data.hand.stock) : [],
      hands = data.hand
        ? deliveries(data, kinds, gap)
        : { list: [], kept: 0, poor: 0 },
      goods = materials(data).filter(free),
      by = aim === "rep" || aim === "prints" ? aim : "pay",
      priced;
    hands.list = hands.list.filter(free);
    function put(o, times) {
      out.steps.push({
        o: o,
        times: times || 1,
        minutes: o.minutes * (times || 1),
      });
      left -= o.minutes * (times || 1);
    }
    if (data.runs)
      holding(data.runs.clock, kinds, data.runs.now)
        .filter(free)
        .forEach(function (o) {
          // It is in hand already, so it is listed even when it runs over.
          put(o);
        });
    // Without one payout on record, reputation is the next best measure.
    priced = ranked(runnable, by);
    out.by = by;
    if (!priced.length && by === "pay" && ranked(runnable, "rep").length)
      priced = ranked(runnable, (out.by = "rep"));
    var solid = priced.filter(function (o) {
        return !o.thin;
      }),
      best = (solid.length ? solid : priced).filter(function (o) {
        return o.minutes <= left;
      })[0],
      share = aim === "goods" ? 1 : aim === "mix" ? 0.4 : 0,
      room = left * share;
    // A goal with Wikelo that is ready needs no reason.
    hands.list.sort(function (a, b) {
      return (
        b.goal - a.goal ||
        (score(b, out.by) || 0) - (score(a, out.by) || 0) ||
        b.judged.there - a.judged.there
      );
    });
    // How many times in a row, with what the hand-ins before it left.
    function deliver(o, most) {
      var n = 0,
        j;
      while (n < most && o.minutes * (n + 1) <= left) {
        j = window.DoglegHandins.judge(o.contract, stock);
        if (j.state !== "ready") break;
        if (!n) o.judged = j;
        take(j);
        n++;
      }
      if (n) put(o, n);
      return n;
    }
    var most = aim === "goods" ? 0 : HANDS,
      done = 0,
      limit = aim === "mix" ? left * 0.5 : left;
    hands.list.forEach(function (o) {
      if (done >= most || o.minutes > limit) return;
      if (aim !== "mix" && !o.goal) {
        // One aim: only when it beats a run of the best mission.
        var mine = score(o, out.by);
        if (!mine || (best && mine < score(best, out.by))) return;
      }
      if (deliver(o, aim === "mix" || o.goal ? 1 : 99)) {
        done++;
        limit -= o.minutes;
      }
    });
    goods.forEach(function (o) {
      if (o.minutes > left || o.minutes > room) return;
      put(o);
      room -= o.minutes;
    });
    // The rest goes to the best mission, or to the next one that still fits.
    (solid.length ? solid : priced).forEach(function (o) {
      var n = Math.floor(left / o.minutes);
      if (n < 1) return;
      put(o, out.by === "prints" ? Math.min(n, TURNS) : n);
    });
    out.spare = left;
    // What else there is, for when the board does not offer the first one.
    var told = out.steps.map(function (s) {
      return s.o.id;
    });
    function rest(list, n) {
      list
        .filter(function (o) {
          // Several hand-ins go by one title.
          var name = o.kind + o.title;
          if (has(told, o.id) || has(told, name) || o.minutes > minutes)
            return false;
          told.push(name);
          return true;
        })
        .slice(0, n)
        .forEach(function (o) {
          out.others.push(o);
        });
    }
    rest(priced, 4);
    rest(hands.list, 3);
    rest(goods, 2);
    // What it should bring, and what nobody knows.
    out.paid = out.rep = out.dark = 0;
    out.steps.forEach(function (s) {
      var o = s.o,
        works = o.works == null ? 1 : o.works;
      if (o.paid) out.paid += o.paid * works * s.times;
      else if (o.kind !== "goods" && !o.goal) out.dark++;
      if (o.rep) out.rep += o.rep * works * s.times;
    });
    out.known = every.filter(function (o) {
      return o.paid;
    }).length;
    out.of = every.length;
    // Missions the player's rank does not get, which a plan never has.
    out.closed = kinds.filter(function (k) {
      return k.done && k.closed;
    }).length;
    out.kept = hands.kept;
    out.poor = hands.poor;
    out.lacking = data.craft
      ? data.craft.short.filter(function (s) {
          return s.have < s.need;
        }).length
      : 0;
    out.listed = data.craft ? Object.keys(data.craft.wants).length : 0;
    return out;
  }
  // One line on where the numbers of a step come from.
  function reason(o, gap) {
    var H = window.DoglegHandins,
      text = [];
    if (o.kind === "goods") return o.why;
    if (o.kind === "held") {
      text.push("You hold it now, " + span(o.spent) + " in");
      if (o.usual)
        text.push(
          (o.guess ? "past your usual " : "your usual is ") + span(o.usual)
        );
      return text.join(", ") + ".";
    }
    if (o.kind === "hand") {
      var j = o.judged;
      text.push(
        "Takes " +
          o.contract.wants.map(H.say).join(" and ") +
          ", which you have" +
          (j.at ? " at " + j.at : "")
      );
      text.push(
        j.there ? "It goes to the same station" : "To: " + H.where(o.contract)
      );
      if (o.goal) text.push("One of your goals with Wikelo");
      if (o.usual) text.push("Usually " + span(o.usual));
      return text.join(". ") + ".";
    }
    if (o.link)
      text.push(
        runs(o.before) +
          " of " +
          o.link.from +
          " give the " +
          o.link.needs +
          " it takes. Usually " +
          span(o.link.feed.usual / MIN) +
          " each and " +
          span(o.usual) +
          " for this, and " +
          span(gap) +
          " to the next"
      );
    else
      text.push(
        "Usually " +
          span(o.usual) +
          " (" +
          runs(o.n) +
          "), and " +
          span(gap) +
          " to the next"
      );
    if (o.failed) text.push(o.failed + " of " + o.tries + " failed");
    if (o.lacks)
      text.push(
        "Can give " +
          o.lacks +
          (o.lacks === 1 ? " blueprint" : " blueprints") +
          " you lack"
      );
    return text.join(". ") + ".";
  }
  function store(key, value) {
    try {
      if (value === undefined) return window.localStorage.getItem(key);
      window.localStorage.setItem(key, value);
    } catch (ignore) {}
    return null;
  }
  function saved() {
    var s = null;
    try {
      s = JSON.parse(store("planner") || "null");
    } catch (ignore) {}
    return {
      until: (s && Number(s.until)) || 0,
      aim: (s && s.aim) || "mix",
      skip: s && s.skip instanceof Array ? s.skip : [],
    };
  }
  // `go` opens another page of Dogleg by its name.
  function build(box, close, wide, go) {
    var mine = saved(),
      data = {
        runs: null,
        hand: null,
        contracts: [],
        craft: null,
        ctable: null,
        items: null,
        rule: null,
        prices: null,
        now: 0,
      },
      marks = { runs: "", hand: "", craft: "" },
      failed = {},
      heard = {},
      stopped = false,
      drawn = 0,
      timers = [];
    go = go || (window.DoglegPlanner && window.DoglegPlanner.go);
    box.className = "planner" + (wide ? " wide" : "");
    box.textContent = "";
    var bar = add(box, "div", "pl-bar");
    var title = add(bar, "h3", "", "How long do you have?"),
      times = add(bar, "div", "pl-row"),
      set = add(box, "div", "pl-set"),
      left = add(set, "div", "pl-left"),
      aims = add(set, "div", "pl-aims"),
      note = add(box, "p", "pl-note"),
      list = add(box, "div", "pl-list"),
      picks = [];
    note.setAttribute("role", "status");
    function button(parent, text, act, cls) {
      var b = add(parent, "button", cls || "", text);
      b.type = "button";
      b.onclick = act;
      return b;
    }
    function keep() {
      store("planner", JSON.stringify(mine));
      draw();
    }
    TIMES.forEach(function (t) {
      button(times, t[1], function () {
        mine.until = new Date().getTime() + t[0] * MIN;
        mine.skip = [];
        keep();
      }).setAttribute("data-min", t[0]);
    });
    aims.setAttribute("role", "group");
    aims.setAttribute("aria-label", "What for");
    AIMS.forEach(function (a) {
      var b = button(aims, a[1], function () {
        mine.aim = a[0];
        keep();
      });
      picks.push([a[0], b]);
    });
    function figures(parent, o, n) {
      var works = o.works == null ? 1 : o.works;
      if (o.paid)
        add(parent, "b", "pay", money(o.paid * works * n)).title = o.worked
          ? "Worked out from the game files"
          : "What it paid the last time";
      else if (o.kind !== "goods" && !o.goal)
        add(parent, "b", "none", "Pay not known");
      if (o.rep) add(parent, "b", "rep", points(o.rep * works * n));
      if (o.guess) add(parent, "i", "guess", "time is a guess");
      else if (o.n && o.n < SURE)
        add(parent, "i", "guess", "only " + runs(o.n) + " timed");
      if (o.worked) add(parent, "i", "guess", "pay worked out");
    }
    function skip(parent, o) {
      button(
        parent,
        "Not this",
        function () {
          mine.skip.push(o.id);
          keep();
        },
        "pl-skip"
      ).setAttribute("aria-label", "Not this: " + o.title);
    }
    function open(parent, o) {
      if (!go) return;
      var names = {
        runs: "Mission runs",
        handins: "Hand-ins",
        crafting: "Crafting",
      };
      button(
        parent,
        names[o.go],
        function () {
          go(o.go);
        },
        "pl-open"
      );
    }
    function ready() {
      return heard.runs && heard.hand && heard.craft;
    }
    function draw() {
      if (stopped) return;
      var now = new Date().getTime(),
        minutes = (mine.until - now) / MIN;
      drawn = Math.floor(now / MIN);
      picks.forEach(function (p) {
        p[1].setAttribute("aria-pressed", String(p[0] === mine.aim));
      });
      left.textContent = "";
      list.textContent = "";
      set.style.display = minutes > 0 ? "" : "none";
      title.style.display = minutes > 0 ? "none" : "";
      var lost = [];
      if (failed.runs) lost.push("Mission runs");
      if (failed.hand) lost.push("Hand-ins");
      if (failed.craft) lost.push("Crafting");
      note.textContent = lost.length
        ? lost.join(" and ") + " did not load. Trying again."
        : data.runs && data.runs.left
          ? "Still reading older game logs, so times can change for a minute."
          : "";
      note.className = "pl-note" + (lost.length ? " bad" : "");
      if (!mine.until || minutes <= -12 * 60) {
        add(
          list,
          "p",
          "pl-idle",
          "Pick a time above. The plan uses your own mission times and payouts, the hand-ins you own the goods for, and what your build list lacks."
        );
        return;
      }
      if (minutes <= 0) {
        add(
          list,
          "p",
          "pl-idle",
          "Time is up. It ran until " +
            at(mine.until) +
            ". Pick a time for more."
        );
        return;
      }
      add(left, "b", "", span(Math.ceil(minutes)) + " left");
      add(left, "span", "", "until " + at(mine.until));
      button(left, "−15 min", function () {
        mine.until -= 15 * MIN;
        keep();
      });
      button(left, "+15 min", function () {
        mine.until += 15 * MIN;
        keep();
      });
      if (mine.skip.length)
        button(left, "Bring back " + mine.skip.length, function () {
          mine.skip = [];
          keep();
        });
      if (!ready()) {
        add(list, "p", "pl-idle", "Putting it together.");
        return;
      }
      data.now = now;
      var p = plan(data, minutes, mine.aim, mine.skip),
        clock = now;
      if (!p.steps.length)
        add(
          list,
          "p",
          "pl-idle",
          mine.aim === "goods" && !p.lacking
            ? p.listed
              ? "Your build list lacks nothing."
              : "Your build list is empty. Add something in Crafting, and what it lacks shows up here."
            : "Nothing Dogleg has a time for fits. Finish a few contracts and it learns how long they take you."
        );
      p.steps.forEach(function (s) {
        var o = s.o,
          item = add(list, "div", "pl-step " + o.kind),
          time = add(item, "div", "pl-time"),
          acts = add(item, "div", "pl-acts"),
          body = add(item, "div", "pl-body"),
          head = add(body, "div", "pl-name");
        add(time, "b", "", at(clock));
        add(time, "small", "", (o.guess ? "about " : "") + span(s.minutes));
        add(
          head,
          "b",
          "",
          (o.kind === "held" ? "Finish " : s.times > 1 ? s.times + "× " : "") +
            o.title
        );
        o.tags.forEach(function (t) {
          add(head, "i", "pl-chip", t);
        });
        figures(add(body, "div", "pl-sum"), o, s.times);
        add(body, "p", "", reason(o, p.gap));
        open(acts, o);
        skip(acts, o);
        clock += s.minutes * MIN;
      });
      if (p.steps.length) {
        var sum = add(list, "div", "pl-total");
        add(sum, "b", "", "Done around " + at(clock));
        add(
          sum,
          "span",
          "",
          [
            p.paid ? money(p.paid) : "",
            p.rep ? points(p.rep) : "",
            p.dark
              ? p.dark +
                (p.dark === 1 ? " step has" : " steps have") +
                " no pay on record"
              : "",
            p.spare >= 5
              ? span(p.spare) + " to spare"
              : p.spare < -1
                ? span(-p.spare) + " longer than you have"
                : "",
          ]
            .filter(Boolean)
            .join(" · ")
        );
      }
      if (p.others.length) {
        add(list, "h3", "", "If that is not offered, or for more time");
        p.others.forEach(function (o) {
          var item = add(list, "div", "pl-other"),
            acts = add(item, "div", "pl-acts"),
            body = add(item, "div", "pl-body"),
            head = add(body, "div", "pl-name");
          add(head, "b", "", o.title);
          o.tags.forEach(function (t) {
            add(head, "i", "pl-chip", t);
          });
          add(
            head,
            "small",
            "",
            (o.guess ? "about " : "") + span(o.minutes) + " each"
          );
          figures(add(body, "div", "pl-sum"), o, 1);
          add(body, "p", "", reason(o, p.gap));
          skip(acts, o);
        });
      }
      var facts = [];
      if (p.of)
        facts.push(
          "Pay counts as what a mission paid you the last time. It is on record for " +
            p.known +
            " of the " +
            p.of +
            " missions you have times for, so a better one can be missing here."
        );
      else facts.push("There are no finished contracts with a time yet.");
      if (p.by === "rep" && mine.aim !== "rep")
        facts.push(
          "No mission has a payout on record yet, so they are ranked by reputation."
        );
      facts.push(
        p.gapKnown
          ? "A usual time is the middle one of your latest twelve, and the time to the next contract is what it took you lately."
          : "5 minutes to the next contract is a guess."
      );
      if (p.closed)
        facts.push(
          p.closed +
            (p.closed === 1 ? " mission is" : " missions are") +
            " left out, since your rank does not get " +
            (p.closed === 1 ? "it" : "them") +
            ". My ranks under Hand-ins has your ranks."
        );
      if (p.kept)
        facts.push(
          p.kept +
            (p.kept === 1 ? " hand-in is" : " hand-ins are") +
            " left out, because your build list or a goal with Wikelo needs the goods."
        );
      if (p.poor)
        facts.push(
          p.poor +
            (p.poor === 1 ? " hand-in is" : " hand-ins are") +
            " left out, because the goods sell for more than it pays."
        );
      if (mine.aim === "mix" && p.listed && !p.lacking)
        facts.push("Your build list lacks nothing.");
      facts.push(
        "Dogleg cannot see which contracts are offered. The mobiGlas has those."
      );
      add(list, "p", "pl-foot", facts.join(" "));
    }
    // One of the three answers. `take` puts it in its place.
    function ask(name, path, take) {
      var mark = marks[name],
        more = path.indexOf("?") < 0 ? "?" : "&";
      request(
        path + (mark ? more + "seen=" + mark : ""),
        function (code, value) {
          if (stopped) return;
          var was = failed[name],
            first = !heard[name];
          heard[name] = true;
          failed[name] = code !== 200 && code !== 204;
          if (code === 200 && value) {
            marks[name] = value.mark;
            take(value);
          }
          if ((code === 200 && value) || first || was !== failed[name]) draw();
        }
      );
    }
    // The tables change only with a new build of Dogleg.
    function once(path, take) {
      request(path, function (code, value) {
        if (stopped) return;
        if (code === 200 && value) {
          take(value);
          draw();
        } else
          timers.push(
            window.setTimeout(function () {
              once(path, take);
            }, 10000)
          );
      });
    }
    function poll() {
      if (document.hidden || stopped) return;
      ask("runs", "/api/runs?days=30", function (v) {
        data.runs = v;
      });
      ask("hand", "/api/handins", function (v) {
        data.hand = v;
      });
      ask("craft", "/api/crafting", function (v) {
        data.craft = v;
      });
    }
    once("/api/handins/table", function (v) {
      data.contracts = window.DoglegHandins.prepare(v);
    });
    once("/api/crafting/table", function (v) {
      data.ctable = v;
      once("/api/blueprints/table", function (b) {
        data.items = window.DoglegCrafting.join(v, b);
        data.rule = b.dismantle;
      });
    });
    once("/api/prices", function (v) {
      data.prices = v;
    });
    draw();
    poll();
    var timer = window.setInterval(poll, 10000),
      // The time left counts down by the minute.
      tick = window.setInterval(function () {
        if (Math.floor(new Date().getTime() / MIN) !== drawn) draw();
      }, 1000);
    return function () {
      stopped = true;
      window.clearInterval(timer);
      window.clearInterval(tick);
      timers.forEach(function (t) {
        window.clearTimeout(t);
      });
      box.textContent = "";
    };
  }
  window.DoglegPlanner = {
    build: build,
    plan: plan,
    merge: merge,
    between: between,
    reason: reason,
    span: span,
  };
})();

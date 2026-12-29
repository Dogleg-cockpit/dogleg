// What goods sell for and where, shared by the laptop drawer and iOS 9. Uses
// the look of blueprints.css. Sends no game commands.
(function () {
  "use strict";
  var PAGE = 40,
    DAY = 86400000,
    // Most prices are under a week old. Past this, one says little about now.
    OLD = 14 * DAY,
    KINDS = [
      ["salvage", "Salvage"],
      ["ore", "Ore"],
      ["sold", "You sold"],
      ["stock", "For sale"],
      ["", "All"],
      ["parts", "Break down"],
    ],
    VIEWS = [
      ["own", "I own"],
      ["spare", "Spares"],
      ["every", "All items"],
    ];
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
    x.send();
  }
  function plain(s) {
    return String(s)
      .toLowerCase()
      .replace(/[^a-z0-9 ]/g, "");
  }
  function money(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ",");
  }
  function ago(ms) {
    var minutes = Math.max(0, Math.floor(ms / 60000)),
      hours = Math.floor(minutes / 60),
      days = Math.floor(hours / 24);
    if (days) return days + (days === 1 ? " day ago" : " days ago");
    if (hours) return hours + (hours === 1 ? " hour ago" : " hours ago");
    return minutes < 2 ? "just now" : minutes + " minutes ago";
  }
  // What one place would pay for the amount. It never pays for more than it
  // is expected to take, and a full one pays nothing.
  function value(offer, scu) {
    if (offer.stock === 7) return 0;
    return offer.price * (offer.takes ? Math.min(scu, offer.takes) : scu);
  }
  // The places that buy a good, the best first. Old prices come after all
  // others, however good they look.
  function buyers(good, places, system, scu, now) {
    return good.offers
      .filter(function (o) {
        return !system || places[o.place].system === system;
      })
      .map(function (o) {
        return {
          place: places[o.place],
          price: o.price,
          stock: o.stock,
          takes: o.takes,
          at: o.at,
          pays: value(o, scu),
          old: now - o.at > OLD,
        };
      })
      .sort(function (a, b) {
        return (
          a.old - b.old || b.pays - a.pays || b.price - a.price || b.at - a.at
        );
      });
  }
  // What breaking items down gives back. Gems come back whole, so each item
  // loses the odd half. The game keeps some materials, and gives the rest.
  function pieces(item, count, rule) {
    return item.needs
      .filter(function (need) {
        return (
          rule.never.indexOf(need.name) < 0 &&
          (need.unit === "SCU" || need.amount * rule.share >= 1)
        );
      })
      .map(function (need) {
        var half = need.amount * rule.share,
          loose = need.unit !== "SCU",
          n = loose ? Math.floor(half) * count : 0;
        return {
          name: need.name,
          loose: loose,
          n: n,
          amount: loose ? n * (rule.sizes[need.name] || 0) : half * count,
        };
      });
  }
  // The materials of an item that the game keeps.
  function kept(item, rule) {
    return item.needs
      .map(function (need) {
        return need.name;
      })
      .filter(function (name) {
        return rule.never.indexOf(name) >= 0;
      });
  }
  // Why breaking an item down gives nothing, or blank when it does.
  function barred(item, rule) {
    return item.solid
      ? "The game files don't say what it gives back. The fabricator seems to list batteries, but nobody has checked what comes out."
      : pieces(item, 1, rule).length
        ? ""
        : "The game keeps everything it is made of (" +
          kept(item, rule).join(", ") +
          "), so nothing should come back. Not tried in the game yet.";
  }
  // Where to take the pieces: the best place for each, and the one place that
  // pays the most for all of them together. Old prices do not count.
  function plan(parts, goods, places, system, now) {
    var each = 0,
      stops = [],
      single = [],
      lines = [];
    parts.forEach(function (p) {
      var good = p.amount ? goods[plain(p.name)] : null,
        all = !good
          ? []
          : buyers(good, places, system, p.amount, now).filter(function (o) {
              return !o.old && o.pays > 0;
            });
      lines.push({ part: p, best: all[0] || null });
      if (!all.length) return;
      each += all[0].pays;
      if (stops.indexOf(all[0].place) < 0) stops.push(all[0].place);
      var here = [];
      all.forEach(function (o) {
        // One place can have two desks. Each counts once.
        if (here.indexOf(o.place) >= 0) return;
        here.push(o.place);
        var one = single.filter(function (s) {
          return s.place === o.place;
        })[0];
        if (!one) single.push((one = { place: o.place, pays: 0, takes: 0 }));
        one.pays += o.pays;
        one.takes++;
      });
    });
    single.sort(function (a, b) {
      return b.pays - a.pays;
    });
    return { each: each, stops: stops, one: single[0] || null, lines: lines };
  }
  function demand(o) {
    if (o.stock === 7) return "full, no demand";
    if (o.takes) return "takes about " + money(o.takes) + " SCU";
    return !o.stock
      ? "demand not reported"
      : o.stock < 3
        ? "nearly empty, should take it"
        : o.stock < 5
          ? "some demand"
          : "little demand";
  }
  function link(name, scu) {
    return (
      "https://sc-trade.tools/best-buyer?q=" +
      encodeURIComponent(
        JSON.stringify({
          commodityName: name,
          commodityQuantityInScu: Math.max(1, Math.ceil(scu)),
        })
      )
    );
  }
  // `close` is given on the tablet, whose header has the button for it.
  // `side` is where a row's details go on a wide screen. Without it they
  // open under the row.
  function build(root, close, side) {
    var sort = { by: "", down: false },
      hold = {};
    var state = null,
      gone = false,
      opened = "",
      kind = "salvage",
      limit = PAGE,
      last = "",
      // The tablet's clock may be off, so ages count from the server's.
      loaded = 0,
      // Everything that can be crafted, loaded when it is first needed.
      table = null,
      asked = false,
      retry,
      amounts = { goods: "", parts: "" },
      // What the player typed as the shop's price, by item.
      offers = {},
      // Which items to show. Blank until known whether the player has any.
      view = "";
    root.className = "blueprints";
    if (side) side.className = "blueprints bp-side";
    var top = add(root, "div", "bp-top priced"),
      search = add(top, "input", "bp-search"),
      amount = add(top, "input", "bp-scu"),
      systems = add(top, "select", "bp-kind"),
      tabs = add(top, "div", "bp-tabs"),
      views = add(top, "div", "bp-tabs bp-times"),
      lists = window.DoglegParts.filters(
        root,
        function () {
          again();
        },
        { kinds: true }
      ),
      note = add(root, "p", "bp-note"),
      problem = add(root, "p", "bp-problem"),
      list = add(root, "div", "bp-list");
    search.type = amount.type = "text";
    search.placeholder = "Goods";
    search.setAttribute("aria-label", "Search goods");
    amount.placeholder = "SCU";
    amount.setAttribute("aria-label", "Amount in SCU");
    [search, amount].forEach(function (field) {
      field.setAttribute("autocomplete", "off");
      field.setAttribute("autocorrect", "off");
    });
    systems.setAttribute("aria-label", "Star system");
    problem.setAttribute("role", "alert");
    var buttons = KINDS.map(function (k) {
      var b = add(tabs, "button", "", k[1]);
      b.type = "button";
      if (!DoglegVersion.offers(k[0])) b.style.display = "none";
      b.onclick = function () {
        var was = kind === "parts" ? "parts" : "goods",
          next = k[0] === "parts" ? "parts" : "goods";
        if (was !== next) {
          amounts[was] = amount.value;
          amount.value = amounts[next];
          search.value = "";
          var parts = next === "parts";
          search.placeholder = parts ? "Item" : "Goods";
          search.setAttribute(
            "aria-label",
            parts ? "Search items" : "Search goods"
          );
          amount.placeholder = parts ? "How many" : "SCU";
          amount.setAttribute(
            "aria-label",
            parts ? "How many items" : "Amount in SCU"
          );
        }
        kind = k[0];
        again();
        views.style.display = kind === "parts" ? "" : "none";
        lists.clear();
        lists.show([]);
        if (kind === "parts") {
          window.DoglegParts.load(draw);
          loadTable();
          // Ask at once for what the player owns.
          if (!state || !state.owned) poll();
        }
      };
      return b;
    });
    var choices = VIEWS.map(function (k) {
      var b = add(views, "button", "", k[1]);
      b.type = "button";
      b.onclick = function () {
        view = k[0];
        again();
      };
      return b;
    });
    views.style.display = "none";
    if (window.DoglegShops && window.DoglegShops.open) {
      var shops = add(tabs, "button", "bp-shops", "Shops here");
      shops.type = "button";
      shops.title = "What the shops at your station sell";
      shops.onclick = window.DoglegShops.open;
    }
    // On the laptop the list is a tab of Hangar.
    if (window.DoglegOutfit && window.DoglegOutfit.open) {
      var outfit = add(tabs, "button", "bp-outfit", "Shopping list");
      outfit.type = "button";
      outfit.title = "Missiles, guns and components to buy for your ships";
      outfit.onclick = window.DoglegOutfit.open;
    }
    // On the laptop it is on top of the Jobs in Earnings.
    if (window.DoglegLoad && window.DoglegLoad.open) {
      var load = add(tabs, "button", "bp-load", "My load");
      load.type = "button";
      load.title = "Refined goods waiting, and how full they make your ship";
      load.onclick = window.DoglegLoad.open;
    }
    add(
      root,
      "p",
      "",
      "Prices and demand are reported by players and come from UEX (uexcorp.space), not from the game's maker. They can be wrong, and a sale changes them. Dogleg downloads the list at most once an hour while this page is open and sends nothing about you."
    );
    function again() {
      limit = PAGE;
      opened = "";
      draw();
    }
    search.oninput = systems.onchange = again;
    amount.oninput = function () {
      draw();
    };
    // Blank counts as one SCU, so the figure is the price of one.
    function scu() {
      var text = amount.value.trim().replace(",", ".");
      if (!text) return 1;
      var n = /^\d{0,6}(\.\d{0,3})?$/.test(text) ? Number(text) : 0;
      return n > 0 ? n : null;
    }
    function many() {
      var text = amount.value.trim();
      if (!text) return 1;
      return /^\d{1,4}$/.test(text) && Number(text) > 0 ? Number(text) : null;
    }
    function loadTable() {
      if (asked) return;
      asked = true;
      request("/api/blueprints/table", function (code, v) {
        if (gone) return;
        if (code === 200 && v) table = v;
        else {
          asked = false;
          retry = setTimeout(loadTable, 3000);
        }
        draw();
      });
    }
    function options() {
      var names = [];
      state.places.forEach(function (p) {
        if (names.indexOf(p.system) < 0) names.push(p.system);
      });
      names.sort();
      if (systems.shown === names.join()) return;
      var now = systems.value;
      systems.shown = names.join();
      systems.textContent = "";
      add(systems, "option", "", "Every system").value = "";
      names.forEach(function (n) {
        add(systems, "option", "", n).value = n;
      });
      systems.value = now;
    }
    function where(p) {
      return p.name + ", " + p.system;
    }
    // The player's own sales of a good, and the terminals that had it for sale.
    function own(box, name, now) {
      var key = plain(name),
        sales = (state.mine || [])
          .filter(function (s) {
            return plain(s.name) === key;
          })
          .reverse(),
        stock = (state.stock || []).filter(function (s) {
          return plain(s.name) === key;
        });
      if (sales.length) {
        add(
          box,
          "h4",
          "",
          "You sold it " +
            (sales.length === 1 ? "once" : sales.length + " times") +
            (sales.length > 5 ? ", the last five" : "")
        );
        sales.slice(0, 5).forEach(function (s) {
          var line = add(box, "div", "bp-buyer mine");
          add(line, "em", "", money(s.paid));
          add(line, "b", "", s.place);
          add(
            line,
            "small",
            "",
            [
              money(s.paid / Math.max(1, s.scu)) + " per SCU",
              money(s.scu) + " SCU",
              ago(now - s.at),
            ].join(" \u00b7 ")
          );
        });
      }
      if (stock.length) {
        add(box, "h4", "", "Terminals that had it for sale");
        stock.forEach(function (s) {
          var line = add(box, "div", "bp-buyer");
          add(line, "em", "", s.largest + " SCU");
          add(line, "b", "", s.place);
          add(line, "small", "", "largest box \u00b7 seen " + ago(now - s.at));
        });
      }
    }
    function detail(box, good, all, n, now) {
      add(box, "h3", "", good.name);
      add(box, "h4", "", "Who buys it, " + n + " SCU, best first");
      all.forEach(function (o) {
        var line = add(box, "div", "bp-buyer" + (o.old ? " old" : ""));
        add(line, "em", "", o.pays ? money(o.pays) : "–");
        add(line, "b", "", where(o.place));
        add(
          line,
          "small",
          "",
          [
            o.place.desk,
            money(o.price) + " per SCU",
            demand(o),
            (o.old ? "old price, " : "") + ago(now - o.at),
          ]
            .filter(Boolean)
            .join(" · ")
        );
      });
      own(box, good.name, now);
      // The tablet's browser is too old for that site.
      if (close) return;
      var out = add(box, "a", "bp-link", "Check on SC Trade Tools");
      out.href = link(good.name, n);
      out.target = "_blank";
      out.rel = "noopener noreferrer";
      out.title = "Opens its best buyer page with these goods and this amount";
    }
    function more(count) {
      if (count <= limit) return;
      var button = add(list, "button", "bp-more", "Show more");
      button.type = "button";
      button.onclick = function () {
        limit += PAGE;
        draw();
      };
    }
    function scuText(n) {
      return String(Math.round(n * 1000) / 1000) + " SCU";
    }
    function past(item) {
      return (state.gear || []).filter(function (g) {
        return plain(g.name) === plain(item.name);
      })[0];
    }
    function compare(box, item, p, n, now) {
      var sale = past(item),
        typed = offers[item.id];
      add(box, "h4", "", "Or sell it whole");
      if (sale)
        add(
          box,
          "p",
          "",
          "You sold one for " +
            money(sale.price) +
            " aUEC" +
            (sale.place ? " at " + sale.place : "") +
            ", " +
            ago(now - sale.at) +
            "."
        );
      var field = add(box, "input"),
        result = add(box, "p");
      field.type = "text";
      field.placeholder = "aUEC each";
      field.setAttribute("aria-label", "Shop price for one");
      field.setAttribute("autocomplete", "off");
      field.value = typed != null ? typed : sale ? String(sale.price) : "";
      function say() {
        var text = field.value.replace(/[ ,]/g, "");
        if (!text) {
          result.textContent =
            "Type what a shop offers for one to compare. Listed shop prices for gear were too far off to use.";
          return;
        }
        if (!/^\d{1,9}$/.test(text)) {
          result.textContent = "Type the price as a whole number, such as 431.";
          return;
        }
        var whole = Number(text) * n,
          gap = function (pays) {
            var d = Math.round(pays - whole);
            return d === 0
              ? "the same"
              : money(Math.abs(d)) + (d > 0 ? " more" : " less");
          };
        result.textContent =
          "Whole: " +
          money(whole) +
          " aUEC. " +
          (!p.one
            ? "The materials have no recent price."
            : "Materials: " +
              gap(p.one.pays) +
              " with one stop at " +
              where(p.one.place) +
              (p.stops.length > 1
                ? ", or " + gap(p.each) + " with " + p.stops.length + " stops."
                : "."));
      }
      field.oninput = function () {
        offers[item.id] = field.value;
        say();
      };
      say();
    }
    function held(box, item, own, twins) {
      if (!own) return;
      add(box, "h4", "", "You have " + own.n);
      own.at.forEach(function (o) {
        add(
          box,
          "div",
          "bp-line",
          o.n +
            " at " +
            (o.place || "an unnamed place") +
            (o.unread ? ", and some with a count that did not read" : "")
        );
      });
      if (twins)
        add(
          box,
          "p",
          "",
          "Several items share this name and give different materials. Dogleg can't tell which one you have, so each is listed."
        );
    }
    function breakdown(box, item, p, n, now, own, twins, why) {
      add(box, "h3", "", item.name);
      var total = 0;
      held(box, item, own, twins);
      if (why) {
        add(box, "p", "", why);
        return;
      }
      add(box, "h4", "", "What you get back from " + n);
      p.lines.forEach(function (l) {
        var part = l.part,
          line = add(box, "div", "bp-buyer" + (l.best ? "" : " old"));
        if (!part.loose) total += part.amount;
        add(line, "em", "", l.best ? money(l.best.pays) : "–");
        add(
          line,
          "b",
          "",
          part.name +
            ", " +
            (part.loose
              ? part.n + (part.n === 1 ? " piece" : " pieces")
              : scuText(part.amount))
        );
        add(
          line,
          "small",
          "",
          l.best
            ? where(l.best.place) +
                " · " +
                money(l.best.price) +
                " per SCU · " +
                ago(now - l.best.at)
            : "No recent price"
        );
      });
      var gone = kept(item, table.dismantle);
      if (gone.length)
        add(
          box,
          "p",
          "",
          "Also made with " + gone.join(" and ") + ", which the game keeps."
        );
      if (p.one)
        add(
          box,
          "p",
          "",
          "One stop: " +
            money(p.one.pays) +
            " aUEC at " +
            where(p.one.place) +
            ". " +
            (p.stops.length > 1
              ? "Best price for each: " +
                money(p.each) +
                " aUEC over " +
                p.stops.length +
                " stops. "
              : "") +
            (total && total < 1
              ? "Apart from gems that is only " +
                scuText(total) +
                ", and a terminal may not take amounts this small."
              : "")
        );
      if (item.choice)
        add(
          box,
          "p",
          "",
          "This item can be made from different materials, so what comes back may differ."
        );
      compare(box, item, p, n, now);
    }
    function drawParts(now) {
      var n = many(),
        words = plain(search.value).split(" ").filter(Boolean),
        goods = {},
        top = {},
        rows = [],
        names = {},
        every = [],
        owned = {},
        any = false,
        missing = [],
        total = 0,
        counted = {};
      (state.owned || []).forEach(function (o) {
        var key = plain(o.name),
          own = owned[key] || (owned[key] = { n: 0, at: [] });
        own.n += o.n;
        own.at.push(o);
        any = true;
      });
      var show = view || (any ? "own" : "every"),
        mine = show !== "every";
      choices.forEach(function (b, i) {
        b.setAttribute("aria-pressed", String(VIEWS[i][0] === show));
      });
      amount.placeholder =
        show === "own" ? "All I have" : mine ? "All spares" : "How many";
      problem.textContent =
        n == null ? "Type how many items as a whole number, such as 3." : "";
      var typed = amount.value.trim() ? n || 1 : 0;
      list.textContent = "";
      if (!table || !table.dismantle) {
        note.textContent = "Loading the items.";
        return;
      }
      state.goods.forEach(function (g) {
        if (g.raw) return;
        var key = plain(g.name);
        goods[key] = g;
        top[key] = 0;
        g.offers.forEach(function (o) {
          if (
            o.stock !== 7 &&
            now - o.at <= OLD &&
            (!systems.value || state.places[o.place].system === systems.value)
          )
            top[key] = Math.max(top[key], o.price);
        });
      });
      table.items.forEach(function (i) {
        var sort = names[i.name] || (names[i.name] = []),
          recipe = JSON.stringify(i.needs);
        if (sort.indexOf(recipe) < 0) sort.push(recipe);
        var text = plain(i.name),
          own = owned[text],
          count =
            typed ||
            (show === "own"
              ? own && own.n
              : show === "spare"
                ? own && own.n - 1
                : 1);
        if (mine && (!own || own.n < (show === "spare" ? 2 : 1))) return;
        if (
          !words.every(function (w) {
            return text.indexOf(w) >= 0;
          })
        )
          return;
        var worth = 0,
          why = barred(i, table.dismantle);
        if (!why)
          pieces(i, count, table.dismantle).forEach(function (p) {
            worth += p.amount * (top[plain(p.name)] || 0);
          });
        var part = window.DoglegParts.of(i);
        every.push(part);
        if (!lists.fits(part)) return;
        rows.push({
          item: i,
          worth: worth,
          n: count,
          own: own,
          why: why,
          part: part,
        });
        // One name counts once, at its lowest, when it could be several items.
        counted[text] = Math.min(
          worth,
          counted[text] == null ? worth : counted[text]
        );
      });
      lists.show(every);
      Object.keys(counted).forEach(function (key) {
        total += counted[key];
      });
      (state.scanned || []).forEach(function (s) {
        if (s.seen < Math.max(1, s.pages))
          missing.push(
            s.name +
              (s.seen ? " (" + s.seen + " of " + s.pages + " pages)" : "")
          );
      });
      rows.sort(function (a, b) {
        return (
          !!a.why - !!b.why ||
          b.worth - a.worth ||
          (a.item.name < b.item.name ? -1 : 1)
        );
      });
      note.textContent =
        (!rows.length
          ? mine && !state.owned
            ? "Loading what you own. "
            : "Nothing found here. "
          : mine
            ? "What the materials from " +
              (typed
                ? typed + " of each"
                : show === "spare"
                  ? "your spares, keeping one of each,"
                  : "what you own") +
              " sell for, up to about " +
              money(total) +
              " aUEC in all. "
            : "Every item that can be crafted, not only yours, and what the materials from " +
              (typed > 1 ? typed : "one") +
              " sell for. ") +
        (mine && missing.length
          ? "Not fully scanned: " + missing.join(", ") + ". "
          : "") +
        (mine
          ? 'Items without a recipe, such as an Arclight "Glimmer" Pistol, are not offered by the fabricator and are left out. '
          : "") +
        "Breaking down gives back " +
        Math.round(table.dismantle.share * 100) +
        "% of what an item takes to make. The rules come from the game files and matched all 13 items checked in the game on 23 and 24 December 2026.";
      // Worked out for the rows that are drawn, and kept on the row.
      function planOf(r) {
        return (
          r.p ||
          (r.p = plan(
            r.why ? [] : pieces(r.item, r.n, table.dismantle),
            goods,
            state.places,
            systems.value,
            now
          ))
        );
      }
      var cols = window.DoglegParts.columns(
        rows,
        function (r) {
          return r.part;
        },
        { size: true, most: 1, narrow: 0 }
      );
      window.DoglegTable.draw(list, {
        label: "Break down",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick an item for what comes back and who buys it.",
        redraw: draw,
        id: function (r) {
          return r.item.id;
        },
        mark: function (r) {
          return !r.why && r.worth ? "mine" : "";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Item",
            text: function (r) {
              return (mine ? r.n + "\u00d7 " : "") + r.item.name;
            },
            sub: function (r) {
              // Some names belong to several items with different materials.
              return names[r.item.name].length > 1
                ? r.item.id
                : r.part
                  ? cols.length
                    ? r.part.kind
                    : [r.part.size, window.DoglegParts.brief(r.part)].join(
                        " \u00b7 "
                      )
                  : "";
            },
            by: function (r) {
              return r.item.name;
            },
          },
          // A part says its kind under the name.
          !cols.length && {
            name: "Kind",
            text: function (r) {
              return r.item.kind;
            },
            by: function (r) {
              return r.item.kind;
            },
          },
        ]
          .concat(cols, [
            {
              name: "Comes back",
              cls: "wide",
              text: function (r) {
                return r.why
                  ? "Not known"
                  : planOf(r)
                      .lines.map(function (l) {
                        return l.part.name;
                      })
                      .join(", ");
              },
            },
            {
              name: "Materials sell for",
              number: true,
              text: function (r) {
                var p = planOf(r);
                return r.why ? "Unknown" : p.each ? money(p.each) : "No value";
              },
              by: function (r) {
                return r.why ? null : r.worth;
              },
              tone: function (r) {
                return !r.why && planOf(r).each ? "good" : "old";
              },
            },
            {
              name: "Sold whole",
              number: true,
              text: function (r) {
                var sale = past(r.item);
                return sale ? money(sale.price * r.n) : "";
              },
              by: function (r) {
                var sale = past(r.item);
                return sale ? sale.price * r.n : null;
              },
            },
          ])
          .filter(Boolean),
        detail: function (box, r) {
          breakdown(
            box,
            r.item,
            planOf(r),
            r.n,
            now,
            r.own,
            names[r.item.name].length > 1,
            r.why
          );
        },
      });
      more(rows.length);
    }
    // What the terminals the player opened had for sale, with the largest box
    // each good comes in. The game logs no price, so that is what players report.
    function drawStock(now) {
      var words = plain(search.value).split(" ").filter(Boolean),
        prices = {},
        rows = (state.stock || []).filter(function (s) {
          var text = plain(s.name + " " + s.place);
          return (
            (!systems.value || s.place.split(", ").pop() === systems.value) &&
            words.every(function (w) {
              return text.indexOf(w) >= 0;
            })
          );
        });
      problem.textContent = "";
      Object.keys(state.shops || {}).forEach(function (name) {
        prices[plain(name)] = state.shops[name];
      });
      function price(s) {
        var found = (prices[plain(s.name)] || []).filter(function (o) {
          var p = state.places[o.place];
          return p.name + ", " + p.system === s.place;
        })[0];
        return found ? found.price : null;
      }
      note.textContent = rows.length
        ? "Goods to buy at the terminals you have opened since July, as the game logged them. The last look at each counts. It may have changed since."
        : "Nothing found here.";
      list.textContent = "";
      window.DoglegTable.draw(list, {
        label: "For sale",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick goods for who buys them and what you sold them for.",
        redraw: draw,
        id: function (s) {
          return s.name + "|" + s.place;
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Goods",
            text: function (s) {
              return s.name;
            },
            by: function (s) {
              return s.name;
            },
          },
          {
            name: "Terminal",
            text: function (s) {
              return s.place;
            },
            by: function (s) {
              return s.place;
            },
          },
          {
            name: "Largest box",
            number: true,
            text: function (s) {
              return s.largest + " SCU";
            },
            by: function (s) {
              return s.largest;
            },
          },
          {
            name: "Price per SCU",
            number: true,
            text: function (s) {
              var p = price(s);
              return p ? money(p) : "Not reported";
            },
            by: price,
            tone: function (s) {
              return price(s) ? "" : "old";
            },
          },
          {
            name: "Seen",
            cls: "wide line",
            text: function (s) {
              return ago(now - s.at);
            },
            by: function (s) {
              return s.at;
            },
            down: true,
          },
        ],
        detail: function (box, s) {
          var good = state.goods.filter(function (g) {
            return plain(g.name) === plain(s.name);
          })[0];
          if (good)
            detail(
              box,
              good,
              buyers(good, state.places, systems.value, 1, now),
              1,
              now
            );
          else {
            add(box, "h3", "", s.name);
            add(box, "p", "", "No player reported who buys this.");
            own(box, s.name, now);
          }
        },
      });
      more(rows.length);
    }
    function draw() {
      if (!state || gone) return;
      window.DoglegTable.hold(hold, !!opened, function () {
        opened = "";
        draw();
      });
      options();
      buttons.forEach(function (b, i) {
        b.setAttribute("aria-pressed", String(KINDS[i][0] === kind));
      });
      buttons[2].style.display = state.sold.length ? "" : "none";
      buttons[3].style.display = (state.stock || []).length ? "" : "none";
      var now = state.now + (Date.now() - loaded);
      if (kind === "parts") return drawParts(now);
      amount.style.display = kind === "stock" ? "none" : "";
      if (kind === "stock") return drawStock(now);
      var n = scu(),
        words = plain(search.value).split(" ").filter(Boolean),
        sold = state.sold.map(plain),
        rows = [];
      problem.textContent =
        n == null
          ? "Type the amount in SCU as a number, such as 32."
          : state.refused
            ? "UEX did not accept the saved key. Prices work without one, so you can remove it with Set-UexKey.ps1 -Forget."
            : "";
      n = n || 1;
      state.goods.forEach(function (g) {
        var text = plain(g.name);
        // Searching looks through everything, whichever button is on.
        if (
          words.length
            ? !words.every(function (w) {
                return text.indexOf(w) >= 0;
              })
            : kind === "sold"
              ? sold.indexOf(text) < 0
              : kind && g.kind !== kind
        )
          return;
        var all = buyers(g, state.places, systems.value, n, now);
        if (all.length) rows.push({ good: g, all: all });
      });
      rows.sort(function (a, b) {
        return (
          a.all[0].old - b.all[0].old ||
          b.all[0].pays - a.all[0].pays ||
          (a.good.name < b.good.name ? -1 : 1)
        );
      });
      note.textContent = !state.at
        ? state.on
          ? state.failed
            ? "No prices yet. UEX could not be reached. Dogleg tries again in ten minutes."
            : "Getting prices for the first time."
          : "Prices are turned off in config.local.json."
        : (rows.length
            ? "What the best place pays for " + n + " SCU. "
            : "Nothing found here. ") +
          "List from " +
          ago(now - state.at) +
          (state.failed
            ? ". UEX could not be reached since, so this is the last copy."
            : ".");
      list.textContent = "";
      window.DoglegTable.draw(list, {
        label: "Prices",
        sort: sort,
        rows: rows,
        limit: limit,
        opened: opened,
        side: side,
        hint: "Pick goods for every place that buys them.",
        redraw: draw,
        id: function (r) {
          return r.good.name;
        },
        mark: function (r) {
          return r.all[0].old ? "" : "mine";
        },
        open: function (id) {
          opened = id;
          draw();
        },
        columns: [
          {
            name: "Goods",
            text: function (r) {
              return r.good.name;
            },
            by: function (r) {
              return r.good.name;
            },
          },
          {
            name: n === 1 ? "Best price" : "For " + n + " SCU",
            number: true,
            text: function (r) {
              return r.all[0].pays ? money(r.all[0].pays) : "No demand";
            },
            by: function (r) {
              return r.all[0].pays;
            },
            tone: function (r) {
              return r.all[0].old || !r.all[0].pays ? "old" : "good";
            },
          },
          {
            name: "Per SCU",
            number: true,
            text: function (r) {
              return money(r.all[0].price);
            },
            by: function (r) {
              return r.all[0].price;
            },
          },
          {
            name: "Best place",
            text: function (r) {
              return where(r.all[0].place);
            },
            by: function (r) {
              return where(r.all[0].place);
            },
          },
          {
            name: "Demand",
            text: function (r) {
              return demand(r.all[0]);
            },
          },
          {
            name: "Price from",
            cls: "line",
            text: function (r) {
              return (r.all[0].old ? "Old, " : "") + ago(now - r.all[0].at);
            },
            by: function (r) {
              return r.all[0].at;
            },
            down: true,
            tone: function (r) {
              return r.all[0].old ? "old" : "";
            },
          },
          {
            name: "Buyers",
            number: true,
            cls: "wide",
            text: function (r) {
              return String(r.all.length);
            },
            by: function (r) {
              return r.all.length;
            },
          },
        ],
        detail: function (box, r) {
          detail(box, r.good, r.all, n, now);
        },
      });
      more(rows.length);
    }
    function poll() {
      if (document.hidden) return;
      var own = kind === "parts" ? "&own=true" : "";
      request("/api/prices?seen=" + last + own, function (code, v) {
        if (gone) return;
        if (code === 200 && v) {
          loaded = Date.now();
          last = v.mark;
          state = v;
          draw();
        } else if (!state && code !== 204)
          note.textContent = "The list did not load. Trying again.";
      });
    }
    note.textContent = "Loading";
    poll();
    var timer = setInterval(poll, 5000);
    return function () {
      gone = true;
      window.DoglegTable.hold(hold, false);
      clearInterval(timer);
      clearTimeout(retry);
      root.textContent = "";
    };
  }
  window.DoglegPrices = { build: build, pieces: pieces, barred: barred };
})();

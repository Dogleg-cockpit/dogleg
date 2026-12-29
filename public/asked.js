// Plain ES5 for iOS 9 Safari.
//
// Asks on the iPad what a payment was for, as "What was this?" does under
// Earnings on the laptop. The gaming PC holds the questions, so an answer on
// one display closes it on the other. It never sends a command to the game.
(function () {
  "use strict";
  // What a ship can cost, as saved and as the button says it, in the order of
  // the game's own terminal.
  var INSURANCE = "Insurance",
    SERVICES = [
      ["Repair", "Repair"],
      ["Rearm", "Rearm"],
      ["Quantum refuel", "Quantum"],
      ["Hydrogen refuel", "Hydrogen"],
      [INSURANCE, INSURANCE],
    ],
    MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
    STORE = "dd.asked";
  function whole(n) {
    return String(Math.round(n)).replace(/\B(?=(\d{3})+$)/g, ",");
  }
  function two(n) {
    return (n < 10 ? "0" : "") + n;
  }
  function when(at) {
    var d = new Date(at),
      time = two(d.getHours()) + ":" + two(d.getMinutes());
    return d.toDateString() === new Date().toDateString()
      ? time
      : d.getDate() + " " + MONTHS[d.getMonth()] + " " + time;
  }
  function piece(parent, kind, name, text) {
    var e = document.createElement(kind);
    e.className = name;
    e.textContent = text;
    parent.appendChild(e);
    return e;
  }
  function button(parent, name, text, run) {
    var b = piece(parent, "button", name, text);
    b.type = "button";
    b.onclick = run;
    return b;
  }
  // One more or one less. A claim is paid on its own.
  function toggle(what, w) {
    var rest = what.filter(function (x) {
      return x !== w && (w === INSURANCE ? false : x !== INSURANCE);
    });
    return what.indexOf(w) < 0 ? rest.concat(w) : rest;
  }
  // box: the popup. wallet: the balance, which counts the open questions and
  // opens them. request: the page's own. place(box): put it below the buttons.
  // menu(picked): the list of every page. picked() puts the question aside, so
  // it does not cover the page just chosen.
  // Returns update(alarm), to call with each frame. A payment comes up
  // wherever the player is, but waits while an alarm in flight needs the keys.
  window.DoglegAsked = function (box, wallet, request, place, menu) {
    var data = { open: [], ships: [], jobs: [] },
      picks = {},
      aside = 0,
      wanted = false,
      alarm = false,
      opened = 0,
      fees = false,
      busy = false,
      problem = "",
      turn = 0,
      drawn = "",
      timer,
      badge = piece(wallet, "u", "", "");
    badge.hidden = true;
    // A reload must not bring back what was put aside.
    try {
      aside = Number(localStorage.getItem(STORE)) || 0;
    } catch (e) {}
    // Oldest first, so a new payment never moves the one being answered.
    function list() {
      if (!wanted && alarm) return [];
      return data.open
        .filter(function (c) {
          return wanted || (c.ask && c.at > aside);
        })
        .reverse();
    }
    function later() {
      // Only what was shown. One that just came in still has to come up.
      list().forEach(function (c) {
        aside = Math.max(aside, c.at);
      });
      try {
        localStorage.setItem(STORE, String(aside));
      } catch (e) {}
      wanted = false;
      fees = false;
      problem = "";
      draw();
    }
    function send(body) {
      if (busy) return;
      busy = true;
      turn++;
      problem = "";
      draw();
      request("/api/spending", JSON.stringify(body), function (code) {
        busy = false;
        turn++;
        if (code === 200) {
          fees = false;
          delete picks[body.at];
          data.open = data.open.filter(function (c) {
            return c.at !== body.at;
          });
        } else if (code !== 404)
          // A 404 is one the other display or the game log already answered.
          problem =
            code === 403
              ? "Pair this display for controls to answer."
              : "Not saved. Check the connection.";
        draw();
        load();
      });
    }
    function draw() {
      var all = list(),
        c = all[0],
        pick,
        row,
        key;
      badge.hidden = !data.open.length;
      badge.textContent = data.open.length ? data.open.length + "?" : "";
      wallet.className = "wallet" + (data.open.length ? " asks" : "");
      if (c && box.hidden && !wanted) opened = Date.now();
      box.hidden = !c;
      if (!c) {
        wanted = false;
        drawn = "";
        return;
      }
      place(box);
      pick = picks[c.at] || {
        id: c["class"],
        what: c.claim ? [INSURANCE] : [],
      };
      key = JSON.stringify([c, all.length, pick, data, fees, busy, problem]);
      // An open list of ships would close when drawn again.
      if (key === drawn) return;
      drawn = key;
      function choose(next) {
        picks[c.at] = next;
        draw();
      }
      box.textContent = "";
      row = piece(box, "div", "check-head", "");
      piece(row, "b", "", "What was this payment for?");
      if (all.length > 1) piece(row, "em", "", "1 of " + all.length);
      button(row, "later", "All pages", function () {
        menu(later);
      });
      button(row, "later", "Later", later);
      row = piece(box, "div", "asked-cost", "");
      piece(row, "strong", "", "\u2212" + whole(c.amount));
      piece(
        row,
        "small",
        "",
        "aUEC \u00b7 " +
          when(c.at) +
          (c.claim ? " \u00b7 insurance claim in the log" : "")
      );
      var ship = piece(row, "select", "", "");
      ship.setAttribute("aria-label", "Ship");
      if (!pick.id) piece(ship, "option", "", "Which ship?").value = "";
      data.ships.forEach(function (s) {
        piece(ship, "option", "", s[0]).value = s[1];
      });
      ship.value = pick.id;
      ship.disabled = busy;
      ship.onchange = function () {
        choose({ id: ship.value, what: pick.what });
      };
      row = piece(box, "div", "asked-what", "");
      SERVICES.forEach(function (s) {
        var b = button(row, "", s[1], function () {
          choose({ id: pick.id, what: toggle(pick.what, s[0]) });
        });
        b.setAttribute("aria-pressed", String(pick.what.indexOf(s[0]) >= 0));
        b.disabled = busy;
      });
      button(row, "save", busy ? "Saving" : "Save", function () {
        send({ at: c.at, for: "service", class: pick.id, what: pick.what });
      }).disabled = busy || !pick.id || !pick.what.length;
      row = piece(box, "div", "asked-other", "");
      if (fees) {
        piece(row, "span", "", "Refinery fee for");
        data.jobs.forEach(function (j) {
          button(row, "", j.work + " \u00b7 " + when(j.start), function () {
            send({ at: c.at, for: "refinery", job: j.id });
          }).disabled = busy;
        });
        button(row, "", "No job", function () {
          send({ at: c.at, for: "refinery" });
        }).disabled = busy;
      } else {
        piece(row, "span", "", "Not for a ship?");
        button(row, "", "Refinery fee", function () {
          if (data.jobs.length) {
            fees = true;
            draw();
          } else send({ at: c.at, for: "refinery" });
        }).disabled = busy;
        button(row, "", "Something else", function () {
          send({ at: c.at, for: "other" });
        }).disabled = busy;
      }
      if (problem) piece(box, "p", "", problem);
    }
    function load() {
      clearTimeout(timer);
      timer = setTimeout(load, 2000);
      if (document.hidden || busy) return;
      var mine = turn;
      request("/api/spending", null, function (code, body) {
        // An answer from before a save would put the question back.
        if (mine !== turn) return;
        if (code === 200) {
          try {
            data = JSON.parse(body);
          } catch (ignore) {}
        } else if (code === 401 || code === 403) {
          // A view-only display has no part in this.
          data = { open: [], ships: [], jobs: [] };
          clearTimeout(timer);
          timer = setTimeout(load, 30000);
        }
        draw();
      });
    }
    wallet.addEventListener("click", function () {
      if (!data.open.length) return menu();
      // A tap meant for the count, just as the popup came up, must not put it
      // aside.
      if (!box.hidden && Date.now() - opened < 1500) return;
      if (!box.hidden) return later();
      wanted = true;
      draw();
    });
    load();
    return function (red) {
      if (red === alarm) return;
      alarm = red;
      draw();
    };
  };
})();

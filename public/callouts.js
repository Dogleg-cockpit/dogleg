// Plain ES5 for iOS 9 Safari, shared by the laptop and the iPad.
//
// Turns the changes between two telemetry frames into short lines for the
// flight log: "Gear down", "Front shield low", "Arrived · Levski". It only
// reads what the game reports and never sends a command. Each rule fires on
// a change, not on a level, so a steady reading says nothing.
(function () {
  "use strict";
  var faceNames = ["Front", "Back", "Left", "Right"],
    modes = ["", "NAV mode", "SCM mode", "Stealth mode"],
    seats = {
      5: "Missile mode",
      6: "Scan mode",
      7: "Mining mode",
      8: "Quantum navigation",
      9: "Refuel mode",
      11: "Salvage mode",
    },
    drugs = ["Clear", "Mild", "Intoxicated", "Overdosed"],
    faults = [
      ["power", "Power fault"],
      ["cooling", "Cooling fault"],
      ["thrusters", "Thruster fault"],
      ["shields", "Shield system fault"],
      ["weapons", "Weapon fault"],
      ["radar", "Radar fault"],
      ["drive", "Quantum drive fault"],
    ];
  function known(n) {
    return typeof n === "number" && isFinite(n);
  }
  function grouped(n) {
    return String(Math.round(Math.abs(n))).replace(
      /\B(?=(\d{3})+(?!\d))/g,
      ","
    );
  }
  function lit(n) {
    return n >= 3 && n <= 6;
  }
  function major(n) {
    return n === 5 || n === 6;
  }
  function last(place) {
    var parts = String(place || "").split(" / ");
    return parts[parts.length - 1];
  }
  function foot(d) {
    return d.movement === "On foot" || d.movement === "EVA";
  }
  // True when a level fell through a mark between two frames.
  function fell(before, now, mark) {
    return known(before) && known(now) && before >= mark && now < mark;
  }
  window.DoglegCallouts = function (limit) {
    var prev = null,
      log = [],
      quietUntil = {},
      peak = 0,
      shieldsLow = false,
      serial = 0;
    limit = limit || 40;
    function feed(d, at) {
      var out = [];
      at = at || Date.now();
      // tone: info, good, warn or danger. say: the spoken form, if any.
      function add(text, tone, kind, say, key, wait) {
        key = key || text;
        if (quietUntil[key] > at) return;
        quietUntil[key] = at + (wait || 3000);
        var entry = {
          id: ++serial,
          at: at,
          text: text,
          tone: tone || "info",
          kind: kind || "ship",
          say: say || "",
        };
        out.push(entry);
        log.unshift(entry);
        if (log.length > limit) log.length = limit;
      }
      if (!d) {
        prev = null;
        return out;
      }
      var p = prev;
      prev = d;
      // The first frame after a gap is the baseline, not a change.
      if (!p) return out;
      var walking = foot(d),
        walked = foot(p),
        w = d.warnings || {},
        pw = p.warnings || {},
        quiet = d.quiet || {},
        i;

      // Where the pilot is.
      if (!walking && d.ship && d.ship !== p.ship)
        add("Aboard " + d.ship, "good", "ship", "Welcome aboard", "aboard");
      if (walking && !walked && p.ship)
        add(
          d.movement === "EVA" ? "EVA · left " + p.ship : "Left " + p.ship,
          d.movement === "EVA" ? "warn" : "info",
          "suit",
          d.movement === "EVA" ? "E V A" : ""
        );
      else if (walking && walked && d.movement !== p.movement)
        add(
          d.movement === "EVA" ? "EVA" : "Back on foot",
          d.movement === "EVA" ? "warn" : "info",
          "suit",
          d.movement === "EVA" ? "E V A" : ""
        );
      if (d.location && p.location && last(d.location) !== last(p.location))
        add("Now at " + last(d.location), "info", "nav", "", "place", 5000);
      if (d.armistice === true && p.armistice === false)
        add("Entering armistice zone", "good", "law", "Armistice zone");
      if (d.armistice === false && p.armistice === true)
        add("Leaving armistice zone", "warn", "law", "Leaving armistice");
      if (d.jurisdiction && p.jurisdiction && d.jurisdiction !== p.jurisdiction)
        add("Jurisdiction · " + d.jurisdiction, "info", "law");
      if (known(d.crimeStat) && known(p.crimeStat)) {
        if (d.crimeStat > p.crimeStat)
          add(
            "CrimeStat " + d.crimeStat,
            "danger",
            "law",
            "Crime stat " + d.crimeStat
          );
        else if (d.crimeStat < p.crimeStat)
          add(
            d.crimeStat ? "CrimeStat " + d.crimeStat : "CrimeStat cleared",
            "good",
            "law"
          );
      }

      // Money and the tracked mission.
      if (known(d.balance) && known(p.balance) && d.balance !== p.balance) {
        var delta = d.balance - p.balance;
        add(
          (delta > 0 ? "+" : "−") + grouped(delta) + " aUEC",
          delta > 0 ? "good" : "info",
          "pay",
          delta > 0 ? "Payment received" : "",
          "pay" + d.balance,
          1
        );
      }
      if (d.mission !== p.mission) {
        if (d.mission)
          add("Tracking · " + d.mission, "info", "mission", "", "mission");
        else if (p.mission) add("No mission tracked", "info", "mission");
      } else if (d.mission && d.objective && d.objective !== p.objective)
        add(
          "Objective · " + d.objective,
          "info",
          "mission",
          "New objective",
          "objective"
        );

      if (!walking) {
        // Flight state.
        if (d.mode && p.mode && d.mode !== p.mode && modes[d.mode])
          add(modes[d.mode], "info", "nav", modes[d.mode], "mode");
        if (d.operator !== p.operator && seats[d.operator] && d.ship === p.ship)
          add(seats[d.operator], "info", "nav", "", "operator");
        if (d.gear !== p.gear && p.gear) {
          if (d.gear === 3) add("Gear down", "good", "ship", "Gear down");
          if (d.gear === 1) add("Gear up", "info", "ship", "Gear up");
        }
        if (d.vtol !== p.vtol && p.vtol) {
          if (d.vtol === 3) add("VTOL on", "info", "ship");
          if (d.vtol === 1) add("VTOL off", "info", "ship");
        }
        if (d.ship === p.ship) {
          if (d.landed === true && p.landed === false)
            add("Touchdown", "good", "ship", "Touchdown", "landed", 5000);
          if (d.landed === false && p.landed === true)
            add("Airborne", "info", "ship", "", "landed", 5000);
          if (d.coupled === false && p.coupled === true)
            add("Decoupled", "info", "ship");
          if (d.coupled === true && p.coupled === false)
            add("Coupled", "info", "ship");
          if (d.safe === false && p.safe === true)
            add("G-safe off", "warn", "ship");
          if (d.preset && p.preset && d.preset !== p.preset)
            add("Weapon group · " + d.preset, "info", "combat");
        }
        if (d.boostCritical === true && p.boostCritical === false)
          add("Boost depleted", "warn", "ship", "", "boost", 8000);

        // Quantum travel.
        if (d.jumpState !== p.jumpState && p.jumpState != null) {
          var goal = d.dest || d.aim,
            to = goal ? " · " + goal : "";
          if (d.jumpState === 3)
            add("Quantum drive spooling" + to, "info", "nav", "Spooling");
          if (d.jumpState === 4)
            add("Quantum travel" + to, "info", "nav", "Quantum travel");
          if (
            p.jumpState === 4 &&
            (d.jumpState === 5 || d.jumpState === 2) &&
            // A planned early exit is no arrival. Its own line follows.
            !(d.exit && d.exit.state === "done")
          )
            add(
              "Arrived" + (p.dest ? " · " + p.dest : ""),
              "good",
              "nav",
              "Arrival"
            );
          if (p.jumpState === 3 && (d.jumpState === 2 || d.jumpState === 1))
            add("Quantum spool cancelled", "info", "nav");
        }
        if (
          d.exit &&
          d.exit.state === "done" &&
          (!p.exit || p.exit.at !== d.exit.at)
        )
          add(d.exit.text, d.exit.good ? "good" : "warn", "nav");
        if (d.jumpState === 4 && fell(p.eta, d.eta, 30))
          add(
            "Arrival in 30 seconds",
            "info",
            "nav",
            "Thirty seconds",
            "eta",
            20000
          );

        // Shields, unless the flight mode has put them away.
        var faces = d.faces || [],
          before = p.faces || [];
        if (!quiet.shield && faces.length === before.length) {
          for (i = 0; i < faces.length; i++) {
            var name =
              faces.length === 1
                ? "Shield"
                : (faceNames[i] || "Face " + (i + 1)) + " shield";
            if (fell(before[i], faces[i], 0.01))
              add(name + " down", "danger", "combat", name + " down");
            else if (fell(before[i], faces[i], 0.25))
              add(name + " low", "warn", "combat", name + " low");
          }
          if (known(d.shield)) {
            if (d.shield < 0.5) shieldsLow = true;
            if (shieldsLow && d.shield >= 0.95) {
              shieldsLow = false;
              add("Shields restored", "good", "combat", "", "restored", 10000);
            }
          }
        }

        // Hull and fuel.
        // Lowest first, so a fall through two marks reports the lower one.
        var marks = [0.1, 0.25, 0.5, 0.75];
        for (i = 0; i < marks.length; i++)
          if (fell(p.health, d.health, marks[i])) {
            add(
              "Hull " + Math.round(marks[i] * 100) + "%",
              marks[i] <= 0.25 ? "danger" : "warn",
              "combat",
              "Hull " + Math.round(marks[i] * 100) + " percent",
              "hull"
            );
            break;
          }
        if (fell(p.h2, d.h2, 0.1))
          add("Hydrogen 10%", "danger", "ship", "Hydrogen critical");
        else if (fell(p.h2, d.h2, 0.25))
          add("Hydrogen 25%", "warn", "ship", "Hydrogen low");
        if (fell(p.qt, d.qt, 0.25))
          add("Quantum fuel 25%", "warn", "ship", "Quantum fuel low");

        // Warning lights.
        if (lit(w.missile) && !lit(pw.missile))
          add(
            "Missile warning",
            "danger",
            "combat",
            "Missile",
            "missile",
            4000
          );
        if (lit(w.hit) && !lit(pw.hit))
          add("Impact warning", "danger", "combat", "Taking hits", "hit", 8000);
        if (lit(w.proximity) && !lit(pw.proximity))
          add("Proximity warning", "warn", "ship", "", "proximity", 10000);
        for (i = 0; i < faults.length; i++) {
          var light = faults[i][0];
          if (major(w[light]) && !major(pw[light]) && !quiet[light])
            add(
              faults[i][1] +
                (light === "weapons" && d.weaponIssue
                  ? " · " + d.weaponIssue.text
                  : ""),
              "danger",
              "ship",
              faults[i][1],
              light,
              15000
            );
        }

        // The hardest pull, reported once it is over.
        if (known(d.g)) {
          if (Math.abs(d.g) >= 6) peak = Math.max(peak, Math.abs(d.g));
          else if (peak && Math.abs(d.g) < 5) {
            add("Pulled " + peak.toFixed(1) + " G", "warn", "ship", "", "g", 1);
            peak = 0;
          }
        }

        // Close to the ground. Radar altitude is the height above terrain.
        if (
          d.landed === false &&
          known(d.radar) &&
          known(d.climb) &&
          d.radar > 0
        ) {
          if (d.radar < 1500 && d.climb < -20 && d.radar / -d.climb < 6)
            add(
              "Sink rate · " + Math.round(d.radar) + " m",
              "danger",
              "ship",
              "Sink rate",
              "sink",
              6000
            );
          else if (
            d.vehicleType === 1 &&
            d.gear === 1 &&
            d.radar < 120 &&
            d.climb < -1 &&
            known(d.speed) &&
            d.speed < 120
          )
            add(
              "Gear is up · " + Math.round(d.radar) + " m",
              "warn",
              "ship",
              "Check gear",
              "gear-check",
              30000
            );
        }
      } else {
        // The suit.
        if (fell(p.oxygen, d.oxygen, 0.8))
          add("Blood oxygen low", "danger", "suit", "Oxygen low", "o2", 15000);
        if (fell(p.vitalHealth, d.vitalHealth, 0.01))
          add("Incapacitated", "danger", "suit", "", "health");
        else if (fell(p.vitalHealth, d.vitalHealth, 0.25))
          add("Health critical", "danger", "suit", "Health critical", "health");
        else if (fell(p.vitalHealth, d.vitalHealth, 0.5))
          add("Health 50%", "warn", "suit", "", "health");
        if (d.breathable === false && p.breathable === true)
          add("Atmosphere not breathable", "warn", "suit", "Check helmet");
        if (d.breathable === true && p.breathable === false)
          add("Breathable atmosphere", "good", "suit");
        if (fell(p.hydration, d.hydration, 0.25))
          add("Hydration low", "warn", "suit", "", "water", 60000);
        if (fell(p.nutrition, d.nutrition, 0.25))
          add("Nutrition low", "warn", "suit", "", "food", 60000);
        if (known(d.radiation) && known(p.radiation)) {
          if (d.radiation > 0 && p.radiation <= 0)
            add(
              "Radiation detected",
              "warn",
              "suit",
              "Radiation",
              "rad",
              15000
            );
          if (d.radiation <= 0 && p.radiation > 0)
            add("Radiation clear", "good", "suit", "", "rad-clear", 15000);
        }
        if (
          known(d.intoxication) &&
          known(p.intoxication) &&
          d.intoxication > p.intoxication
        )
          add(
            "Drug level · " + (drugs[d.intoxication] || d.intoxication),
            "warn",
            "suit"
          );
      }
      return out;
    }
    return {
      feed: feed,
      log: log,
      // Wall-clock time of an entry, as the footer clock shows it.
      time: function (entry) {
        var t = new Date(entry.at),
          two = function (n) {
            return (n < 10 ? "0" : "") + n;
          };
        return (
          two(t.getHours()) +
          ":" +
          two(t.getMinutes()) +
          ":" +
          two(t.getSeconds())
        );
      },
    };
  };
})();

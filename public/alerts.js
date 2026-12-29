// ES5. The tablet never changes telemetry or submits a command from an alert.
(function () {
  "use strict";
  window.AlertStrip = function (root, cancelPress) {
    var slots = [],
      clock = 0,
      lastFrame,
      expiry,
      options = window.AlertOptions,
      rule = options.rule;
    var cover = document.getElementById("health-panel"),
      dismissed = {},
      current = "",
      lastTest = "",
      touchKey = "";
    function minimize(e) {
      e.preventDefault();
      e.stopPropagation();
      if (!current || (e.type === "touchend" && touchKey !== current)) return;
      dismissed[current] = true;
      current = "";
      cover.hidden = true;
    }
    cover.ontouchstart = function (e) {
      e.preventDefault();
      touchKey = current;
    };
    cover.ontouchend = cover.onclick = minimize;
    function panel(m) {
      if (!m) {
        current = "";
        cover.hidden = true;
        return;
      }
      if (current !== m.key) cancelPress();
      current = m.key;
      var loss = 1 - Math.min(1, m.percent / m.setting.limit);
      cover.style.height = 19 + 70 * loss + "%";
      cover.firstElementChild.textContent = m.text;
      cover.style.fontSize = 4 + 7 * loss + "vh";
      options.paint(cover, m.setting.color);
      cover.hidden = false;
    }
    function draw(f) {
      if (!options.ready()) return;
      var d = f.data || {},
        w = d.warnings || {},
        // Warnings the flight mode explains, decided on the gaming PC.
        quiet = d.quiet || {},
        messages = [],
        panels = [],
        test = f.alertTest,
        foot = d.movement === "On foot" || d.movement === "EVA";
      function warn(k) {
        return w[k] >= 3 && w[k] <= 6 && !quiet[k] && rule(k).enabled;
      }
      function low(k, n) {
        var r = rule(k);
        return (
          r.enabled && typeof n === "number" && n >= 0 && n <= r.limit / 100
        );
      }
      function pct(n) {
        return Math.round(n * 100) + "%";
      }
      function add(key, text, critical, percent, isTest) {
        var r = rule(key);
        if (!isTest && !r.enabled) return;
        var m = {
          key: isTest ? "test" : key,
          text: (isTest ? "TEST · " : "") + text,
          critical: critical,
          setting: r,
          percent: percent,
        };
        if (r.expand && typeof percent === "number" && !dismissed[m.key])
          panels.push(m);
        messages.push(m);
      }
      function health(k, value, label) {
        if (low(k, value))
          add(k, "♥ " + label + " " + pct(value), true, value * 100);
        else if (typeof value === "number" || !rule(k).enabled)
          delete dismissed[k];
      }
      if (f.sequence !== lastFrame) {
        lastFrame = f.sequence;
        clock = Date.now();
      }
      clearTimeout(expiry);
      if (f.data || test)
        expiry = setTimeout(function () {
          draw({});
        }, 2600);
      if (
        f.data &&
        Date.now() - clock < 2500 &&
        ["Connected", "On foot", "EVA"].indexOf(f.status) >= 0
      ) {
        health("personal", d.vitalHealth, "HEALTH");
        if (low("oxygen", d.oxygen)) add("oxygen", "O₂ " + pct(d.oxygen), true);
        if (!foot) {
          // Under fire means a hit or missile warning in the last 30 seconds.
          // The seat's operator mode is no sign of a fight.
          var combat = d.underFire === true && rule("combat").enabled;
          health("hull", d.health, "HULL");
          if (!low("hull", d.health) && combat)
            add(
              "combat",
              "♥ COMBAT" +
                (typeof d.health === "number" ? " " + pct(d.health) : ""),
              false
            );
          ["missile", "hit", "proximity"].forEach(function (k) {
            if (warn(k)) add(k, "⚠ " + options.def(k).label, true);
          });
          if (d.landed === false) {
            var faces = d.faces || [],
              weak = -1;
            for (var i = 0; i < faces.length; i++)
              if (
                (low("face", faces[i]) || low("critical", faces[i])) &&
                (weak < 0 || faces[i] < faces[weak])
              )
                weak = i;
            var side =
              weak >= 0 && [2, 4].indexOf(faces.length) >= 0
                ? ["FRONT", "BACK", "LEFT", "RIGHT"][weak]
                : "SHIELD";
            var value = weak >= 0 ? faces[weak] : d.shield;
            if (
              low("critical", d.shield) &&
              (!low("critical", value) || d.shield < value)
            ) {
              value = d.shield;
              side = "SHIELD";
            }
            if (quiet.shield) {
              // Shields are down by design in NAV mode and quantum travel.
            } else if (low("critical", value))
              add("critical", "⬡ " + side + " " + pct(value), true);
            else if (weak >= 0)
              add("face", "⬡ " + side + " " + pct(value), false);
            else if (low("shield", d.shield))
              add("shield", "⬡ SHIELD " + pct(d.shield), false);
            if (low("h2", d.h2)) add("h2", "H₂ " + pct(d.h2), true);
            if (low("qt", d.qt)) add("qt", "QT " + pct(d.qt), false);
            if (d.boostCritical) add("boost", "BOOST LIMIT", false);
          }
          [
            "shields",
            "power",
            "cooling",
            "thrusters",
            "weapons",
            "radar",
            "drive",
          ].forEach(function (k) {
            if (warn(k))
              add(
                k,
                "! " +
                  options.def(k).label +
                  (k === "weapons" && d.weaponIssue
                    ? " " + d.weaponIssue.short
                    : ""),
                w[k] >= 5
              );
          });
        } else delete dismissed.hull;
      }
      if (test && options.def(test.id)) {
        if (test.run !== lastTest) {
          delete dismissed.test;
          lastTest = test.run;
        }
        var def = options.def(test.id);
        add(
          test.id,
          def.label + (def.limit === null ? "" : " " + test.percent + "%"),
          false,
          test.percent,
          true
        );
      }
      panels.sort(function (a, b) {
        if (a.key === "test") return 1;
        if (b.key === "test") return -1;
        return a.percent / a.setting.limit - b.percent / b.setting.limit;
      });
      panel(panels[0]);
      var ordered = messages
        .filter(function (m) {
          return m.critical;
        })
        .concat(
          messages.filter(function (m) {
            return !m.critical;
          })
        );
      var count = Math.min(4, ordered.length);
      while (slots.length > count) root.removeChild(slots.pop());
      for (var j = 0; j < count; j++) {
        var m = ordered[j],
          extra = "";
        if (j === 3 && ordered.length > 4) {
          m =
            ordered[3 + (Math.floor(Date.now() / 2200) % (ordered.length - 3))];
          extra = " +" + (ordered.length - 4);
        }
        var s = slots[j];
        if (!s) {
          s = document.createElement("b");
          root.appendChild(s);
          slots.push(s);
        }
        s.className = m.critical ? "critical" : "caution";
        options.paint(s, m.setting.color);
        if (s.textContent !== m.text + extra) s.textContent = m.text + extra;
      }
    }
    return draw;
  };
})();

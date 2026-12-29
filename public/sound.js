// Plain ES5 for iOS 9 Safari. Speaks the flight log's lines from the iPad.
//
// Safari there starts silent after every page load and allows sound only once
// the page is tapped. Its speech engine wants a tap for every line, so the
// lines are recorded clips (scripts/voice.mjs) played through Web Audio, which
// one tap unlocks until the page reloads or iOS takes the sound away.
(function () {
  "use strict";
  var lines = [
    "Sound on",
    "Welcome aboard",
    "E V A",
    "Armistice zone",
    "Leaving armistice",
    "Crime stat 1",
    "Crime stat 2",
    "Crime stat 3",
    "Crime stat 4",
    "Crime stat 5",
    "Payment received",
    "New objective",
    "NAV mode",
    "SCM mode",
    "Stealth mode",
    "Gear down",
    "Gear up",
    "Touchdown",
    "Spooling",
    "Quantum travel",
    "Arrival",
    "Thirty seconds",
    "Shield down",
    "Shield low",
    "Front shield down",
    "Front shield low",
    "Back shield down",
    "Back shield low",
    "Left shield down",
    "Left shield low",
    "Right shield down",
    "Right shield low",
    "Hull 75 percent",
    "Hull 50 percent",
    "Hull 25 percent",
    "Hull 10 percent",
    "Hydrogen critical",
    "Hydrogen low",
    "Quantum fuel low",
    "Missile",
    "Taking hits",
    "Power fault",
    "Cooling fault",
    "Thruster fault",
    "Shield system fault",
    "Weapon fault",
    "Radar fault",
    "Quantum drive fault",
    "Sink rate",
    "Check gear",
    "Oxygen low",
    "Health critical",
    "Check helmet",
    "Radiation",
    "Exit in ten",
    "Three",
    "Two",
    "One",
    "Exit now",
  ];
  function file(say) {
    return say.toLowerCase().replace(/ /g, "-") + ".wav";
  }
  // A second of silence as a WAV address, for the loop below.
  function silence() {
    var rate = 22050,
      bytes = "",
      n;
    function int(value, size) {
      var out = "";
      while (size--) {
        out += String.fromCharCode(value & 255);
        value = value >> 8;
      }
      return out;
    }
    for (n = 0; n < rate; n++) bytes += "\x80";
    return (
      "data:audio/wav;base64," +
      btoa(
        "RIFF" +
          int(36 + rate, 4) +
          "WAVEfmt " +
          int(16, 4) +
          int(1, 2) +
          int(1, 2) +
          int(rate, 4) +
          int(rate, 4) +
          int(1, 2) +
          int(8, 2) +
          "data" +
          int(rate, 4) +
          bytes
      )
    );
  }
  // changed(state) is called with "off", "on" or "wait": on, but silent until
  // the page is tapped. told(played, detail) reports once, after the switch is
  // turned on, whether the first line really ran.
  function create(changed, told) {
    var Context = window.AudioContext || window.webkitAudioContext,
      on = false,
      ctx = null,
      clips = {},
      loading = false,
      playing = null,
      waiting = null,
      hello = 0,
      woke = 0,
      tries = 0,
      clockAt = 0,
      movedAt = 0,
      shown = "",
      loop = null,
      fault = "",
      loaded = 0,
      asked = 0;
    if (!Context) return null;
    try {
      on = localStorage.getItem("dd.sound") === "on";
    } catch (ignore) {}

    // iOS mutes Web Audio with the iPad's mute switch, but not an audio
    // element. While one plays, even a silent one, Web Audio is heard too.
    function hold() {
      if (!loop) {
        loop = document.createElement("audio");
        loop.setAttribute("x-webkit-airplay", "deny");
        loop.loop = true;
        loop.src = silence();
      }
      if (!loop.paused) return;
      var job = loop.play();
      if (job && job.then)
        job.then(null, function (e) {
          fault = "loop " + e.name;
        });
    }
    function detail() {
      return [
        "audio " + (ctx ? ctx.state || "unknown" : "missing"),
        "clock " + (ctx ? ctx.currentTime.toFixed(1) : "0") + " s",
        "lines " + loaded + "/" + lines.length,
        "loop " +
          (!loop
            ? "missing"
            : loop.error
              ? "error " + loop.error.code
              : loop.paused
                ? "stopped"
                : "at " + loop.currentTime.toFixed(1) + " s"),
        fault,
      ]
        .join(" \u00b7 ")
        .replace(/ \u00b7 $/, "");
    }
    function tell(played) {
      if (!asked) return;
      asked = 0;
      told(played, detail());
    }

    function open() {
      try {
        ctx = new Context();
      } catch (e) {
        ctx = null;
        fault = String(e.message || e);
      }
      clockAt = 0;
      movedAt = 0;
    }
    function shut() {
      stop();
      if (ctx && ctx.close) {
        try {
          var closing = ctx.close();
          if (closing && closing.then) closing.then(null, function () {});
        } catch (ignore) {}
      }
      ctx = null;
    }
    // iOS can claim to be running while nothing plays, so the clock of the
    // audio system has to move as well.
    function awake() {
      if (!ctx || (ctx.state && ctx.state !== "running")) return false;
      if (ctx.currentTime !== clockAt) {
        clockAt = ctx.currentTime;
        movedAt = Date.now();
      }
      return clockAt > 0 && Date.now() - movedAt < 1500;
    }
    function show() {
      var state = !on ? "off" : awake() ? "on" : "wait";
      if (state === "on") {
        tries = 0;
        // The tap that brought the sound back is answered out loud.
        // It waits a moment for iOS to let go of the mute switch.
        if (
          hello &&
          clips["Sound on"] &&
          (Date.now() - hello > 450 || Date.now() < hello)
        ) {
          if (Date.now() - hello < 6000 && !playing) play("Sound on", false);
          hello = 0;
        }
      }
      if (asked && Date.now() - asked > 7000) tell(false);
      if (state === shown) return;
      shown = state;
      changed(state);
    }

    // One clip after another, so an old iPad never decodes a pile at once.
    function load() {
      if (loading || !on) return;
      loading = true;
      var n = 0;
      function next() {
        while (n < lines.length && clips[lines[n]]) n++;
        if (!on || !ctx || n >= lines.length) {
          loading = false;
          return;
        }
        var say = lines[n++],
          x = new XMLHttpRequest();
        x.open("GET", "/voice/" + file(say), true);
        x.responseType = "arraybuffer";
        x.timeout = 8000;
        x.onload = function () {
          if (x.status !== 200) fault = "line file " + x.status;
          if (x.status !== 200 || !ctx) return next();
          try {
            var job = ctx.decodeAudioData(
              x.response,
              function (buffer) {
                clips[say] = buffer;
                loaded++;
                show();
                next();
              },
              function () {
                fault = "line not decoded";
                next();
              }
            );
            // Newer browsers also return a promise. The callbacks do the work.
            if (job && job.then) job.then(null, function () {});
          } catch (e) {
            fault = String(e.message || e);
            next();
          }
        };
        x.onerror = x.ontimeout = function () {
          fault = "line file not loaded";
          next();
        };
        x.send();
      }
      next();
    }

    function stop() {
      var old = playing;
      playing = waiting = null;
      if (!old) return;
      old.onended = null;
      try {
        old.stop(0);
      } catch (ignore) {}
    }
    function start(node) {
      playing = node;
      node.onended = function () {
        if (playing !== node) return;
        playing = null;
        tell(true);
        var say = waiting;
        waiting = null;
        if (say) play(say, false);
      };
      node.start(0);
    }
    // A danger line cuts in. Anything else waits its turn and is dropped if a
    // line is already waiting, as on the laptop.
    function play(say, urgent) {
      if (!on || !awake()) return;
      if (urgent) stop();
      else if (playing) {
        if (!waiting) waiting = say;
        return;
      }
      var node;
      if (clips[say]) {
        node = ctx.createBufferSource();
        node.buffer = clips[say];
        node.connect(ctx.destination);
        start(node);
        return;
      }
      // No clip yet, or none for this line: a tone, never silence.
      var gain = ctx.createGain();
      gain.gain.value = 0.3;
      gain.connect(ctx.destination);
      node = ctx.createOscillator();
      node.frequency.value = urgent ? 988 : 660;
      node.connect(gain);
      start(node);
      node.stop(ctx.currentTime + (urgent ? 0.6 : 0.25));
      load();
    }

    // Only works inside a tap. A second try starts over with a new audio
    // system, because iOS sometimes never resumes the old one.
    function wake() {
      hold();
      if (tries > 0) shut();
      tries++;
      if (!ctx) open();
      if (!ctx) return;
      if (ctx.resume) {
        var job = ctx.resume();
        if (job && job.then) job.then(show, function () {});
      }
      var node = ctx.createBufferSource();
      node.buffer = ctx.createBuffer(1, 1, 22050);
      node.connect(ctx.destination);
      node.start(0);
      hello = Date.now();
      load();
      setTimeout(show, 150);
    }
    // Any tap on the page brings the sound back, a key press included. iOS 9
    // accepts the end of a touch for this, not its start.
    function tapped() {
      // iOS stops the loop when it takes the sound away.
      if (on && loop && loop.paused) hold();
      if (!on || awake() || Date.now() - woke < 700) return;
      woke = Date.now();
      wake();
    }
    document.addEventListener("touchend", tapped, true);
    document.addEventListener("click", tapped, true);
    document.addEventListener("visibilitychange", function () {
      if (document.hidden || !on || !ctx || !ctx.resume) return;
      var job = ctx.resume();
      if (job && job.then) job.then(show, function () {});
    });
    setInterval(show, 500);
    if (on) {
      open();
      load();
    }
    show();

    return {
      toggle: function () {
        // This tap has just brought the sound back. It must not turn it off.
        if (on && Date.now() - woke < 700) return;
        on = !on;
        try {
          localStorage.setItem("dd.sound", on ? "on" : "off");
        } catch (ignore) {}
        tries = 0;
        if (on) {
          woke = asked = Date.now();
          fault = "";
          wake();
        } else {
          hello = asked = 0;
          if (loop) loop.pause();
          shut();
          show();
        }
      },
      // New flight log entries: one line a frame, the danger first.
      hear: function (fresh) {
        var pick = null,
          k;
        for (k = 0; k < fresh.length; k++)
          if (
            fresh[k].say &&
            (!pick || (fresh[k].tone === "danger" && pick.tone !== "danger"))
          )
            pick = fresh[k];
        if (pick) play(pick.say, pick.tone === "danger");
      },
    };
  }
  window.DoglegSound = { create: create, lines: lines, file: file };
})();

// Plain ES5 for iOS 9 Safari, shared by the laptop and the iPad.
//
// Counts down to the moment to leave quantum travel, as set under Mining. The
// gaming PC sends the seconds left with each frame. Frames reach a display
// late and unevenly, so the words run on this page's own clock and each frame
// only corrects it. It never sends a command.
(function () {
  "use strict";
  var cues = [
    [10, "Exit in ten"],
    [3, "Three"],
    [2, "Two"],
    [1, "One"],
    [0, "Exit now"],
  ];
  function clock(s) {
    var rest = Math.floor(s % 60);
    return Math.floor(s / 60) + ":" + (rest < 10 ? "0" : "") + rest;
  }
  // say(line) speaks one of the cues. It is not called for a cue that is late.
  window.DoglegExit = function (say) {
    var box = document.createElement("div"),
      timers = [],
      said = {},
      due = 0,
      state = "",
      since = 0,
      last = null,
      now = null;
    box.className = "exit-call";
    box.hidden = true;
    box.setAttribute("role", "status");
    document.body.appendChild(box);
    function quiet() {
      timers.forEach(clearTimeout);
      timers = [];
    }
    function plan() {
      quiet();
      cues.forEach(function (cue) {
        var wait = due - cue[0] * 1000 - Date.now();
        if (said[cue[0]] || wait > 15000) return;
        if (wait < -300) {
          said[cue[0]] = true;
          return;
        }
        timers.push(
          setTimeout(
            function () {
              said[cue[0]] = true;
              say(cue[1]);
              draw();
            },
            Math.max(0, wait)
          )
        );
      });
    }
    function show(text, tone) {
      var cls = "exit-call " + tone;
      if (box.textContent !== text) box.textContent = text;
      if (box.className !== cls) box.className = cls;
      box.hidden = !text;
    }
    function draw() {
      var age = Date.now() - since,
        left = (due - Date.now()) / 1000;
      if (state === "on" && due)
        if (left > 10) show("Exit in " + clock(left), "far");
        else if (left > 0) show("Exit in " + Math.ceil(left), "near");
        else if (left > -3) show("Exit now", "go");
        else show("Past the spot", "miss");
      else if (state === "off" && age < 10000)
        show("Not the planned jump, so no countdown", "far");
      else if (state === "done" && age < 15000)
        show(now.text, now.good ? "good" : "miss");
      else show("", "");
    }
    var ticking = setInterval(draw, 200);
    return {
      // x is the frame's exit part, or null. The same frame twice is ignored.
      feed: function (x, sequence) {
        if (sequence != null && sequence === last) return;
        last = sequence;
        now = x || null;
        var next = now ? now.state : "";
        if (next !== state) {
          state = next;
          since = Date.now();
          said = {};
          due = 0;
          quiet();
        }
        if (state === "on" && typeof now.s === "number") {
          due = Date.now() + now.s * 1000;
          plan();
        }
        draw();
      },
      stop: function () {
        quiet();
        clearInterval(ticking);
        if (box.parentNode) box.parentNode.removeChild(box);
      },
    };
  };
  window.DoglegExit.lines = cues.map(function (cue) {
    return cue[1];
  });
})();

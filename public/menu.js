// Plain ES5 for iOS 9 Safari.
//
// Every page the iPad can show in one list, as the page menu on the laptop
// does. The balance in the header opens it. It only changes what is shown and
// never sends a command to the game.
(function () {
  "use strict";
  // The page's id in ipad.html, its name and what it is for. The names and the
  // headings are the laptop's.
  var GROUPS = [
    [
      "Flying",
      [
        ["", "Cockpit", "Instruments and keys"],
        ["ships", "Hangar", "Your fleet and its flights"],
        ["career", "Career", "Hours, ships, ribbons and milestones"],
        ["atlas", "Star map", "Everywhere you have been"],
      ],
    ],
    [
      "Jobs",
      [
        ["planner", "Session plan", "What to do with the time you have"],
        ["brief", "Contracts", "Accepted and finished"],
        ["blueprints", "Blueprints", "What you have and what to find"],
        ["handins", "Hand-ins", "Easy missions, and Wikelo"],
        ["runs", "Mission runs", "Time, rep and pay per contract"],
        ["mining", "Mining tools", "Ore, rocks, lasers and timers"],
      ],
    ],
    [
      "Goods and money",
      [
        ["inventory", "Items", "Everything you own, and where"],
        ["crafting", "Crafting", "What you can build"],
        ["shops", "While you're here", "What this station sells"],
        ["prices", "Prices", "What goods sell for, and where"],
        ["outfit", "Ship shopping list", "Missiles, guns and components"],
        ["load", "Load to sell", "Pick up, store, load"],
        ["earnings", "Earnings", "Jobs, ship costs, sessions and goal"],
      ],
    ],
  ];
  function piece(parent, kind, name, text) {
    var e = document.createElement(kind);
    e.className = name;
    e.textContent = text;
    parent.appendChild(e);
    return e;
  }
  // box: the list. back: the shade behind it, which takes a tap beside the
  // list, so that tap never lands on a key. go(id): open that page.
  // seen(open): told when the list opens and closes, for the Close button in
  // the header, which is this list's too.
  // Returns open(here, picked): `here` is the page shown now, and picked() is
  // called once another one is chosen. Its close() takes the list down.
  window.DoglegMenu = function (box, back, go, seen) {
    function close() {
      box.hidden = back.hidden = true;
      box.textContent = "";
      if (seen) seen(false);
    }
    back.onclick = close;
    function open(here, picked) {
      var head;
      box.textContent = "";
      head = piece(box, "div", "check-head", "");
      piece(head, "b", "", "Go to");
      var columns = piece(box, "div", "menu-columns", "");
      GROUPS.forEach(function (g) {
        var column = piece(columns, "div", "", "");
        piece(column, "small", "", g[0]);
        g[1].forEach(function (p) {
          if (!DoglegVersion.offers(p[0])) return;
          var b = piece(column, "button", "", "");
          b.type = "button";
          piece(b, "b", "", p[1]);
          piece(b, "span", "", p[2]);
          if (p[0] === here) b.setAttribute("aria-current", "page");
          b.onclick = function () {
            close();
            if (picked) picked();
            go(p[0]);
          };
        });
      });
      if (window.DoglegVersion) {
        if (DoglegVersion.able()) {
          head = piece(
            box,
            "button",
            "menu-full",
            "Switch to the full version"
          );
          head.type = "button";
          head.onclick = function () {
            DoglegVersion.pick("full");
          };
        } else
          piece(
            box,
            "p",
            "menu-full",
            "Light version. This browser is too old for the full one."
          );
        if (DoglegVersion.about) {
          head = piece(box, "button", "menu-full menu-about", "About Dogleg");
          head.type = "button";
          head.onclick = function () {
            window.open("/about.html", "_blank");
          };
        }
      }
      box.hidden = back.hidden = false;
      box.scrollTop = 0;
      if (seen) seen(true);
    }
    open.close = close;
    return open;
  };
})();

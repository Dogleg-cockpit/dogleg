// One table for every long list that the laptop and iOS 9 share: columns
// that sort on a press of their heading, and a row that opens its details on
// a press. The details go under the row, or into a panel beside the table
// where the page gives one. Sends nothing anywhere.
(function () {
  "use strict";
  function add(parent, tag, cls, text) {
    var node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    parent.appendChild(node);
    return node;
  }
  // Blank values go last, whichever way the column runs.
  function order(rows, by, down) {
    var keyed = rows.map(function (row, at) {
      return { row: row, at: at, key: by(row) };
    });
    keyed.sort(function (a, b) {
      var x = a.key,
        y = b.key,
        none = (x == null || x === "") - (y == null || y === "");
      if (none) return none;
      var way =
        typeof x === "string"
          ? x.toLowerCase() < String(y).toLowerCase()
            ? -1
            : x.toLowerCase() > String(y).toLowerCase()
              ? 1
              : 0
          : x - y;
      return (down ? -way : way) || a.at - b.at;
    });
    return keyed.map(function (k) {
      return k.row;
    });
  }
  /**
   * Draws the table into `parent` and returns how many rows there are.
   * o.columns: { name, text(row), by(row), number, down, cls, sub(row),
   *   tone(row) }
   *   text is what the cell says, by what it sorts on (none: not sortable),
   *   sub a second, smaller line, tone a class for the cell. A number goes
   *   to the right and sorts from the most first, as does a `down` column.
   * o.sort: { by: column name or "", down: bool }, changed here on a press.
   * o.rows, o.id(row), o.mark(row): a class for the row.
   * o.opened: the id of the open row. o.open(id): asked for on a press.
   * o.detail(box, row): fills the details. o.side: where they go, if not
   *   under the row. o.hint: what the side says with no row open.
   * o.limit: how many rows to draw. o.redraw(): called after a sort.
   */
  function draw(parent, o) {
    var column = null;
    o.columns.forEach(function (c) {
      if (c.by && c.name === o.sort.by) column = c;
    });
    var rows = column ? order(o.rows, column.by, o.sort.down) : o.rows,
      table = add(parent, "table", "dd-table" + (o.cls ? " " + o.cls : "")),
      head = add(add(table, "thead"), "tr"),
      body = add(table, "tbody"),
      found = null;
    if (o.label) table.setAttribute("aria-label", o.label);
    o.columns.forEach(function (c) {
      var cell = add(head, "th", (c.number ? "num " : "") + (c.cls || ""));
      if (!c.by) {
        add(cell, "span", "", c.name);
        return;
      }
      var mine = c === column,
        tap = add(cell, "button", mine ? "on" : "");
      tap.type = "button";
      add(tap, "span", "", c.name);
      // aria-sort says the same, so the arrow stays out of the button's name.
      add(
        tap,
        "i",
        "",
        mine ? (o.sort.down ? "\u25BC" : "\u25B2") : ""
      ).setAttribute("aria-hidden", "true");
      cell.setAttribute(
        "aria-sort",
        mine ? (o.sort.down ? "descending" : "ascending") : "none"
      );
      tap.onclick = function () {
        // Numbers start from the most, names from A.
        o.sort.down = mine ? !o.sort.down : !!(c.number || c.down);
        o.sort.by = c.name;
        o.redraw();
      };
    });
    rows.slice(0, o.limit || rows.length).forEach(function (row) {
      var id = o.id(row),
        on = o.opened === id,
        line = add(
          body,
          "tr",
          "bp-row" +
            (o.mark && o.mark(row) ? " " + o.mark(row) : "") +
            (on ? " open" : "")
        );
      o.columns.forEach(function (c, n) {
        var cell = add(
            line,
            "td",
            (c.number ? "num " : "") +
              (c.cls || "") +
              (c.tone && c.tone(row) ? " " + c.tone(row) : "")
          ),
          text = c.text(row),
          into = cell;
        if (!n && o.detail) {
          // The first cell holds the button, for the keyboard and a reader.
          into = add(cell, "button", "bp-head");
          into.type = "button";
          into.setAttribute("aria-expanded", String(on));
        }
        add(
          into,
          n ? "span" : "b",
          "",
          text == null || text === "" ? "–" : text
        );
        var sub = c.sub && c.sub(row);
        if (sub) add(into, "small", "", sub);
      });
      if (o.detail)
        line.onclick = function (e) {
          // A press inside the open details is not a press on the row.
          for (var at = e.target; at && at !== line; at = at.parentNode)
            if (at.className === "bp-detail") return;
          o.open(on ? "" : id);
        };
      if (on) found = { row: row, line: line };
    });
    if (o.side) {
      o.side.textContent = "";
      if (found) o.detail(add(o.side, "div", "bp-detail"), found.row);
      else if (o.hint) add(o.side, "p", "dd-hint", o.hint);
    } else if (found && o.detail) {
      var under = document.createElement("tr"),
        cell = add(under, "td");
      under.className = "dd-under";
      cell.colSpan = o.columns.length;
      body.insertBefore(under, found.line.nextSibling);
      o.detail(add(cell, "div", "bp-detail"), found.row);
    }
    return rows.length;
  }
  // On the laptop the browser's Back closes an open row before it leaves the
  // page. `holder` is an object the list keeps, `on` whether a row is open.
  function hold(holder, on, close) {
    if (on && !holder.release && window.DoglegBack)
      holder.release = window.DoglegBack.layer(function () {
        holder.release = null;
        close();
      });
    else if (!on && holder.release) {
      holder.release();
      holder.release = null;
    }
  }
  window.DoglegTable = { draw: draw, order: order, hold: hold };
})();

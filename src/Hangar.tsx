import React, { useEffect, useRef, useState } from "react";
import type { Data } from "./app";
import {
  Desk,
  Filter,
  Search,
  Table,
  matches as finds,
  type Column,
} from "./Desk";
import { offers, PageHeader, useBack, useKept } from "./Page";
import { Outfit } from "./Outfit";
import {
  blank,
  brief,
  FleetFields,
  Flights,
  overview,
  unassigned,
  type Ship,
  type Book,
  type Segment,
} from "./Fleet";
import {
  ShipPage,
  aboard,
  ago,
  day,
  expired,
  net,
  signed,
  under,
  whole,
  type Known,
} from "./Ship";
import "./fleet.css";
const kinds = ["Unclassified", "Owned", "Rented", "Not mine"];
const types: Record<string, string> = {
  ship: "Ships",
  land: "Ground and gravlev",
};
const typeOf = (s: Ship) =>
  [2, 3].includes(s.vehicleType || 0) ? "land" : "ship";
/** Where a flight review was opened from, so its way back leads there. */
let left: { ship: string; tab: string } | null = null;
function newEntry(d?: Data): Ship {
  const id = Array.from(crypto.getRandomValues(new Uint32Array(4))).join("-");
  return {
    id,
    vehicleType: d?.vehicleType ?? 0,
    model: d?.ship || "",
    maker: d?.maker || "",
    class: d?.vehicleClass || "",
    label: "",
    kind: kinds[0],
    expires: "",
    details: blank(),
  };
}
type Missing = { class: string; name: string; n: number; bought: number[][] };
/** Ships the log saw the player buy that are not here. Only they know whether
    these are still theirs. */
function Bought({
  count,
  busy,
  add,
}: {
  count: number;
  busy: boolean;
  add: (name: string, cls: string) => void;
}) {
  const [list, set] = useState<Missing[]>([]),
    [of, tell] = useState<number>();
  async function ask(drop?: string) {
    const r = await fetch(
      drop ? "/api/fitted/decline" : "/api/fitted",
      drop
        ? {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ class: drop }),
          }
        : { cache: "no-store" }
    ).catch(() => null);
    if (!r?.ok) return;
    const v = await r.json();
    set(v.missing);
    tell(v.count ?? undefined);
  }
  useEffect(() => void ask(), []);
  if (!list.length) return null;
  return (
    <section className="ship-bought" aria-label="Bought but not here">
      <h3>Bought in the game, not in Hangar</h3>
      {of != null && (
        <p>
          The game counts {of} ships and vehicles of yours. Hangar has {count}.
        </p>
      )}
      <ul className="desk-lines">
        {list.map((m) => (
          <li key={m.class}>
            <span>
              {m.n > 1 && m.n + "× "}
              {m.name}
              <small>
                {m.bought
                  .map(([at, price]) => day(at) + " for " + whole(price))
                  .join(", ")}{" "}
                aUEC
              </small>
            </span>
            <span>
              <button
                className="desk-link"
                disabled={busy}
                aria-label={"Add " + m.name}
                onClick={() => add(m.name, m.class)}
              >
                Add to Hangar
              </button>{" "}
              <button
                className="desk-link"
                disabled={busy}
                aria-label={"Not mine: " + m.name}
                onClick={() => ask(m.class)}
              >
                Not mine
              </button>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
export default function Hangar({
  current,
  replay,
  mock,
  back,
  earnings,
}: {
  /** Opens the Ships tab's page, where a payment changes its ship. */
  earnings: () => void;
  current: Data;
  replay: (id: number) => void;
  mock: boolean;
  back: () => void;
}) {
  const [from] = useState(() => {
    const was = left;
    left = null;
    return was;
  });
  const [opened, show] = useState(from?.ship || ""),
    [tab, turn] = useKept<string>(
      "hangar",
      "ships",
      ["ships", "flights", "others"].concat(offers("outfit") ? ["list"] : []),
      from?.tab
    ),
    [known, learn] = useState<Known>(),
    [kind, setKind] = useState(""),
    [source, setSource] = useState(""),
    [type, setType] = useState(""),
    [order, setOrder] = useState<[string, boolean]>(["Last flown", true]);
  const [book, set] = useState<Book>(),
    beside = useRef<HTMLDivElement>(null);
  /** Puts a ship on the shopping list, if it is not there yet, and opens it. */
  async function shop(s: Ship) {
    const r = await fetch("/api/outfit", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ op: "pick", ship: s.id, loads: 0 }),
    }).catch(() => null);
    if (!r?.ok)
      return fail(
        r?.status === 404
          ? "The game files do not say what this ship takes."
          : "The shopping list did not take this ship. Try again."
      );
    fail("");
    turn("list");
    show("");
  }
  const [jobs, setJobs] = useState<Record<string, string>>({});
  const [poll, repoll] = useState(0);
  useEffect(() => {
    if (mock) return;
    let done = false,
      timer = 0;
    async function update() {
      try {
        const r = await fetch("/api/hangar-models", { cache: "no-store" });
        if (!r.ok) return;
        const states: Record<string, string> = await r.json();
        if (!done) {
          setJobs(states);
          if (
            Object.values(states).some(
              (x) => x === "Queued" || x === "Building"
            )
          )
            timer = window.setTimeout(update, 2000);
        }
      } catch {}
    }
    void update();
    return () => {
      done = true;
      clearTimeout(timer);
    };
  }, [mock, poll, current.vehicleClass, opened, book?.revision]);
  async function rebuild(s: Ship) {
    try {
      const r = await fetch("/api/hangar-models", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: s.id }),
      });
      if (!r.ok) throw Error();
      repoll((p) => p + 1);
    } catch {
      fail(
        "Local model worker unavailable. The existing view is still available."
      );
    }
  }
  const [rows, setRows] = useState<Segment[]>(),
    [editing, edit] = useState<Ship>(),
    [query, search] = useState(""),
    [error, fail] = useState(""),
    [busy, wait] = useState(false);
  async function refresh(next?: Book) {
    wait(true);
    try {
      const res = await fetch(
        "/api/hangar",
        next
          ? {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify(next),
            }
          : { cache: "no-store" }
      );
      if (!res.ok)
        throw Error(
          res.status === 403
            ? "CONTROL pairing required."
            : res.status === 409
              ? "Fleet updated elsewhere. Cancel and refresh before retrying."
              : res.status === 400
                ? "Check ship details and the 500 entry limit."
                : "Inventory unavailable"
        );
      const got = await res.json();
      // A reading begun before an edit was opened must not close it.
      if (!next && inside.current.editing) return;
      set(got);
      // What the other records know may take longer. The table does not wait.
      fetch("/api/fleet?tz=" + -new Date().getTimezoneOffset(), {
        cache: "no-store",
      })
        .then((r) => (r.ok ? r.json() : Promise.reject()))
        .then(learn)
        .catch(() => {});
      if (!next) {
        try {
          const r = await fetch("/api/recorder", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ op: "list" }),
          });
          if (!r.ok) throw Error();
          setRows((await r.json()).sessions);
        } catch {
          setRows(undefined);
        }
      }
      fail("");
      edit(undefined);
    } catch (e) {
      fail((e as Error).message);
    } finally {
      wait(false);
    }
  }
  useEffect(() => {
    if (editing) return;
    const timer = setTimeout(() => refresh(), current.role === 1 ? 300 : 0);
    return () => clearTimeout(timer);
  }, [current.vehicleClass, current.ship, current.role, !!editing]);
  // Old logs are still read for a while after the first start.
  useEffect(() => {
    if (!known?.left || editing) return;
    const timer = setTimeout(() => refresh(), 5000);
    return () => clearTimeout(timer);
  }, [known, !!editing]);
  // Escape goes from a ship to the table first, and never drops an edit.
  const inside = useRef({ opened, editing });
  inside.current = { opened, editing };
  useEffect(() => {
    function key(e: KeyboardEvent) {
      const now = inside.current;
      if (e.key !== "Escape" || !(now.opened || now.editing)) return;
      const at = document.activeElement;
      if (
        (at && /^(INPUT|TEXTAREA|SELECT)$/.test(at.tagName)) ||
        document.querySelector("dialog[open], .place-list")
      )
        return;
      e.preventDefault();
      if (!now.editing && !e.repeat) show("");
    }
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, []);
  const drop = () => {
    fail("");
    edit(undefined);
  };
  useBack(!!opened, () => show(""));
  // Back does not drop an edit either: its layer is put back.
  const [refused, refuse] = useState(false);
  useBack(!!editing && !refused, () => {
    refuse(true);
    fail("Save this ship or cancel first.");
  });
  useEffect(() => {
    if (refused) refuse(false);
  }, [refused]);
  const live =
    [1, 2, 3].includes(current.vehicleType ?? 0) &&
    current.role === 1 &&
    current.ship;
  const matches = (s: Ship) =>
    live &&
    (s.class && current.vehicleClass
      ? s.class === current.vehicleClass
      : s.model === current.ship);
  const ships = book?.ships || [],
    ship = ships.find((s) => s.id === opened),
    locked = busy || !!editing;
  // Whether the form holds anything that leaving would lose.
  const saved = editing && ships.find((s) => s.id === editing.id),
    changed =
      !!editing &&
      (saved
        ? JSON.stringify(saved) !== JSON.stringify(editing)
        : !!editing.model.trim());
  const review = (id: number) => {
    left = { ship: opened, tab };
    replay(id);
  };
  if (editing && book)
    return (
      <main className="desk" aria-label="Edit ship">
        <PageHeader
          title="Hangar"
          mock={mock}
          back={() => {
            // The cockpit is one press away here too, but what was typed
            // is not dropped without a word.
            if (!changed || confirm("Leave without saving this ship?")) back();
          }}
          up={{ label: "Back without saving", go: drop }}
          hint=""
        />
        <div className="ship-scroll hangar">
          <h1>
            {ships.some((s) => s.id === editing.id)
              ? "Edit " + (editing.label || editing.model)
              : "Add a ship"}
          </h1>
          {error && <p role="alert">{error}</p>}
          <form
            className="ship-edit"
            onSubmit={(e) => {
              e.preventDefault();
              const ships = book.ships.slice(),
                index = ships.findIndex((s) => s.id === editing.id);
              ships[index < 0 ? ships.length : index] = {
                ...editing,
                model: editing.model.trim(),
              };
              refresh({ ...book, ships });
            }}
          >
            <label>
              Model
              <input
                required
                maxLength={64}
                value={editing.model}
                onChange={(e) =>
                  edit({
                    ...editing,
                    model: e.target.value,
                    class: "",
                    vehicleType: 0,
                  })
                }
              />
            </label>
            <label>
              Manufacturer
              <input
                maxLength={64}
                value={editing.maker}
                onChange={(e) => edit({ ...editing, maker: e.target.value })}
              />
            </label>
            <label>
              Nickname
              <input
                maxLength={60}
                value={editing.label}
                placeholder="Optional"
                onChange={(e) => edit({ ...editing, label: e.target.value })}
              />
            </label>
            <label>
              Classification
              <select
                value={editing.kind}
                onChange={(e) =>
                  edit({
                    ...editing,
                    kind: e.target.value,
                    expires: "",
                    details: {
                      ...editing.details,
                      source: "",
                      price: "",
                      currency: "",
                      acquired: "",
                    },
                  })
                }
              >
                {kinds.map((k) => (
                  <option key={k}>{k}</option>
                ))}
              </select>
            </label>
            {editing.kind === "Rented" && (
              <label>
                Rental end
                <input
                  type="date"
                  value={editing.expires}
                  onChange={(e) =>
                    edit({ ...editing, expires: e.target.value })
                  }
                />
              </label>
            )}
            <FleetFields
              ship={editing}
              change={edit}
              live={
                matches(editing) &&
                current.movement !== "On foot" &&
                current.movement !== "EVA"
                  ? current.pilotWeapons
                  : undefined
              }
            />
            <button disabled={busy || !editing.model.trim()}>Save ship</button>
            <button type="button" disabled={busy} onClick={drop}>
              Cancel
            </button>
          </form>
        </div>
      </main>
    );
  if (ship && book)
    return (
      <main className="desk" aria-label={ship.label || ship.model}>
        <PageHeader
          title="Hangar"
          mock={mock}
          back={back}
          up={{ label: "All ships", go: () => show("") }}
        />
        <div className="ship-scroll">
          {error && <p role="alert">{error}</p>}
          <ShipPage
            ship={ship}
            actions={
              <div className="ship-actions">
                {ship.kind !== "Not mine" && (
                  <button disabled={locked} onClick={() => shop(ship)}>
                    Buy parts
                  </button>
                )}
                <button disabled={locked} onClick={() => edit(ship)}>
                  Edit
                </button>
                <button
                  disabled={locked}
                  onClick={() =>
                    edit({
                      ...newEntry(),
                      model: ship.model,
                      class: ship.class,
                      vehicleType: ship.vehicleType,
                      maker: ship.maker,
                    })
                  }
                >
                  Another copy
                </button>
                {!!ship.details.totals.segments && (
                  <button
                    disabled={locked}
                    onClick={() => {
                      if (
                        confirm(
                          "Clear flight totals and assignments for this ship? Expired recordings cannot be recovered."
                        )
                      )
                        refresh({
                          ...book,
                          filed: book.filed.filter((c) => c.ship !== ship.id),
                          ships: ships.map((v) =>
                            v.id === ship.id
                              ? {
                                  ...v,
                                  details: {
                                    ...v.details,
                                    totals: blank().totals,
                                  },
                                }
                              : v
                          ),
                        });
                    }}
                  >
                    Reset stats
                  </button>
                )}
                <button
                  className="danger"
                  disabled={locked}
                  onClick={() => {
                    if (
                      confirm(
                        "Remove this ship, its maintenance and all flight totals from Dogleg?"
                      )
                    )
                      refresh({
                        ...book,
                        ships: ships.filter((v) => v.id !== ship.id),
                        filed: book.filed.filter((c) => c.ship !== ship.id),
                      });
                  }}
                >
                  Remove
                </button>
              </div>
            }
            facts={known?.facts[ship.id]}
            known={!!known}
            current={current}
            aboardNow={!!matches(ship)}
            job={jobs[ship.class.toLowerCase()]}
            rebuild={() => rebuild(ship)}
            book={book}
            rows={rows}
            busy={locked}
            save={refresh}
            replay={review}
            earnings={earnings}
          />
        </div>
      </main>
    );
  const fits = (s: Ship, but = "") =>
    (but === "kind" || !kind || s.kind === kind) &&
    (but === "source" || !source || s.details.source === source) &&
    (but === "type" || !type || typeOf(s) === type) &&
    finds(
      [
        s.model,
        s.label,
        s.maker,
        s.details.location,
        s.details.loadout,
        s.details.weapons?.names.join(" "),
        s.details.insurance,
      ].join(" "),
      query
    );
  const list = ships.filter((s) => fits(s));
  // Each filter counts what the others leave.
  const lines = (
    of: string,
    ids: string[],
    id: (s: Ship) => string,
    name = (x: string) => x
  ) =>
    ids
      .map((k) => ({
        id: k,
        name: name(k),
        n: ships.filter((s) => fits(s, of) && id(s) === k).length,
      }))
      .filter((o) => ships.some((s) => id(s) === o.id));
  const facts = (s: Ship) => known?.facts[s.id];
  const none = <span className="desk-dim">—</span>;
  const columns: Column<Ship>[] = [
    {
      name: "Ship",
      wide: true,
      by: (s) => (s.label || s.model).toLowerCase(),
      cell: (s) => (
        <>
          {s.label || s.model}
          {matches(s) && <em className="ship-now">At its controls</em>}
          <small>{under(s)}</small>
        </>
      ),
    },
    {
      name: "Status",
      by: (s) => s.kind + s.details.source,
      cell: (s) => (
        <>
          {[s.kind, s.details.source].filter(Boolean).join(" · ")}
          {s.kind === "Rented" && s.expires && (
            <small className={expired(s) ? "amber" : "desk-dim"}>
              {expired(s) ? "ended " : "until "}
              {day(new Date(s.expires + "T12:00:00").getTime())}
            </small>
          )}
        </>
      ),
    },
    {
      name: "Last flown",
      number: true,
      by: (s) => facts(s)?.log?.last || 0,
      cell: (s) => (facts(s)?.log ? ago(facts(s)!.log!.last) : none),
    },
    {
      name: "Days flown",
      number: true,
      by: (s) => facts(s)?.log?.days || 0,
      cell: (s) => facts(s)?.log?.days ?? none,
    },
    {
      name: "Jumps",
      number: true,
      by: (s) => facts(s)?.log?.jumps || 0,
      cell: (s) => (facts(s)?.log ? whole(facts(s)!.log!.jumps) : none),
    },
    {
      name: "Recorded",
      number: true,
      by: (s) => s.details.totals.airborne,
      cell: (s) =>
        s.details.totals.airborne ? brief(s.details.totals.airborne) : none,
    },
    {
      name: "Profit",
      number: true,
      by: (s) => net(facts(s)) ?? -Infinity,
      cell: (s) => {
        const n = net(facts(s));
        return n == null ? (
          none
        ) : (
          <span className={n < 0 ? "amber" : "mint"}>{signed(n)}</span>
        );
      },
    },
    {
      name: "On board",
      number: true,
      by: (s) => aboard(facts(s)),
      cell: (s) => aboard(facts(s)) || none,
    },
  ];
  if (ships.some((s) => s.details.location))
    columns.push({
      name: "Stored at",
      by: (s) => s.details.location || "~",
      cell: (s) => s.details.location || none,
    });
  // Payments go by the kind of ship, so two of a kind count once.
  const counted = new Map(
    list.map((s) => [s.class || s.id, net(facts(s)) || 0])
  );
  const sum = [...counted.values()].reduce((n, v) => n + v, 0);
  const waiting = book && rows ? unassigned(book, rows) : 0;
  const rail = tab === "ships" && (
    <>
      <Search
        label="Search ships"
        hint="Ship, location or loadout"
        value={query}
        set={search}
      />
      <Filter
        name="Status"
        all="All"
        value={kind}
        set={setKind}
        options={lines("kind", kinds, (s) => s.kind)}
      />
      <Filter
        name="Bought with"
        all="Any"
        value={source}
        set={setSource}
        total={ships.filter((s) => fits(s, "source")).length}
        options={lines(
          "source",
          ["Pledge", "In-game"],
          (s) => s.details.source
        )}
      />
      <Filter
        name="Type"
        all="All"
        value={type}
        set={setType}
        options={lines("type", ["ship", "land"], typeOf, (t) => types[t])}
      />
      {book && (
        <div className="ship-tools">
          <button disabled={busy} onClick={() => edit(newEntry())}>
            Add ship
          </button>
          {live && (
            <button disabled={busy} onClick={() => edit(newEntry(current))}>
              Add current ship
            </button>
          )}
          <button disabled={busy} onClick={() => refresh()}>
            Refresh
          </button>
          <label>
            <input
              type="checkbox"
              checked={book.discover}
              disabled={busy}
              onChange={() => refresh({ ...book, discover: !book.discover })}
            />
            Detect new models I pilot
          </label>
        </div>
      )}
    </>
  );
  return (
    <Desk
      title="Hangar"
      mock={mock}
      back={back}
      tab={tab}
      open={turn}
      tabs={[
        { id: "ships", name: "Ships", count: ships.length },
        ...(offers("outfit") ? [{ id: "list", name: "Shopping list" }] : []),
        { id: "flights", name: "Flights", count: waiting || undefined },
        {
          id: "others",
          name: "Also flown",
          count: known?.others.length,
        },
      ]}
      rail={rail || undefined}
      side={tab === "list" ? <div ref={beside} /> : undefined}
    >
      {error && <p role="alert">{error}</p>}
      {book && tab === "ships" && (
        <>
          <p>
            {[
              known?.since &&
                signed(sum) +
                  " aUEC from these ships after their costs, since " +
                  day(known.since),
              overview(list) && "Bought for " + overview(list),
              known?.left && `Reading your old game logs, ${known.left} to go`,
            ]
              .filter(Boolean)
              .join(" · ") || "Pick a ship for everything known about it."}
          </p>
          <Bought
            key={book.revision}
            count={ships.filter((s) => s.kind !== "Not mine").length}
            busy={busy}
            add={(name, cls) => {
              const entry = newEntry();
              edit({
                ...entry,
                model: name,
                class: cls,
                kind: "Owned",
                details: { ...entry.details, source: "In-game" },
              });
            }}
          />
          <Table
            label="Ships"
            rows={list}
            id={(s) => s.id}
            pick={show}
            first={order}
            sorted={setOrder}
            columns={columns}
            empty="No matching ships. Add a ship, or pilot a new model with detection on."
          />
          <p className="ship-notes">
            Days and jumps come from your game logs, flight time from the
            recordings credited to a ship, and profit from Earnings. The logs
            and payments name a kind of ship, so two of a kind share theirs. A
            ship you flew is never taken to be yours.
          </p>
        </>
      )}
      {tab === "list" && <Outfit side={beside} />}
      {book && tab === "flights" && (
        <Flights
          replay={review}
          book={book}
          rows={rows}
          busy={busy}
          save={refresh}
        />
      )}
      {book && tab === "others" && (
        <>
          <p>
            Ships your game logs or payments know that are not in the Hangar.
            Adding one says nothing about whose it is until you edit it.
          </p>
          <Table
            label="Also flown"
            rows={known?.others || []}
            id={(o) => o.class}
            first={["Last flown", true]}
            empty={known ? "Every ship you flew is in the Hangar." : "Loading"}
            columns={[
              {
                name: "Ship",
                wide: true,
                by: (o) => o.name,
                cell: (o) => <b>{o.name}</b>,
              },
              {
                name: "First flown",
                number: true,
                by: (o) => o.log?.first || 0,
                cell: (o) => (o.log ? day(o.log.first) : none),
              },
              {
                name: "Last flown",
                number: true,
                by: (o) => o.log?.last || 0,
                cell: (o) => (o.log ? ago(o.log.last) : none),
              },
              {
                name: "Days flown",
                number: true,
                by: (o) => o.log?.days || 0,
                cell: (o) => o.log?.days ?? none,
              },
              {
                name: "Jumps",
                number: true,
                by: (o) => o.log?.jumps || 0,
                cell: (o) => (o.log ? whole(o.log.jumps) : none),
              },
              {
                name: "Profit",
                number: true,
                by: (o) => net(o) ?? -Infinity,
                cell: (o) => (net(o) == null ? none : signed(net(o)!)),
              },
              {
                name: "Add",
                cell: (o) => (
                  <button
                    className="desk-link"
                    disabled={busy}
                    aria-label={"Add " + o.name}
                    onClick={() =>
                      edit({ ...newEntry(), model: o.name, class: o.class })
                    }
                  >
                    Add to Hangar
                  </button>
                ),
              },
            ]}
          />
        </>
      )}
    </Desk>
  );
}

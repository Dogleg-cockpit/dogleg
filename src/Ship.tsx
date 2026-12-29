import React, { useEffect, useRef, type ReactNode } from "react";
import type { Data } from "./app";
import { Hologram } from "./Hologram";
import { Tile } from "./Icons";
import {
  Flights,
  WeaponText,
  amount,
  brief,
  duration,
  type Book,
  type Segment,
  type Ship,
} from "./Fleet";

declare global {
  interface Window {
    /** public/fitted.js, shared with the iPad. */
    DoglegFitted: {
      build: (
        root: HTMLElement,
        ship: string,
        control: boolean,
        /** Not the player's own, so perhaps the one a subscriber is lent. */
        lent?: boolean
      ) => () => void;
    };
  }
}
/** What is on each mount, by the game's log and the player's corrections. */
function Fitted({ ship, own }: { ship: string; own: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(
    () => window.DoglegFitted.build(root.current!, ship, true, !own),
    [ship, own]
  );
  return <div ref={root} />;
}
type Group = { name: string; sum: number; n: number };
type Month = { m: string; earned: number; cost: number; days: number };
/** What the other records on the PC know of one kind of ship. */
export type Past = {
  /** From the game's logs. Null when they never saw the player fly it. */
  log: { days: number; jumps: number; first: number; last: number } | null;
  money: {
    earned: number;
    cost: number;
    n: number;
    since: number;
    in: Group[];
    out: Group[];
    rows: { at: number; amount: number; label: string }[];
  } | null;
  months: Month[];
  claims: number[];
  lost: { at: number; reason: string; place: string }[];
  rented: { at: number; price: number; days: number; shop: string }[];
};
export type Facts = Past & {
  aboard: {
    id: string;
    name: string;
    seen: number;
    near: string | null;
    newer: boolean;
    cargo?: boolean;
    shared: boolean;
    items: { name: string; n: number }[];
  }[];
  /** How many Hangar entries are of the same kind. */
  same: number;
};
export type Known = {
  facts: Record<string, Facts>;
  others: (Past & { class: string; name: string })[];
  /** Old game logs still to read. */
  left: number;
  since: number | null;
};

export const whole = (n: number) => Math.round(n).toLocaleString("en-US");
export const signed = (n: number) =>
  (n > 0 ? "+" : n < 0 ? "−" : "") + whole(Math.abs(n));
export const net = (r?: Past) =>
  r?.money ? r.money.earned - r.money.cost : null;
export const day = (at: number) => {
  const d = new Date(at);
  return d.toLocaleDateString("en-GB", {
    day: "numeric",
    month: "short",
    ...(d.getFullYear() === new Date().getFullYear()
      ? {}
      : { year: "numeric" }),
  });
};
/** "today", "yesterday", "5 days ago", then the date. */
export function ago(at: number) {
  const midnight = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(Date.now()) - midnight(at)) / 86400000);
  return days <= 0
    ? "today"
    : days === 1
      ? "yesterday"
      : days < 14
        ? days + " days ago"
        : day(at);
}
export function expiry(s: Ship) {
  if (s.kind !== "Rented" || !s.expires) return "";
  return expired(s) ? "Expired · " + s.expires : "Through " + s.expires;
}
export const expired = (s: Ship) =>
  s.kind === "Rented" &&
  !!s.expires &&
  new Date(s.expires + "T23:59:59").getTime() < Date.now();
export const aboard = (f?: Facts) =>
  (f?.aboard || []).reduce(
    (n, a) => n + a.items.reduce((m, i) => m + i.n, 0),
    0
  );
const type = (s: Ship) =>
  s.vehicleType === 2 ? "Ground" : s.vehicleType === 3 ? "Gravlev" : "";
/** What stands under a ship's name. */
export const under = (s: Ship) =>
  [type(s), s.maker, s.label ? s.model : ""].filter(Boolean).join(" · ") || "—";
const plural = (n: number, one: string, many = one + "s") =>
  n.toLocaleString("en-US") + " " + (n === 1 ? one : many);

/** The last twelve months, the empty ones in between too. */
function year(months: Month[]) {
  const by = new Map(months.map((m) => [m.m, m])),
    now = new Date(),
    list: Month[] = [];
  for (let back = 11; back >= 0; back--) {
    const d = new Date(now.getFullYear(), now.getMonth() - back, 1),
      m = d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0");
    list.push(by.get(m) || { m, earned: 0, cost: 0, days: 0 });
  }
  while (list.length > 6 && !list[0].days && !list[0].earned && !list[0].cost)
    list.shift();
  return list;
}
const monthName = (m: string, long = false) =>
  new Date(+m.slice(0, 4), +m.slice(5) - 1, 1).toLocaleDateString("en-GB", {
    month: long ? "long" : "short",
    ...(long ? { year: "numeric" } : {}),
  });
function Months({ months }: { months: Month[] }) {
  const list = year(months),
    top = Math.max(1, ...list.map((m) => m.days));
  return (
    <div className="ship-months" role="img" aria-label="Days flown each month">
      {list.map((m) => (
        <div
          key={m.m}
          title={
            monthName(m.m, true) +
            ": flown on " +
            plural(m.days, "day") +
            (m.earned || m.cost
              ? ", " + signed(m.earned - m.cost) + " aUEC"
              : "")
          }
        >
          <b>{m.days || ""}</b>
          <i style={{ height: (56 * m.days) / top + "px" }} />
          <small>{monthName(m.m)}</small>
        </div>
      ))}
    </div>
  );
}
function Bars({
  groups,
  out,
  top,
}: {
  groups: Group[];
  out?: boolean;
  top: number;
}) {
  return (
    <>
      {groups.map((g) => (
        <div className={"earn-bar " + (out ? "out" : "in")} key={g.name}>
          <span>
            {g.name}
            <small>× {g.n}</small>
          </span>
          <b>
            {out ? "−" : "+"}
            {whole(g.sum)}
          </b>
          <i>
            <u style={{ width: (100 * g.sum) / top + "%" }} />
          </i>
        </div>
      ))}
    </>
  );
}
function Money({ facts, open }: { facts?: Facts; open: () => void }) {
  const m = facts?.money;
  if (!m)
    return (
      <p>
        No payment or cost has this ship behind it yet. Contracts and cargo
        count for the ship you flew last before the money came.
      </p>
    );
  const top = Math.max(1, ...[...m.in, ...m.out].map((g) => g.sum)),
    sum = m.earned - m.cost;
  return (
    <>
      <div className={"desk-big" + (sum < 0 ? " amber" : "")}>
        {signed(sum)}
        <small>aUEC after ship costs, since {day(m.since)}</small>
      </div>
      <Bars groups={m.in} top={top} />
      <Bars groups={m.out} top={top} out />
      <h3>Latest payments</h3>
      <ul className="desk-lines ship-rows">
        {m.rows.slice(0, 8).map((r, i) => (
          <li key={i}>
            <span>
              {r.label}
              <small>{ago(r.at)}</small>
            </span>
            <b className={r.amount < 0 ? "amber" : "mint"}>
              {signed(r.amount)}
            </b>
          </li>
        ))}
      </ul>
      <button className="desk-link" onClick={open}>
        {m.n > 8 ? `All ${m.n} payments` : "Correct a payment"} in Earnings
      </button>
    </>
  );
}

/** Everything about one ship, on the whole screen. */
export function ShipPage({
  ship,
  facts,
  known,
  current,
  aboardNow,
  job,
  rebuild,
  book,
  rows,
  busy,
  save,
  replay,
  earnings,
  actions,
}: {
  ship: Ship;
  facts?: Facts;
  /** False until the other records have answered. */
  known: boolean;
  current: Data;
  /** The seat the player is in is of this model. */
  aboardNow: boolean;
  /** The state of its stock model. */
  job?: string;
  rebuild: () => void;
  book: Book;
  rows?: Segment[];
  busy: boolean;
  save: (next: Book) => void;
  replay: (id: number) => void;
  earnings: () => void;
  /** What can be done with the ship, under its name. */
  actions?: ReactNode;
}) {
  const d = ship.details,
    t = d.totals,
    log = facts?.log,
    left = facts?.aboard || [];
  const paid =
    ship.kind === "Owned" && d.source
      ? [amount(d.price, d.currency), d.acquired].filter(Boolean).join(" · ")
      : "";
  const notes = [
    ["Status", [ship.kind, d.source].filter(Boolean).join(" · ")],
    ["Rental", expiry(ship)],
    ["Bought", paid],
    ["Stored at", d.location],
    ["Insurance", d.insurance],
    [
      "Flight credit",
      d.automatic ? "By itself, while it is the only one" : "By hand",
    ],
  ].filter(([, v]) => v);
  const events = [
    ...(facts?.lost || []).map((l) => ({
      at: l.at,
      what: "Destroyed with you aboard",
      more: [l.reason, l.place].filter(Boolean).join(" · "),
    })),
    ...(facts?.claims || []).map((at) => ({
      at,
      what: "Claimed on insurance",
      more: "",
    })),
    ...(facts?.rented || []).map((r) => ({
      at: r.at,
      what: "Rented for " + plural(r.days, "day"),
      more: [whole(r.price) + " aUEC", r.shop].filter(Boolean).join(" · "),
    })),
  ].sort((a, b) => b.at - a.at);
  return (
    <div className="ship-page">
      <div className="ship-look">
        <div className="ship-name">
          <h1>{ship.label || ship.model}</h1>
          <p>
            {under(ship)}
            {aboardNow && <em>At its controls now</em>}
          </p>
          {actions}
        </div>
        {ship.class && (
          <div className="hangar-model">
            <Hologram
              key={ship.class + (job === "Ready" ? "-ready" : "")}
              d={{
                vehicleClass: ship.class,
                ship: ship.model,
                pilotWeapons: aboardNow
                  ? current.pilotWeapons
                  : d.weapons?.names,
              }}
              editing
              hangarId={ship.id}
            />
            <div className="model-tools">
              <span className="model-info">
                <button
                  type="button"
                  aria-label={"About the model for " + ship.model}
                  aria-describedby={"model-" + ship.id}
                >
                  ?
                </button>
                <span role="tooltip" id={"model-" + ship.id}>
                  {ship.class}
                  <br />
                  Generated from local game files when available. Pilot guns use
                  reported weapon classes. Saved guns use this entry’s snapshot.
                  Mounts are inferred by size. Other parts use stock geometry.
                  An override applies only to this browser.
                </span>
              </span>
              {job && (
                <small className="stock-status" role="status">
                  Stock model · {job}
                </small>
              )}
              {job && job !== "Queued" && job !== "Building" && (
                <button onClick={rebuild}>
                  {job === "Ready"
                    ? "Rebuild stock model"
                    : "Retry stock model"}
                </button>
              )}
            </div>
          </div>
        )}
        <h3>Pilot weapons</h3>
        <p>
          {d.weapons ? (
            <>
              <WeaponText names={d.weapons.names} />, seen {ago(d.weapons.at)}
            </>
          ) : (
            "None seen yet. A credited flight saves them."
          )}
        </p>
        {d.loadout && (
          <>
            <h3>Loadout</h3>
            <p className="ship-loadout">{d.loadout}</p>
          </>
        )}
      </div>
      <div className="ship-use">
        <div className="ship-tiles">
          <Tile icon="medal" name="Days flown" value={log ? log.days : "—"} />
          <Tile icon="atom" name="Jumps" value={log ? whole(log.jumps) : "—"} />
          <Tile
            icon="gauge"
            name="Last flown"
            tone="word"
            value={log ? ago(log.last) : "—"}
          />
        </div>
        {known && (
          <p>
            {log
              ? "From your game logs, first flown " +
                day(log.first) +
                (facts!.same > 1
                  ? `. They do not say which of your ${facts!.same} of this kind it was.`
                  : ".")
              : "Your game logs have no flight at its controls."}
          </p>
        )}
        {log && (
          <>
            <h3>Days flown each month</h3>
            <Months months={facts!.months} />
          </>
        )}
        <h3>Recorded flights</h3>
        <dl className="ship-stats">
          {(
            [
              [
                "Airborne",
                t.segments ? brief(t.airborne) : "—",
                t.segments ? duration(t.airborne) : "",
              ],
              [
                "Distance",
                t.measured
                  ? (t.meters / 1000).toLocaleString(
                      "en-US",
                      t.meters >= 1e9
                        ? { notation: "compact", maximumFractionDigits: 1 }
                        : { maximumFractionDigits: t.meters >= 1e7 ? 0 : 1 }
                    ) + " km"
                  : "—",
                t.measured
                  ? "Estimated from recorded speed · " +
                    whole(t.meters / 1000) +
                    " km"
                  : "",
              ],
              [
                "Flight parts",
                t.segments,
                "Recorded parts credited to this ship",
              ],
              ["Takeoffs", t.segments ? t.takeoffs : "—", ""],
              ["Landings", t.segments ? t.landings : "—", ""],
              ["Quantum", t.segments ? t.jumps : "—", "Quantum travel starts"],
            ] as [string, React.ReactNode, string][]
          ).map(([k, v, hint]) => (
            <div key={k} title={hint || undefined}>
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
        {t.airborne > t.measured && (
          <p>Speed was missing for part of it, so the distance is short.</p>
        )}
        <h3>Left on board</h3>
        {left.length ? (
          left.map((a) => (
            <div className="ship-aboard" key={a.id}>
              <ul className="desk-lines">
                {a.items.map((i) => (
                  <li key={i.name}>
                    <span>{i.name}</span>
                    <b>{i.n}</b>
                  </li>
                ))}
              </ul>
              <p>
                {[
                  a.cargo ? "Cargo" : "In " + a.name,
                  (a.near ? "near " + a.near + ", " : "") + ago(a.seen),
                  a.shared ? "could be in another ship of this name" : "",
                  a.newer
                    ? "a newer hull was seen since, so it may be gone"
                    : "",
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
            </div>
          ))
        ) : (
          <p>{known ? "Nothing that the log saw." : "Loading"}</p>
        )}
        <h3>Record</h3>
        <ul className="desk-lines">
          {notes.map(([k, v]) => (
            <li key={k}>
              <span>{k}</span>
              <span className={k === "Rental" && expired(ship) ? "amber" : ""}>
                {v}
              </span>
            </li>
          ))}
        </ul>
        {!!events.length && (
          <>
            <h3>What happened to it</h3>
            <ul className="desk-lines">
              {events.map((e, i) => (
                <li key={i}>
                  <span>
                    {e.what}
                    {e.more && <small>{e.more}</small>}
                  </span>
                  <span>{ago(e.at)}</span>
                </li>
              ))}
            </ul>
          </>
        )}
        {!!d.maintenance.length && (
          <>
            <h3>Maintenance</h3>
            <ul className="desk-lines">
              {[...d.maintenance]
                .sort((a, b) => b.date.localeCompare(a.date))
                .map((m, i) => (
                  <li key={i}>
                    <span>
                      {m.note}
                      <small>{m.date}</small>
                    </span>
                    <span>{amount(m.cost, "aUEC")}</span>
                  </li>
                ))}
            </ul>
          </>
        )}
      </div>
      <div className="ship-money">
        <h3>Profit</h3>
        {known ? <Money facts={facts} open={earnings} /> : <p>Loading</p>}
        {!!facts?.money && facts.same > 1 && (
          <p>All {facts.same} of this kind together.</p>
        )}
      </div>
      {ship.class && (
        <div className="ship-fitted">
          <h3>Fitted</h3>
          <Fitted
            key={ship.class + ship.kind}
            ship={ship.class}
            own={ship.kind === "Owned"}
          />
        </div>
      )}
      <Flights
        only={ship}
        replay={replay}
        book={book}
        rows={rows}
        busy={busy}
        save={save}
      />
    </div>
  );
}

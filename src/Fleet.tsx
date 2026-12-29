import React from "react";
import { flights, type Segment as Recorded } from "./Flights";
import { counted, useNames } from "./names";
type Weapons = { at: number; token: string; names: string[] };
export function WeaponText({ names }: { names: string[] }) {
  const label = useNames(names);
  // The reported class names stay available on hover.
  return (
    <span title={Array.from(new Set(names)).join("\n")}>
      {counted(names, label).join(" · ")}
    </span>
  );
}
type Totals = {
  segments: number;
  airborne: number;
  takeoffs: number;
  landings: number;
  jumps: number;
  measured: number;
  meters: number;
};
type Service = { date: string; note: string; cost: string };
type Details = {
  source: string;
  price: string;
  currency: string;
  acquired: string;
  insurance: string;
  location: string;
  loadout: string;
  weapons?: Weapons | null;
  maintenance: Service[];
  automatic: boolean;
  totals: Totals;
};
export type Ship = {
  vehicleType?: number;
  id: string;
  model: string;
  maker: string;
  class: string;
  label: string;
  kind: string;
  expires: string;
  details: Details;
};
export type Book = {
  revision: number;
  discover: boolean;
  ships: Ship[];
  filed: { id: number; token: string; ship: string }[];
};
export type Segment = Recorded & {
  class?: string;
  stats?: Totals;
  token?: string;
  weapons?: Weapons;
};
type Part = Segment & { stats: Totals; token: string };
const eligible = (s: Segment): s is Part => !!(s.stats && s.token && s.closed);
export function blank(): Details {
  return {
    source: "",
    price: "",
    currency: "",
    acquired: "",
    insurance: "",
    location: "",
    loadout: "",
    maintenance: [],
    automatic: false,
    totals: {
      segments: 0,
      airborne: 0,
      takeoffs: 0,
      landings: 0,
      jumps: 0,
      measured: 0,
      meters: 0,
    },
  };
}
export function duration(ms: number) {
  let s = Math.floor(ms / 1000);
  return (
    Math.floor(s / 3600) +
    "h " +
    String(Math.floor(s / 60) % 60).padStart(2, "0") +
    "m " +
    String(s % 60).padStart(2, "0") +
    "s"
  );
}
// Compact for the ship table: "33m 23s", or "12h 05m" once past an hour.
export function brief(ms: number) {
  const s = Math.floor(ms / 1000),
    two = (n: number) => String(n).padStart(2, "0");
  return s >= 3600
    ? Math.floor(s / 3600) + "h " + two(Math.floor(s / 60) % 60) + "m"
    : Math.floor(s / 60) + "m " + two(s % 60) + "s";
}
export function amount(price: string, currency: string) {
  return price ? Number(price).toLocaleString() + " " + currency : "";
}
export function FleetFields({
  ship,
  change,
  live,
}: {
  live?: string[] | null;
  ship: Ship;
  change: (s: Ship) => void;
}) {
  const d = ship.details,
    update = (v: Partial<Details>) =>
      change({ ...ship, details: { ...d, ...v } });
  const row = (i: number, v: Partial<Service>) =>
    update({
      maintenance: d.maintenance.map((entry, j) =>
        i === j ? { ...entry, ...v } : entry
      ),
    });
  return (
    <>
      {ship.kind === "Owned" && (
        <>
          <label>
            Acquisition
            <select
              value={d.source}
              onChange={(e) => {
                const source = e.target.value;
                update({
                  source,
                  currency:
                    source === "In-game"
                      ? "aUEC"
                      : source === "Pledge"
                        ? "USD"
                        : "",
                  price: "",
                });
              }}
            >
              <option value="">Unknown</option>
              <option>Pledge</option>
              <option>In-game</option>
            </select>
          </label>
          <label>
            Purchase price
            <input
              type="number"
              min="0"
              max="100000007021"
              step=".01"
              placeholder="Optional"
              value={d.price}
              onChange={(e) => update({ price: e.target.value })}
            />
          </label>
          <label>
            Currency
            <select
              required={!!d.price}
              value={d.currency}
              onChange={(e) => update({ currency: e.target.value })}
            >
              <option value="">Select</option>
              {[
                "aUEC",
                "USD",
                "EUR",
                "GBP",
                "CAD",
                "AUD",
                "CHF",
                "JPY",
                "NZD",
              ].map((c) => (
                <option key={c}>{c}</option>
              ))}
            </select>
          </label>
          <label>
            Acquired
            <input
              type="date"
              value={d.acquired}
              onChange={(e) => update({ acquired: e.target.value })}
            />
          </label>
        </>
      )}
      <label>
        Insurance
        <input
          maxLength={50}
          value={d.insurance}
          placeholder="LTI, 6 months…"
          onChange={(e) => update({ insurance: e.target.value })}
        />
      </label>
      <label>
        Storage location
        <input
          maxLength={50}
          value={d.location}
          placeholder="Station or city"
          onChange={(e) => update({ location: e.target.value })}
        />
      </label>
      <label className="full">
        Loadout
        <textarea
          rows={2}
          maxLength={1000}
          placeholder="Weapons, shields, drives, modules…"
          value={d.loadout}
          onChange={(e) => update({ loadout: e.target.value })}
        />
      </label>
      <div className="full weapon-fit">
        <strong>Pilot weapons</strong>
        <p>
          {live?.length ? (
            <>
              Live · <WeaponText names={live} />
            </>
          ) : (
            "No named weapons reported for this pilot seat."
          )}
        </p>
        {live?.length ? (
          <button
            type="button"
            onClick={() =>
              update({ weapons: { at: Date.now(), names: live, token: "" } })
            }
          >
            Use live weapons
          </button>
        ) : null}
        {d.weapons && (
          <>
            <p>
              Saved · <WeaponText names={d.weapons.names} />
            </p>
            <button type="button" onClick={() => update({ weapons: null })}>
              Clear saved weapons
            </button>
          </>
        )}
        <p>
          Assigned flights update this snapshot when names are available. Add
          shields, drives and other components in Loadout.
        </p>
      </div>
      <label className="full auto-credit">
        <input
          type="checkbox"
          checked={d.automatic}
          onChange={(e) => update({ automatic: e.target.checked })}
        />
        Automatically credit new recordings when this is the only matching ship
      </label>
      <div className="full service">
        <button
          type="button"
          disabled={d.maintenance.length >= 100}
          onClick={() =>
            update({
              maintenance: [
                ...d.maintenance,
                {
                  date: new Date(
                    Date.now() - new Date().getTimezoneOffset() * 60000
                  )
                    .toISOString()
                    .slice(0, 10),
                  note: "",
                  cost: "",
                },
              ],
            })
          }
        >
          + Maintenance
        </button>
        {d.maintenance.map((m, i) => (
          <div key={i}>
            <label>
              Service date
              <input
                type="date"
                required
                value={m.date}
                onChange={(e) => row(i, { date: e.target.value })}
              />
            </label>
            <label>
              Work performed
              <input
                maxLength={240}
                required
                pattern={".*\\S.*"}
                value={m.note}
                onChange={(e) => row(i, { note: e.target.value })}
              />
            </label>
            <label>
              Cost in aUEC
              <input
                type="number"
                min="0"
                step=".01"
                max="100000007021"
                value={m.cost}
                onChange={(e) => row(i, { cost: e.target.value })}
              />
            </label>
            <button
              type="button"
              onClick={() =>
                update({ maintenance: d.maintenance.filter((_, j) => j !== i) })
              }
            >
              Remove service
            </button>
          </div>
        ))}
      </div>
    </>
  );
}
export function overview(ships: Ship[]) {
  const prices = new Map<string, number>();
  for (const { details: d, kind } of ships)
    if (kind === "Owned" && d.price && d.currency)
      prices.set(d.currency, (prices.get(d.currency) || 0) + Number(d.price));
  return [...prices].map(([k, v]) => amount(String(v), k)).join("  ·  ");
}
function apply(t: Totals, s: Totals, sign: number) {
  const next = { ...t };
  for (const k of Object.keys(next) as (keyof Totals)[])
    next[k] = Math.max(0, t[k] + sign * s[k]);
  if (!next.measured) next.meters = 0;
  return next;
}
/** Whether a recorded flight can be of this ship. */
const fits = (s: Ship, f: Segment) =>
  s.class && f.class
    ? s.class === f.class
    : s.model.toLowerCase() === f.ship.toLowerCase();
/** Finished flights no ship has the credit for yet. */
export function unassigned(book: Book, rows: Segment[] = []) {
  const filed = new Set(book.filed.map((c) => c.token));
  return flights(rows).filter((f) => {
    const parts = f.parts.filter(eligible);
    return f.closed && parts.length && !parts.some((p) => filed.has(p.token));
  }).length;
}
export function Flights({
  replay,
  book,
  rows,
  save,
  busy,
  only,
}: {
  /** The ship whose flights to show, or every ship's. */
  only?: Ship;
  book: Book;
  rows?: Segment[];
  replay: (id: number) => void;
  save: (next: Book) => void;
  busy: boolean;
}) {
  const owners = new Map(book.filed.map((c) => [c.token, c.ship]));
  const list = flights(rows || [])
    .map((f) => {
      const parts = f.parts.filter(eligible);
      const ids = new Set(parts.map((p) => owners.get(p.token) || ""));
      const mixed = ids.size > 1;
      const owner = mixed ? "mixed" : owners.get(parts[0]?.token) || "";
      const total = parts.reduce(
        (t, p) => apply(t, p.stats, 1),
        blank().totals
      );
      return { f, parts, owner, mixed, total };
    })
    .filter(({ parts, f }) => parts.length || !f.closed);
  const assign = (parts: Part[], id: string) => {
    const tokens = new Set(parts.map((p) => p.token));
    const filed = book.filed.filter((c) => !tokens.has(c.token));
    if (id)
      for (const p of parts) filed.push({ id: p.id, token: p.token, ship: id });
    const ships = book.ships.map((s) => {
      let { totals, weapons } = s.details;
      for (const p of parts) {
        const old = owners.get(p.token);
        if (old === id) continue;
        if (old === s.id) {
          totals = apply(totals, p.stats, -1);
          if (weapons?.token === p.token) weapons = null;
        }
        if (id === s.id) totals = apply(totals, p.stats, 1);
      }
      if (id === s.id || weapons !== s.details.weapons) {
        for (const p of rows || []) {
          if (!eligible(p) || !p.weapons) continue;
          const target = tokens.has(p.token) ? id : owners.get(p.token);
          if (target === s.id && (!weapons || p.weapons.at > weapons.at))
            weapons = p.weapons;
        }
      }
      return { ...s, details: { ...s.details, totals, weapons } };
    });
    save({
      ...book,
      ships,
      filed: filed.sort((a, b) => b.id - a.id).slice(0, 200),
    });
  };
  const shown = only
    ? list.filter(
        (r) =>
          r.owner === only.id ||
          (!r.owner && fits(only, r.f)) ||
          (r.mixed && r.parts.some((p) => owners.get(p.token) === only.id))
      )
    : list;
  return (
    <div className="credit-log hangar" role="region" aria-label="Flights">
      <h3>
        Flight assignments ·{" "}
        {rows
          ? shown.filter((r) => r.f.closed && !r.owner).length + " unassigned"
          : "Unavailable"}
        {shown.some((r) => r.mixed) ? " · Check mixed assignments" : ""}
      </h3>
      <p>
        {only
          ? "Recordings still kept of this ship, and those of its kind without a ship."
          : "Choose a ship once per completed flight. Its statistics and the latest reported weapons move with it. Refresh after exit, and correct a flight before its recording expires."}
      </p>
      {rows && !shown.length && <p>No recorded pilot flights available.</p>}
      {shown.map(({ f, parts, total, owner, mixed }) => {
        const choices = book.ships.filter((s) => s.id === owner || fits(s, f));
        return (
          <div key={f.id}>
            <span>
              {new Date(f.start).toLocaleString()} · {f.ship}
              <br />
              {f.flight
                ? f.partial
                  ? "Partial flight"
                  : parts.length +
                    " flight part" +
                    (parts.length === 1 ? "" : "s")
                : "Legacy segment"}
            </span>
            <span>
              {duration(total.airborne)} airborne · {total.landings} landing
              {total.landings === 1 ? "" : "s"}
              {f.parts.length > 0 && (
                <button
                  type="button"
                  className="replay-credit"
                  disabled={busy}
                  onClick={() => replay(f.id)}
                >
                  Review flight
                </button>
              )}
            </span>
            {f.closed ? (
              <select
                aria-label={"Assign flight " + f.id}
                value={owner}
                disabled={busy || (!choices.length && !mixed)}
                onChange={(e) => assign(parts, e.target.value)}
              >
                {mixed && (
                  <option value="mixed" disabled>
                    Mixed · choose one ship
                  </option>
                )}
                <option value="">
                  {choices.length || mixed
                    ? "Unassigned"
                    : "Add matching ship first"}
                </option>
                {choices.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label || s.model} · {s.details.source || s.kind} ·{" "}
                    {s.id.slice(-5)}
                  </option>
                ))}
              </select>
            ) : (
              <span>Recording · assign after exit</span>
            )}
          </div>
        );
      })}
    </div>
  );
}

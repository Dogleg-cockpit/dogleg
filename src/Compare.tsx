import React, { useEffect, useMemo, useRef, useState } from "react";
import { landings, time } from "./Analysis";
import { assemble, type Flight, type Recording } from "./Flights";
import type { Sample } from "./History";
import {
  LEAD,
  change,
  digest,
  lead,
  measures,
  type Digest,
  type Reading,
} from "./deltas";

export const sameShip = (a: Flight, b: Flight) =>
  a.class && b.class ? a.class === b.class : a.ship === b.ship;
const when = (f: Flight) =>
  new Date(f.start).toLocaleString(undefined, {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
const traces = [
  ["climb", "Vertical", "m/s"],
  ["speed", "Speed", "m/s"],
  ["radar", "Terrain clearance", "m"],
] as const;

/** Which Hangar entry each filed flight part belongs to. */
function useFiled() {
  const [filed, set] = useState<Map<string, string>>(new Map());
  useEffect(() => {
    let gone = false;
    fetch("/api/hangar", { cache: "no-store" })
      .then((r) => (r.ok ? r.json() : null))
      .then((book) => {
        if (!gone && book?.filed)
          set(
            new Map(
              book.filed.map((c: { token: string; ship: string }) => [
                c.token,
                c.ship,
              ])
            )
          );
      })
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, []);
  return (f: Flight) => {
    const ships = new Set(
      f.parts.map((p) => (p.token && filed.get(p.token)) || "")
    );
    return ships.size === 1 ? [...ships][0] : "";
  };
}
function Traces({ sides }: { sides: Digest[] }) {
  const [pick, choose] = useState(0);
  const [field, label, unit] = traces[pick];
  const { lines, lo, hi } = useMemo(() => {
    const runs = sides.map((d) => {
      if (!d.landing) return [];
      const end = d.landing.t;
      return lead(d.frames, d.landing).map((f) => ({
        x: 1000 * (1 + (f.t - end) / LEAD),
        y: f[field],
      }));
    });
    const all = runs
      .flat()
      .map((p) => p.y)
      .filter((n): n is number => n != null && Number.isFinite(n));
    const lo = Math.min(...all),
      hi = Math.max(...all);
    const lines = runs.map((run) => {
      let d = "",
        pen = false;
      for (const p of run) {
        if (p.y == null || !Number.isFinite(p.y)) {
          pen = false;
          continue;
        }
        const y = hi === lo ? 50 : 94 - (88 * (p.y - lo)) / (hi - lo);
        d += (pen ? "L" : "M") + p.x.toFixed(1) + " " + y.toFixed(1);
        pen = true;
      }
      return d;
    });
    return { lines, lo, hi };
  }, [sides, field]);
  return (
    <div className="cmp-traces">
      <div className="trace-head">
        <select
          aria-label="Approach measurement"
          value={pick}
          onChange={(e) => choose(+e.target.value)}
        >
          {traces.map(([, name], i) => (
            <option key={name} value={i}>
              {name}
            </option>
          ))}
        </select>
        <span className="cmp-key a">Earlier</span>
        <span className="cmp-key b">Later</span>
        <small>
          {Number.isFinite(lo)
            ? label + " " + lo.toFixed(1) + " to " + hi.toFixed(1) + " " + unit
            : ""}
        </small>
      </div>
      {lines.some(Boolean) ? (
        <>
          <div className="trace-plot">
            <svg
              viewBox="0 0 1000 100"
              preserveAspectRatio="none"
              aria-label={label + " before touchdown in both flights"}
            >
              {lines.map((d, i) => (
                <path
                  key={i}
                  className={i ? "b" : "a"}
                  d={d}
                  fill="none"
                  strokeWidth="2"
                  vectorEffect="non-scaling-stroke"
                />
              ))}
            </svg>
          </div>
          <div className="cmp-axis">
            <span>30 s before</span>
            <span>20 s</span>
            <span>10 s</span>
            <span>Touchdown</span>
          </div>
        </>
      ) : (
        <p>This reading is missing from both approaches.</p>
      )}
    </div>
  );
}
export function Compare({
  flight,
  frames,
  others,
  read,
}: {
  flight: Flight;
  frames: Sample[];
  others: Flight[];
  read: (id: number) => Promise<Recording>;
}) {
  const [other, show] = useState<{ flight: Flight; frames: Sample[] }>(),
    [message, say] = useState(""),
    [picks, choose] = useState<(number | undefined)[]>([]);
  const turn = useRef(0);
  const owner = useFiled();
  useEffect(
    () => () => {
      turn.current++;
    },
    []
  );
  async function load(id: number) {
    const mine = ++turn.current,
      next = others.find((f) => f.id === id);
    show(undefined);
    choose([]);
    say("");
    if (!next) return;
    try {
      const result = await assemble(next, read, (i) => {
        if (mine !== turn.current) return false;
        say("Opening flight · " + (i + 1) + " / " + next.parts.length);
        return true;
      });
      if (!result || mine !== turn.current) return;
      show({ flight: next, frames: result.recording.frames });
      say("");
    } catch (e) {
      if (mine === turn.current) say((e as Error).message);
    }
  }
  // Earlier flight first, whichever of the two is open.
  const pair = useMemo(() => {
    if (!other) return null;
    const both = [{ flight, frames }, other];
    return both.sort((a, b) => a.flight.start - b.flight.start);
  }, [flight, frames, other]);
  const touchdowns = useMemo(
    () => pair?.map((p) => landings(p.frames)) || [],
    [pair]
  );
  const sides = useMemo(
    () =>
      pair?.map((p, i) => {
        const list = touchdowns[i];
        return digest(p.frames, list[picks[i] ?? list.length - 1]);
      }),
    [pair, touchdowns, picks]
  );
  const notes: string[] = [];
  if (pair) {
    const [a, b] = pair.map((p) => p.flight);
    const [x, y] = [owner(a), owner(b)];
    notes.push(
      x && x === y
        ? "Both flights are filed to the same ship in Hangar."
        : x && y
          ? "The flights are filed to two different ships of this model in Hangar."
          : "Same model. Hangar does not have both filed to one ship."
    );
    if (a.build !== b.build) notes.push("The game build differs.");
    if (a.partial || b.partial)
      notes.push("Part of the older recording has expired.");
  }
  const cell = (r: Reading, digits: number, unit: string) => (
    <td>
      {r.value == null ? "—" : r.value.toFixed(digits) + (unit && " " + unit)}
      {r.value != null && r.coverage < 0.95 && (
        <small>{Math.round(r.coverage * 100)}% measured</small>
      )}
    </td>
  );
  return (
    <section className="compare">
      <h2>Compare with another flight</h2>
      {others.length ? (
        <select
          aria-label="Flight to compare"
          value={other?.flight.id ?? ""}
          onChange={(e) => load(+e.target.value)}
        >
          <option value="">Choose a flight in the same ship</option>
          {others.map((f) => (
            <option key={f.id} value={f.id}>
              {when(f)} · {time(f.duration)}
            </option>
          ))}
        </select>
      ) : (
        <p>
          No other finished flight in this ship is saved. Recordings expire, so
          fly it again and compare the same day.
        </p>
      )}
      {message && <p role="status">{message}</p>}
      {pair && sides && (
        <>
          <p>
            {notes.join(" ")} Change is the later flight minus the earlier one.
            The recordings show what changed, not why.
          </p>
          <table>
            <thead>
              <tr>
                <th>Measurement</th>
                {pair.map((p, i) => (
                  <th key={i} className={i ? "b" : "a"}>
                    {i ? "Later" : "Earlier"}
                    <small>
                      {when(p.flight)}
                      {p.flight.id === flight.id ? " · open" : ""}
                    </small>
                  </th>
                ))}
                <th>Change</th>
              </tr>
            </thead>
            {(["Flight", "Fuel", "Approach", "Landing"] as const).map((g) => (
              <tbody key={g}>
                <tr className="cmp-group">
                  <th>
                    {g}
                    {g === "Approach" && (
                      <small>Last 10 seconds before touchdown</small>
                    )}
                  </th>
                  {g === "Landing" ? (
                    pair.map((_, i) => (
                      <td key={i}>
                        {touchdowns[i].length > 1 ? (
                          <select
                            aria-label={
                              (i ? "Later" : "Earlier") + " flight landing"
                            }
                            value={picks[i] ?? touchdowns[i].length - 1}
                            onChange={(e) => {
                              const next = picks.slice();
                              next[i] = +e.target.value;
                              choose(next);
                            }}
                          >
                            {touchdowns[i].map((l, n) => (
                              <option key={n} value={n}>
                                {time(l.t)}
                              </option>
                            ))}
                          </select>
                        ) : touchdowns[i].length ? (
                          time(touchdowns[i][0].t)
                        ) : (
                          "None recorded"
                        )}
                      </td>
                    ))
                  ) : (
                    <td colSpan={2} />
                  )}
                  <td />
                </tr>
                {measures
                  .filter((m) => m.group === g)
                  .map((m) => {
                    const [a, b] = sides.map(m.of),
                      d = change(m, a, b);
                    return (
                      <tr key={m.name}>
                        <th>{m.name}</th>
                        {cell(a, m.digits, m.unit)}
                        {cell(b, m.digits, m.unit)}
                        <td className={d ? "moved" : ""}>
                          {d == null
                            ? "—"
                            : d === 0
                              ? "Same"
                              : (d > 0 ? "+" : "−") +
                                Math.abs(d).toFixed(m.digits)}
                        </td>
                      </tr>
                    );
                  })}
              </tbody>
            ))}
          </table>
          {sides.some((d) => d.landing) && (
            <>
              <h3>Approach, lined up on touchdown</h3>
              <Traces sides={sides} />
            </>
          )}
        </>
      )}
    </section>
  );
}

import React, { useEffect, useMemo, useRef, useState } from "react";
import { charts, plot, time } from "./Analysis";
import { assemble, type Flight, type Recording } from "./Flights";
import type { Sample } from "./History";
import {
  analyze,
  mostly,
  none,
  reading,
  type Analysis,
  type Limits,
  type Look,
} from "./slowdowns";

const looks: Record<Look | "mixed", string> = {
  pc: "Looks like this PC",
  server: "Looks like the server",
  connection: "Looks like the connection",
  both: "PC and server slow together",
  unclear: "Only one frame rate to go by",
  mixed: "Mixed",
};
const why: Record<Look, string> = {
  pc: "your FPS fell while the server held its rate",
  server: "the server fell while your FPS held",
  connection: "ping rose while the frame rates held",
  both: "both fell at once",
  unclear: "the other reading was missing",
};
const choices: Record<keyof Limits, number[]> = {
  fps: [0, 20, 30, 45, 60, 90],
  server: [5, 10, 15, 20, 25],
  ping: [80, 100, 150, 200, 300],
};
const usual: Limits = { fps: 0, server: 15, ping: 150 };
const key = "dogleg.performance.limits";
function stored(): Limits {
  let saved: Partial<Limits> = {};
  try {
    saved = JSON.parse(localStorage.getItem(key) || "{}") || {};
  } catch {}
  const pick = (k: keyof Limits) =>
    choices[k].includes(saved[k] as number) ? saved[k]! : usual[k];
  return { fps: pick("fps"), server: pick("server"), ping: pick("ping") };
}
const rows = [
  { field: "fps", name: "Your FPS", unit: "", worst: "Slowest 5%" },
  { field: "server", name: "Server FPS", unit: "", worst: "Slowest 5%" },
  { field: "ping", name: "Ping", unit: " ms", worst: "Highest 5%" },
] as const;
const chart = (field: string) => charts.findIndex((c) => c[0] === field);
const show = (n: number | null, unit = "") =>
  n == null ? "—" : Math.round(n) + unit;
const span = (s: number) =>
  s < 60 ? s + " s" : Math.floor(s / 60) + " min " + (s % 60) + " s";

function Settings({
  limits,
  change,
  auto,
}: {
  limits: Limits;
  change: (l: Limits) => void;
  auto: number;
}) {
  const names = {
    fps: "Your FPS below",
    server: "Server FPS below",
    ping: "Ping above",
  };
  return (
    <div className="debrief-settings">
      {(Object.keys(names) as (keyof Limits)[]).map((k) => (
        <label key={k}>
          {names[k]}{" "}
          <select
            aria-label={names[k]}
            value={limits[k]}
            onChange={(e) => {
              const next = { ...limits, [k]: +e.target.value };
              change(next);
              try {
                localStorage.setItem(key, JSON.stringify(next));
              } catch {}
            }}
          >
            {choices[k].map((n) => (
              <option key={n} value={n}>
                {n
                  ? n + (k === "ping" ? " ms" : "")
                  : "60% of usual" + (auto ? " (" + auto + ")" : "")}
              </option>
            ))}
          </select>
        </label>
      ))}
    </div>
  );
}
function headline(a: Analysis) {
  if (!a.measured)
    return "The game's debug readings were off for this whole flight, so there is nothing to judge.";
  if (!a.slow) return "No slow seconds in " + span(a.measured) + " measured.";
  const look = mostly(a.totals);
  return (
    "Slow for " +
    span(a.slow) +
    " of " +
    span(a.measured) +
    " measured. " +
    (look === "mixed" || !look
      ? "No single cause stands out."
      : looks[look] + " most of that time: " + why[look] + ".")
  );
}
export function Performance({
  frames,
  review,
}: {
  frames: Sample[];
  review: (
    start: number,
    end: number,
    at: number,
    metric: number,
    pair: number
  ) => void;
}) {
  const [limits, change] = useState(stored),
    [page, turn] = useState(0);
  const a = useMemo(() => analyze(frames, limits), [frames, limits]);
  const end = frames[frames.length - 1].t;
  const lines = useMemo(() => {
    // A missing or zero reading breaks the line instead of dropping it to zero.
    const clean = frames.map((f) => ({
      ...f,
      fps: reading(f.fps),
      server: reading(f.server),
      ping: reading(f.ping),
    }));
    return rows.map((r) => plot(clean, chart(r.field), -1, 0, end).stats);
  }, [frames, end]);
  const off = a.total - a.measured;
  const at = (ms: number) => (100 * Math.min(end, ms)) / Math.max(1, end);
  return (
    <section className="performance">
      <h2>Performance</h2>
      <p className="perf-headline">{headline(a)}</p>
      {!!a.measured && (
        <>
          <div className="perf-rows">
            {rows.map((r, i) => (
              <div key={r.field} className="perf-row">
                <div>
                  <small>{r.name}</small>
                  <strong>{show(a[r.field].typical, r.unit)}</strong>
                  <span>
                    {r.worst}: {show(a[r.field].worst, r.unit)}
                  </span>
                  <span>{Math.round(a[r.field].coverage * 100)}% measured</span>
                </div>
                <div
                  className="trace-plot"
                  title="Select to see this moment in the replay"
                  onClick={(e) => {
                    const b = e.currentTarget.getBoundingClientRect(),
                      t = Math.max(
                        0,
                        Math.min(end, ((e.clientX - b.left) / b.width) * end)
                      );
                    review(
                      Math.max(0, t - 15000),
                      Math.min(end, t + 15000),
                      t,
                      chart(r.field),
                      chart(r.field === "fps" ? "server" : "fps")
                    );
                  }}
                >
                  {a.spells.map((s) => (
                    <i
                      key={s.start}
                      className={"spell " + s.look}
                      style={{
                        left: at(s.start) + "%",
                        width: at(s.end) - at(s.start) + "%",
                      }}
                    />
                  ))}
                  {lines[i].count ? (
                    <svg
                      viewBox="0 0 1000 100"
                      preserveAspectRatio="none"
                      aria-label={r.name + " over the flight"}
                    >
                      <path
                        d={lines[i].line}
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.5"
                        vectorEffect="non-scaling-stroke"
                      />
                    </svg>
                  ) : (
                    <span>No readings</span>
                  )}
                </div>
              </div>
            ))}
          </div>
          {!!off && (
            <p>
              No debug readings for {span(off)}. Those parts are gaps, not
              zeros.
            </p>
          )}
          <Settings
            limits={limits}
            change={(l) => {
              change(l);
              turn(0);
            }}
            auto={Math.round((a.fps.typical ?? 0) * 0.6)}
          />
          <div className="perf-totals">
            {(Object.keys(why) as Look[])
              .filter((k) => a.totals[k])
              .map((k) => (
                <span key={k} className={k}>
                  {looks[k]} · {span(a.totals[k])}
                </span>
              ))}
          </div>
          {a.spells.slice(page * 6, page * 6 + 6).map((s) => (
            <button
              className={"review-run perf-spell " + s.look}
              key={s.start}
              onClick={() =>
                review(
                  Math.max(0, s.start - 5000),
                  Math.min(end, s.end + 5000),
                  Math.min(end, s.start),
                  s.look === "connection" ? chart("ping") : chart("fps"),
                  chart("server")
                )
              }
            >
              <span>
                {time(s.start)} – {time(Math.min(end, s.end))}
              </span>
              <strong>{looks[s.look]}</strong>
              <span>
                FPS {show(s.low.fps)} · server {show(s.low.server)}
              </span>
              <span>ping {show(s.low.ping, " ms")} ›</span>
            </button>
          ))}
          {a.spells.length > 6 && (
            <div className="debrief-settings">
              <button disabled={!page} onClick={() => turn(page - 1)}>
                Previous
              </button>
              {page + 1} / {Math.ceil(a.spells.length / 6)}
              <button
                disabled={(page + 1) * 6 >= a.spells.length}
                onClick={() => turn(page + 1)}
              >
                Next
              </button>
            </div>
          )}
          <p>
            {a.brief
              ? a.brief +
                (a.brief === 1 ? " dip" : " dips") +
                " of a single second not listed. "
              : ""}
            Each second counts by its middle reading. The call rests on which
            readings fell together, so it is a sign, not proof.{" "}
            {Math.round(a.paired * 100)}% of the flight has both frame rates.
          </p>
        </>
      )}
    </section>
  );
}

/** The same report over every saved flight, one at a time. */
export function PerformanceHistory({
  list,
  read,
  open,
}: {
  list: Flight[];
  read: (id: number) => Promise<Recording>;
  open: (f: Flight) => void;
}) {
  const [found, set] = useState<{ flight: Flight; a: Analysis }[]>([]),
    [message, say] = useState(""),
    [busy, work] = useState(false);
  const turn = useRef(0);
  useEffect(
    () => () => {
      turn.current++;
    },
    []
  );
  const ready = list.filter((f) => f.closed && f.parts.length);
  async function run() {
    const mine = ++turn.current,
      limits = stored();
    let failed = 0;
    set([]);
    work(true);
    for (const [n, flight] of ready.entries()) {
      say("Reading flight " + (n + 1) + " of " + ready.length + "…");
      try {
        const result = await assemble(
          flight,
          async (id) => {
            const clip = await read(id);
            // Leave the recorder room to keep up with a flight in progress.
            await new Promise((done) => setTimeout(done, 150));
            return clip;
          },
          () => mine === turn.current
        );
        if (mine !== turn.current) return;
        if (!result) {
          failed++;
          continue;
        }
        const a = analyze(result.recording.frames, limits);
        set((old) => [...old, { flight, a }]);
      } catch {
        if (mine !== turn.current) return;
        failed++;
      }
    }
    work(false);
    say(failed ? failed + " could not be read and are left out." : "");
  }
  const totals = none();
  let measured = 0,
    slow = 0;
  for (const { a } of found) {
    measured += a.measured;
    slow += a.slow;
    for (const k of Object.keys(totals) as Look[]) totals[k] += a.totals[k];
  }
  const most = mostly(totals);
  return (
    <div className="perf-history">
      <h2>Performance across saved flights</h2>
      <p>
        When your FPS, the server's FPS or the ping dropped, and whether it
        looks like the server or this PC. The history of your FPS over all play,
        also on foot, is under Performance in the page menu.
      </p>
      <button
        disabled={!busy && !ready.length}
        onClick={() => {
          if (!busy) return void run();
          turn.current++;
          work(false);
          say("Stopped.");
        }}
      >
        {busy ? "Stop" : found.length ? "Check again" : "Check saved flights"}
      </button>
      {message && <p role="status">{message}</p>}
      {!!found.length && (
        <>
          <p className="perf-headline">
            {!measured
              ? "The game's debug readings were off in all of these flights."
              : "Slow for " +
                span(slow) +
                " of " +
                span(measured) +
                " measured. " +
                (!most
                  ? ""
                  : most === "mixed"
                    ? "No single cause stands out."
                    : looks[most] + " most of that time.")}
          </p>
          <table>
            <thead>
              <tr>
                <th>Flight</th>
                <th>FPS</th>
                <th>Server</th>
                <th>Ping</th>
                <th>Slow</th>
                <th>Mostly</th>
              </tr>
            </thead>
            <tbody>
              {found.map(({ flight, a }) => {
                const look = mostly(a.totals);
                return (
                  <tr key={flight.id}>
                    <th>
                      <button onClick={() => open(flight)}>
                        {flight.ship || "Vehicle"}
                        <small>{new Date(flight.start).toLocaleString()}</small>
                      </button>
                    </th>
                    <td>{show(a.fps.typical)}</td>
                    <td>{show(a.server.typical)}</td>
                    <td>{show(a.ping.typical, " ms")}</td>
                    <td>{a.measured ? span(a.slow) : "—"}</td>
                    <td>
                      {!a.measured
                        ? "Readings off"
                        : look
                          ? looks[look]
                          : "Steady"}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </>
      )}
    </div>
  );
}

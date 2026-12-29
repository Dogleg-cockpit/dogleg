import React, { useMemo, useState } from "react";
import { charts, time } from "./Analysis";
import type { Sample } from "./History";

const measures = [
  {
    field: "shield",
    label: "Shields",
    unit: "%",
    defaultLimit: 30,
    limits: [10, 20, 25, 30, 40, 50],
    pair: "health",
  },
  {
    field: "boost",
    label: "Boost",
    unit: "%",
    defaultLimit: 20,
    limits: [5, 10, 15, 20, 25, 30],
    pair: "speed",
  },
  {
    field: "fps",
    label: "Client FPS",
    unit: "fps",
    defaultLimit: 30,
    limits: [20, 25, 30, 45, 60, 90, 120],
    pair: "server",
  },
] as const;
type Measure = (typeof measures)[number];
type Run = {
  start: number;
  end: number;
  low: number;
  at: number;
  partial: boolean;
  recovered?: number;
};
const key = "dogleg.review.limits";
function preferences() {
  let stored: number[] = [];
  try {
    stored = JSON.parse(localStorage.getItem(key) || "[]");
  } catch {}
  return measures.map((m, i): number =>
    m.limits.some((n) => n === stored?.[i]) ? stored[i] : m.defaultLimit
  );
}
function duration(ms: number) {
  return ms >= 60000 ? time(ms) : (ms / 1000).toFixed(2) + " s";
}

export function intervals(frames: Sample[], m: Measure, limit: number) {
  const runs: Run[] = [];
  let prev: Sample | undefined, run: Run | undefined, waiting: Run | undefined;
  let observed = 0,
    below = 0,
    readings = 0;
  const factor = m.unit === "%" ? 100 : 1;
  for (const frame of frames) {
    const raw = frame[m.field];
    if (prev && frame.seq === prev.seq && frame.t - prev.t <= 1500) continue;
    const dt = prev ? frame.t - prev.t : 0;
    if (
      !prev ||
      frame.seq <= prev.seq ||
      dt <= 0 ||
      dt > 1500 ||
      raw == null ||
      !Number.isFinite(raw)
    ) {
      run = undefined;
      waiting = undefined;
    } else {
      observed += dt;
      // Hold the previous measurement until the next valid sample.
      if (run) {
        run.end = frame.t;
        below += dt;
      }
    }
    if (raw == null || !Number.isFinite(raw)) {
      prev = undefined;
      continue;
    }
    prev = frame;
    readings++;
    const value = raw * factor;
    // Account for float32 telemetry around an exact integer percent.
    if (value < limit - 0.00001) {
      if (!run) {
        run = {
          start: frame.t,
          end: frame.t,
          at: frame.t,
          low: value,
          partial: true,
        };
        runs.push(run);
        if (m.field === "shield") waiting = run;
      }
      if (value < run.low) {
        run.low = value;
        run.at = frame.t;
      }
    } else {
      if (run) run.partial = false;
      run = undefined;
      if (waiting && value >= 89.99999) {
        waiting.recovered = frame.t;
        waiting = undefined;
      }
    }
  }
  return { runs, below, observed, readings };
}

export function Debrief({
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
  const [limits, set] = useState(preferences),
    [selected, choose] = useState(0),
    [page, turn] = useState(0);
  const reports = useMemo(
    () => measures.map((m, i) => intervals(frames, m, limits[i])),
    [frames, limits]
  );
  const report = reports[selected],
    m = measures[selected];
  const offset = page * 6;
  const stamp = (v: number) => v.toFixed(1) + (m.unit === "%" ? "%" : " fps");
  return (
    <section className="debrief">
      <h2>Flight debrief</h2>
      <div className="review-meters">
        {measures.map((metric, i) => {
          const r = reports[i];
          return (
            <button
              key={metric.field}
              aria-pressed={selected === i}
              onClick={() => {
                choose(i);
                turn(0);
              }}
            >
              <small>
                {metric.label} below {limits[i]}
                {metric.unit === "%" ? "%" : " fps"}
              </small>
              <strong>{r.observed ? duration(r.below) : "—"}</strong>
              <span>
                {r.readings
                  ? r.runs.length +
                    " low " +
                    (r.runs.length === 1 ? "interval" : "intervals") +
                    " · " +
                    duration(r.observed) +
                    " observed"
                  : "No readings"}
              </span>
              <i>
                <b
                  style={{
                    width:
                      (r.observed ? (100 * r.below) / r.observed : 0) + "%",
                  }}
                />
              </i>
            </button>
          );
        })}
      </div>
      <div className="debrief-settings">
        <label>
          {m.label} below{" "}
          <select
            aria-label="Debrief threshold"
            value={limits[selected]}
            onChange={(e) => {
              const next = limits.slice();
              next[selected] = Number(e.target.value);
              set(next);
              turn(0);
              try {
                localStorage.setItem(key, JSON.stringify(next));
              } catch {}
            }}
          >
            {m.limits.map((n) => (
              <option key={n} value={n}>
                {n}
                {m.unit === "%" ? "%" : " fps"}
              </option>
            ))}
          </select>
        </label>
        <span>Whole flight · Gaps excluded · Select an interval to review</span>
      </div>
      {report.runs.slice(offset, offset + 6).map((r, i) => (
        <button
          className="review-run"
          key={i}
          onClick={() => {
            review(
              Math.max(0, r.start - 5000),
              Math.min(
                frames[frames.length - 1].t,
                (r.recovered ?? r.end) + 5000
              ),
              r.at,
              charts.findIndex((c) => c[0] === m.field),
              charts.findIndex((c) => c[0] === m.pair)
            );
          }}
        >
          <span>
            {time(r.start)} – {time(r.end)}
          </span>
          <strong>
            {stamp(r.low)} <small>at {time(r.at)}</small>
          </strong>
          <span>
            {duration(r.end - r.start)}
            {r.partial ? " · partial" : ""}
          </span>
          <span>
            {m.field === "shield"
              ? r.recovered != null
                ? "90% at " +
                  time(r.recovered) +
                  " · " +
                  duration(r.recovered - r.at) +
                  " from low"
                : "90% recovery unconfirmed"
              : m.field === "fps"
                ? "Compare server FPS"
                : "Compare speed"}{" "}
            ›
          </span>
        </button>
      ))}
      {!report.runs.length && (
        <p>
          {!report.readings
            ? "This measurement is unavailable."
            : "No readings below this threshold."}
        </p>
      )}
      {report.runs.length > 6 && (
        <div className="debrief-settings">
          <button disabled={!page} onClick={() => turn(page - 1)}>
            Previous
          </button>{" "}
          {page + 1} / {Math.ceil(report.runs.length / 6)}{" "}
          <button
            disabled={offset + 6 >= report.runs.length}
            onClick={() => turn(page + 1)}
          >
            Next
          </button>
        </div>
      )}
    </section>
  );
}

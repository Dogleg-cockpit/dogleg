import React, { useMemo } from "react";
import type { Sample } from "./History";
export const time = (ms: number) =>
  Math.floor(ms / 60000) +
  ":" +
  String(Math.floor(ms / 1000) % 60).padStart(2, "0") +
  "." +
  Math.floor((ms % 1000) / 100);
export const charts = [
  ["speed", "Speed", "m/s"],
  ["altitude", "Altitude", "m"],
  ["climb", "Vertical", "m/s"],
  ["shield", "Shields", "%"],
  ["health", "Vehicle health", "%"],
  ["boost", "Boost", "%"],
  ["h2", "Hydrogen", "%"],
  ["qt", "Quantum fuel", "%"],
  ["fps", "Client FPS", "fps"],
  ["server", "Server FPS", "fps"],
  ["ping", "Latency", "ms"],
  ["g", "G-force", "G"],
  ["radar", "Terrain clearance", "m"],
  ["distance", "QT remaining", "m"],
] as const;
function interrupted(a: Sample, b: Sample) {
  return b.seq < a.seq || b.t - a.t > 1500;
}
export function plot(
  frames: Sample[],
  primary: number,
  other: number,
  start: number,
  end: number
) {
  function series(metric: number) {
    const [field, label, unit] = charts[metric],
      factor = unit === "%" ? 100 : 1;
    let min = Infinity,
      max = -Infinity,
      hi = 0,
      lo = 0,
      count = 0;
    const values = frames.map((f, i) => {
      const n = f[field];
      if (f.t < start || f.t > end || n == null) return null;
      const v = n * factor;
      if (v < min) {
        min = v;
        lo = i;
      }
      if (v > max) {
        max = v;
        hi = i;
      }
      count++;
      return v;
    });
    return {
      field,
      label,
      unit,
      factor,
      min,
      max,
      hi,
      lo,
      count,
      values,
      line: "",
      range: "No data",
    };
  }
  const stats = series(primary),
    second = other >= 0 ? series(other) : null;
  for (const s of second ? [stats, second] : [stats]) {
    if (!s.count) continue;
    const shared = second && stats.unit === second.unit;
    const min = shared ? Math.min(stats.min, second!.min) : s.min,
      max = shared ? Math.max(stats.max, second!.max) : s.max;
    s.range =
      s.label + " " + min.toFixed(1) + "–" + max.toFixed(1) + " " + s.unit;
    // Each display column keeps the first, both extrema and the last sample in order.
    // Analysis and the scrubber continue to use every original measurement.
    let begin = true,
      first = -1,
      last = -1,
      low = -1,
      high = -1,
      column = -1;
    const x = (i: number) =>
      ((frames[i].t - start) * 1000) / Math.max(1, end - start);
    function emit(i: number) {
      const v = s.values[i]!;
      s.line +=
        (begin ? "M" : "L") +
        x(i).toFixed(2) +
        " " +
        (max === min ? 50 : 94 - (88 * (v - min)) / (max - min)).toFixed(2);
      begin = false;
    }
    function flush() {
      if (first < 0) return;
      emit(first);
      const a = Math.min(low, high),
        b = Math.max(low, high);
      if (a > first && a < last) emit(a);
      if (b > a && b < last) emit(b);
      if (last > first) emit(last);
      first = -1;
    }
    s.values.forEach((v, i) => {
      if (v == null || (i && interrupted(frames[i - 1], frames[i]))) {
        flush();
        begin = true;
        if (v == null) return;
      }
      const bin = Math.floor(x(i));
      if (bin !== column) flush();
      if (first === -1) {
        first = low = high = i;
        column = bin;
      }
      last = i;
      if (v < s.values[low]!) low = i;
      if (v > s.values[high]!) high = i;
    });
    flush();
  }
  return { stats, second };
}
export function summary(frames: Sample[]) {
  const out: { name: string; t: number; value: string }[] = [];
  for (const [field, name, factor, unit] of [
    ["speed", "Peak speed", 1, " m/s"],
    ["shield", "Low shield", 100, "%"],
    ["boost", "Low boost", 100, "%"],
    ["fps", "Low FPS", 1, " fps"],
  ] as const) {
    let best = field === "speed" ? -Infinity : Infinity,
      t = 0;
    for (const f of frames) {
      const n = f[field];
      if (n != null && (field === "speed" ? n > best : n < best)) {
        best = n;
        t = f.t;
      }
    }
    if (Number.isFinite(best))
      out.push({ name, t, value: (best * factor).toFixed(1) + unit });
  }
  for (const field of ["h2", "qt"] as const) {
    const first = frames[0][field],
      last = frames[frames.length - 1][field];
    if (first != null && last != null && frames.length > 1)
      out.push({
        name: (field === "h2" ? "H₂" : "QT") + " net",
        t: frames[frames.length - 1].t,
        value: ((last - first) * 100).toFixed(1) + " pp",
      });
  }
  return out;
}
export function landings(frames: Sample[]) {
  const list = [];
  for (let i = 1; i < frames.length; i++) {
    const f = frames[i],
      prev = frames[i - 1];
    if (
      prev.landed !== false ||
      f.landed !== true ||
      prev.seq === f.seq ||
      interrupted(prev, f)
    )
      continue;
    let start = i - 1;
    while (
      start > 0 &&
      frames[start - 1].landed === false &&
      f.t - frames[start - 1].t <= 10000 &&
      !interrupted(frames[start - 1], frames[start])
    )
      start--;
    const vertical: number[] = [];
    for (let j = start; j < i; j++) {
      const rate = frames[j].climb;
      if (rate != null && (j === start || frames[j].seq !== frames[j - 1].seq))
        vertical.push(rate);
    }
    const mean = vertical.reduce((a, b) => a + b, 0) / vertical.length;
    const deviation = Math.sqrt(
      vertical.reduce((a, b) => a + (b - mean) ** 2, 0) / vertical.length
    );
    const length = f.t - frames[start].t;
    list.push({
      i,
      t: f.t,
      from: frames[start].t,
      to: Math.min(f.t + 2000, frames[frames.length - 1].t),
      length,
      prev,
      vertical,
      deviation,
    });
  }
  return list;
}
export function Approach({
  frames,
  focus,
}: {
  frames: Sample[];
  focus: (start: number, end: number, t: number) => void;
}) {
  const rows = useMemo(() => landings(frames), [frames]);
  const value = (x?: number | null) =>
    x == null ? "—" : x.toFixed(2) + " m/s";
  return (
    <section className="approach">
      <h2>Landing analysis · {rows.length}</h2>
      {rows.length === 0 ? (
        <p>No continuous airborne-to-landed transition in this flight.</p>
      ) : (
        <>
          <p>
            Last airborne readings before the landed flag. Vertical spread is
            the standard deviation over up to 10 seconds of approach. These are
            sampled values, not impact speed.
          </p>
          {rows.map(({ i, t, from, to, length, prev, vertical, deviation }) => (
            <div className="approach-row" key={i}>
              <button onClick={() => focus(from, to, t)}>
                Focus {time(t)}
              </button>
              <span>
                <small>Vertical</small>
                {value(prev.climb)}
              </span>
              <span>
                <small>Speed</small>
                {value(prev.speed)}
              </span>
              <span>
                <small>Gear</small>
                {["—", "Retracted", "Deploying", "Deployed", "Retracting"][
                  prev.gear ?? 0
                ] || "—"}
              </span>
              <span>
                <small>Vertical spread</small>
                {value(
                  vertical.length >= 3 && length >= 1000 ? deviation : null
                )}
              </span>
              <span>
                <small>{length < 9500 ? "Partial approach" : "Approach"}</small>
                {(length / 1000).toFixed(1)}s · {vertical.length} readings
              </span>
            </div>
          ))}
        </>
      )}
    </section>
  );
}

import type { Sample } from "./History";
import { landings } from "./Analysis";
import { transits } from "./Flights";

export type Landing = ReturnType<typeof landings>[number];
export type Reading = { value: number | null; coverage: number };
export type Measure = {
  group: "Flight" | "Fuel" | "Approach" | "Landing";
  name: string;
  unit: string;
  digits: number;
  of: (f: Digest) => Reading;
};
/** How far before touchdown the aligned traces reach. */
export const LEAD = 30000;

const joined = (a: Sample, b: Sample) =>
  b.seq > a.seq && b.t > a.t && b.t - a.t <= 1500;

/**
 * Tank levels without the zeros the game sends while the engines are off. It
 * snaps to exactly empty and back, so a zero right after a level above 5% is
 * no reading. The server drops these since 22 Dec. Older recordings hold them.
 */
export function levels(frames: Sample[], field: "h2" | "qt") {
  let last: number | null = null;
  return frames.map((f) => {
    const n = f[field];
    if (n == null || !Number.isFinite(n)) return null;
    if (field === "h2" && n === 0 && (last == null || last > 0.05)) return null;
    return (last = n);
  });
}
/** Fuel burned and fuel added, in percent of the tank. */
export function fuel(list: (number | null)[]) {
  let ref: number | null = null,
    used = 0,
    added = 0,
    seen = 0;
  for (const n of list) {
    if (n == null) continue;
    seen++;
    if (ref == null) ref = n;
    else if (n < ref) {
      used += ref - n;
      ref = n;
      // A rise this small is noise in the reading, not a refuel.
    } else if (n > ref + 0.002) {
      added += n - ref;
      ref = n;
    }
  }
  return {
    used: seen > 1 ? used * 100 : null,
    added: seen > 1 ? added * 100 : null,
    coverage: list.length ? seen / list.length : 0,
  };
}
/** The continuous airborne samples before a touchdown, newest last. */
export function lead(frames: Sample[], landing: Landing, reach = LEAD) {
  let start = landing.i - 1;
  while (
    start > 0 &&
    frames[start - 1].landed === false &&
    landing.t - frames[start - 1].t <= reach &&
    joined(frames[start - 1], frames[start])
  )
    start--;
  return frames.slice(start, landing.i);
}
export type Digest = {
  frames: Sample[];
  landing?: Landing;
  approach: Sample[];
  h2: ReturnType<typeof fuel>;
  qt: ReturnType<typeof fuel>;
  airborne: number;
  flown: number;
  known: number;
  mean: number | null;
  jumps: number;
  traveling: number;
};
export function digest(frames: Sample[], landing?: Landing): Digest {
  let airborne = 0,
    known = 0,
    distance = 0,
    timed = 0;
  for (let i = 1; i < frames.length; i++) {
    const a = frames[i - 1],
      b = frames[i];
    if (!joined(a, b) || a.landed == null) continue;
    const dt = b.t - a.t;
    known += dt;
    if (a.landed) continue;
    airborne += dt;
    // Quantum travel would drown the speed the pilot flew.
    if (a.speed != null && a.quantum !== 4) {
      distance += a.speed * dt;
      timed += dt;
    }
  }
  const { legs, observed } = transits(frames);
  const flown = frames.length ? frames[frames.length - 1].t - frames[0].t : 0;
  return {
    frames,
    landing,
    // The same ten seconds the landing analysis uses.
    approach: landing ? lead(frames, landing, 10000) : [],
    h2: fuel(levels(frames, "h2")),
    qt: fuel(levels(frames, "qt")),
    airborne,
    flown,
    known,
    mean: timed ? distance / timed : null,
    jumps: legs.length,
    traveling: observed,
  };
}
const none: Reading = { value: null, coverage: 0 };
const share = (part: number, whole: number) =>
  whole > 0 ? Math.min(1, part / whole) : 0;
/** One figure over the approach, with the share of samples that had it. */
function over(
  d: Digest,
  field: "speed" | "climb",
  of: (list: number[]) => number
): Reading {
  const list = d.approach
    .map((f) => f[field])
    .filter((n): n is number => n != null && Number.isFinite(n));
  return list.length < 3
    ? none
    : { value: of(list), coverage: share(list.length, d.approach.length) };
}
const mean = (l: number[]) => l.reduce((a, b) => a + b, 0) / l.length;
const at = (n?: number | null): Reading =>
  n == null ? none : { value: n, coverage: 1 };
export const measures: Measure[] = [
  {
    group: "Flight",
    name: "Recorded",
    unit: "min",
    digits: 1,
    of: (d) => at(d.flown / 60000),
  },
  {
    group: "Flight",
    name: "Airborne",
    unit: "min",
    digits: 1,
    of: (d) => ({
      value: d.known ? d.airborne / 60000 : null,
      coverage: share(d.known, d.flown),
    }),
  },
  {
    group: "Flight",
    name: "Average speed outside quantum",
    unit: "m/s",
    digits: 0,
    of: (d) => ({ value: d.mean, coverage: share(d.known, d.flown) }),
  },
  {
    group: "Fuel",
    name: "Hydrogen used",
    unit: "% of tank",
    digits: 1,
    of: (d) => ({ value: d.h2.used, coverage: d.h2.coverage }),
  },
  {
    group: "Fuel",
    name: "Hydrogen per 10 min airborne",
    unit: "% of tank",
    digits: 1,
    // Under a minute in the air says nothing about a rate.
    of: (d) => ({
      value:
        d.h2.used == null || d.airborne < 60000
          ? null
          : (d.h2.used * 600000) / d.airborne,
      coverage: Math.min(d.h2.coverage, share(d.known, d.flown)),
    }),
  },
  {
    group: "Fuel",
    name: "Hydrogen added",
    unit: "% of tank",
    digits: 1,
    of: (d) => ({ value: d.h2.added, coverage: d.h2.coverage }),
  },
  {
    group: "Fuel",
    name: "Quantum fuel used",
    unit: "% of tank",
    digits: 1,
    of: (d) => ({ value: d.qt.used, coverage: d.qt.coverage }),
  },
  {
    group: "Fuel",
    name: "Quantum jumps",
    unit: "",
    digits: 0,
    of: (d) => at(d.jumps),
  },
  {
    group: "Fuel",
    name: "Time in quantum",
    unit: "min",
    digits: 1,
    of: (d) => at(d.traveling / 60000),
  },
  {
    group: "Approach",
    name: "Average speed",
    unit: "m/s",
    digits: 1,
    of: (d) => over(d, "speed", mean),
  },
  {
    group: "Approach",
    name: "Fastest sink",
    unit: "m/s",
    digits: 1,
    of: (d) => over(d, "climb", (l) => Math.max(0, -Math.min(...l))),
  },
  {
    group: "Approach",
    name: "Vertical spread",
    unit: "m/s",
    digits: 2,
    of: (d) =>
      over(d, "climb", (l) => {
        const m = mean(l);
        return Math.sqrt(mean(l.map((n) => (n - m) ** 2)));
      }),
  },
  {
    group: "Landing",
    name: "Vertical before touchdown",
    unit: "m/s",
    digits: 2,
    of: (d) => at(d.landing?.prev.climb),
  },
  {
    group: "Landing",
    name: "Speed before touchdown",
    unit: "m/s",
    digits: 2,
    of: (d) => at(d.landing?.prev.speed),
  },
  {
    group: "Landing",
    name: "Gear down before touchdown",
    unit: "s",
    digits: 1,
    of: (d) => {
      if (!d.landing) return none;
      const list = lead(d.frames, d.landing, 600000);
      let i = list.length;
      while (i > 0 && list[i - 1].gear === 3) i--;
      // Down since before the first airborne sample: the moment is unknown.
      return i === list.length || i === 0
        ? none
        : at((d.landing.t - list[i].t) / 1000);
    },
  },
];
/** Later minus earlier, or nothing when either flight lacks the reading. */
export function change(m: Measure, a: Reading, b: Reading) {
  if (a.value == null || b.value == null) return null;
  // Compare what is shown, so the change always adds up on screen.
  const k = 10 ** m.digits;
  return (Math.round(b.value * k) - Math.round(a.value * k)) / k;
}

import type { Sample } from "./History";

export type Segment = {
  id: number;
  ship: string;
  class?: string;
  token?: string;
  start: number;
  duration: number;
  count: number;
  gaps: number;
  duplicates: number;
  marks: number;
  build: string;
  schema: string;
  closed: number;
  flight?: string;
  part?: number;
  offset?: number;
};
export type Flight = Segment & { parts: Segment[]; partial: boolean };
export type Recording = { frames: Sample[]; markers: number[] };

export function flights<T extends Segment>(rows: T[]) {
  const groups = new Map<string, T[]>();
  for (const r of rows) {
    const key = r.flight || "legacy-" + r.id;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key)!.push(r);
  }
  return Array.from(groups.values(), (all) => {
    all.sort((a, b) => a.id - b.id);
    const first = all[0],
      last = all[all.length - 1];
    const sum = (k: "marks" | "count" | "gaps" | "duplicates") =>
      all.reduce((n, r) => n + r[k], 0);
    return {
      ...first,
      parts: all.filter((s) => s.closed),
      closed: last.closed,
      partial: all.some((s, i) => s.part != null && s.part !== i + 1),
      duration: (last.offset || 0) - (first.offset || 0) + last.duration,
      count: sum("count"),
      marks: sum("marks"),
      gaps: sum("gaps"),
      duplicates: sum("duplicates"),
    };
  });
}

// Decrypt one segment per request, preserving actual capture time across splits.
export async function assemble(
  flight: Flight,
  read: (id: number) => Promise<Recording>,
  progress: (i: number) => boolean
) {
  const frames: Sample[] = [],
    markers: number[] = [];
  let gaps = 0,
    duplicates = 0;
  for (const [i, s] of flight.parts.entries()) {
    if (!progress(i)) return;
    const clip = await read(s.id);
    if (!clip.frames.length) throw Error("Empty recording");
    const offset = (s.offset || 0) - (flight.offset || 0);
    for (const index of clip.markers) markers.push(frames.length + index);
    for (const f of clip.frames) {
      f.t += offset;
      const last = frames[frames.length - 1];
      if (last) {
        if (last.t > f.t || last.seq > f.seq)
          throw Error("Recording timeline out of order");
        if (f.seq === last.seq) duplicates++;
        else gaps += f.seq - last.seq - 1;
      }
      frames.push(f);
    }
  }
  return {
    session: { ...flight, count: frames.length, gaps, duplicates },
    recording: { frames, markers },
  };
}
export type Transit = {
  start: number;
  end: number;
  entry: boolean;
  exit: boolean;
  remaining?: number | null;
};
export function transits(frames: Sample[]) {
  const legs: Transit[] = [];
  let leg: Transit | undefined,
    observed = 0;
  for (let i = 0; i < frames.length; i++) {
    const f = frames[i],
      p = frames[i - 1];
    if (p && f.seq === p.seq && f.t - p.t <= 1500) continue;
    const adjacent = p && f.t - p.t <= 1500 && f.seq > p.seq;
    if (!adjacent || !f.quantum) leg = undefined;
    if (f.quantum === 4) {
      if (!leg) {
        leg = {
          start: f.t,
          end: f.t,
          entry: !!(adjacent && p.quantum && p.quantum !== 4),
          exit: false,
        };
        legs.push(leg);
      }
      leg.end = f.t;
      leg.remaining = f.distance;
    } else if (leg) {
      leg.end = f.t;
      leg.exit = true;
      leg = undefined;
    }
  }
  observed = legs.reduce((total, l) => total + l.end - l.start, 0);
  return { legs, observed };
}

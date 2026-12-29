import type { Sample } from "./History";
import type { Kill, Lost } from "./Fights";

/** What a sample says about a fight, as bits in `fire`. */
export const HIT = 1,
  MISSILE = 2,
  SHOTS = 4;
/** Quiet this long ends a fight. */
const QUIET = 30000;
export type Bout = {
  start: number;
  end: number;
  /** Lowest shield and hull seen, from 0 to 1. */
  shield: number | null;
  hull: number | null;
  /** Hull lost from the start to the end. */
  damage: number | null;
  missile: boolean;
  shots: boolean;
  hit: boolean;
  kills: string[];
  lost: boolean;
};
type Log = { kills: Kill[]; lost: Lost[] };

/** When a moment of the game's log was in this recording. */
export function moment(frames: Sample[], at: number) {
  let best: Sample | undefined;
  for (const f of frames)
    if (f.utc && (!best || Math.abs(f.utc - at) < Math.abs(best.utc! - at)))
      best = f;
  // The last frames of a lost ship can be a few seconds before the log's line.
  return best && Math.abs(best.utc! - at) < 5000 ? best.t : null;
}
/** Shots, hits, missile warnings and kills that follow each other closely.
 *  Recordings before 28 Dec 2026 hold only what the log adds. */
export function bouts(frames: Sample[], log?: Log): Bout[] {
  const signs: { t: number; fire: number; kill?: string; lost?: boolean }[] =
    [];
  for (const f of frames) if (f.fire) signs.push({ t: f.t, fire: f.fire });
  for (const k of log?.kills || []) {
    const t = moment(frames, k.at);
    if (t != null) signs.push({ t, fire: 0, kill: k.ship });
  }
  for (const l of log?.lost || []) {
    const t = moment(frames, l.at);
    if (t != null) signs.push({ t, fire: 0, lost: true });
  }
  signs.sort((a, b) => a.t - b.t);
  const list: Bout[] = [];
  let now: Bout | undefined;
  for (const s of signs) {
    if (!now || s.t - now.end > QUIET)
      list.push(
        (now = {
          start: s.t,
          end: s.t,
          shield: null,
          hull: null,
          damage: null,
          missile: false,
          shots: false,
          hit: false,
          kills: [],
          lost: false,
        })
      );
    now.end = s.t;
    now.hit ||= !!(s.fire & HIT);
    now.missile ||= !!(s.fire & MISSILE);
    now.shots ||= !!(s.fire & SHOTS);
    now.lost ||= !!s.lost;
    if (s.kill) now.kills.push(s.kill);
  }
  for (const b of list) {
    const within = frames.filter((f) => f.t >= b.start && f.t <= b.end);
    const low = (key: "shield" | "health") => {
      const all = within.map((f) => f[key]).filter((n) => n != null);
      return all.length ? Math.min(...(all as number[])) : null;
    };
    b.shield = low("shield");
    b.hull = low("health");
    const first = within.find((f) => f.health != null)?.health;
    if (first != null && b.hull != null) b.damage = Math.max(0, first - b.hull);
  }
  // A single burst at nothing, such as a test of the guns, is no fight.
  return list.filter(
    (b) =>
      b.hit || b.missile || b.kills.length || b.lost || b.end - b.start > 5000
  );
}

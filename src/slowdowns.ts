import type { Sample } from "./History";

export type Look = "pc" | "server" | "connection" | "both" | "unclear";
type Field = "fps" | "server" | "ping";
/** Limits as the pilot picks them. A client limit of 0 follows the flight. */
export type Limits = { fps: number; server: number; ping: number };
export type Second = Record<Field, number | null>;
export type Spell = {
  start: number;
  end: number;
  look: Look | "mixed";
  low: Second;
  /** Seconds past a limit inside the spell. */
  slow: number;
};
export type Spread = {
  typical: number | null;
  worst: number | null;
  coverage: number;
};
const fields = ["fps", "server", "ping"] as const;

/** The game sends no debug readings while they are off. A zero is none too. */
export const reading = (n?: number | null) =>
  n != null && Number.isFinite(n) && n > 0 ? n : null;
function rank(list: number[], share: number) {
  if (!list.length) return null;
  const sorted = list.slice().sort((a, b) => a - b);
  return sorted[
    Math.min(
      sorted.length - 1,
      Math.max(0, Math.ceil(share * sorted.length) - 1)
    )
  ];
}
/** The middle reading of every second, so one odd frame is no slowdown. */
export function seconds(frames: Sample[]): Second[] {
  const bins: Record<Field, number[]>[] = [];
  for (const f of frames) {
    const bin = (bins[Math.floor(f.t / 1000)] ??= {
      fps: [],
      server: [],
      ping: [],
    });
    for (const k of fields) {
      const n = reading(f[k]);
      if (n != null) bin[k].push(n);
    }
  }
  return Array.from(bins, (bin) => ({
    fps: bin ? rank(bin.fps, 0.5) : null,
    server: bin ? rank(bin.server, 0.5) : null,
    ping: bin ? rank(bin.ping, 0.5) : null,
  }));
}
/** What a slow second looks like, "ok", or null without any reading. */
export function judge(s: Second, l: Limits): Look | "ok" | null {
  const client = s.fps != null && s.fps < l.fps,
    host = s.server != null && s.server < l.server;
  if (client) return host ? "both" : s.server == null ? "unclear" : "pc";
  if (host) return s.fps == null ? "unclear" : "server";
  if (s.ping != null && s.ping > l.ping) return "connection";
  return fields.every((k) => s[k] == null) ? null : "ok";
}
export const none = (): Record<Look, number> => ({
  pc: 0,
  server: 0,
  connection: 0,
  both: 0,
  unclear: 0,
});
export function analyze(frames: Sample[], picked: Limits) {
  const list = seconds(frames);
  const spread = (k: Field, share: number): Spread => {
    const values = list.map((s) => s[k]).filter((n): n is number => n != null);
    return {
      typical: rank(values, 0.5),
      worst: rank(values, share),
      coverage: list.length ? values.length / list.length : 0,
    };
  };
  const fps = spread("fps", 0.05),
    server = spread("server", 0.05),
    ping = spread("ping", 0.95);
  const limits = {
    ...picked,
    // 40% under the usual rate of this flight.
    fps: picked.fps || Math.round((fps.typical ?? 0) * 0.6),
  };
  const looks = list.map((s) => judge(s, limits));
  const totals = none();
  const spells: Spell[] = [];
  let brief = 0,
    open: number[] = [];
  function close() {
    if (!open.length) return;
    const start = open[0],
      end = open[open.length - 1] + 1;
    if (open.length < 2) brief++;
    else {
      const count = none();
      for (const i of open) count[looks[i] as Look]++;
      const part = list.slice(start, end);
      const far = (k: Field, pick: (...n: number[]) => number) => {
        const values = part
          .map((s) => s[k])
          .filter((n): n is number => n != null);
        return values.length ? pick(...values) : null;
      };
      spells.push({
        start: start * 1000,
        end: end * 1000,
        look: mostly(count, 0.7)!,
        low: {
          fps: far("fps", Math.min),
          server: far("server", Math.min),
          ping: far("ping", Math.max),
        },
        slow: open.length,
      });
    }
    open = [];
  }
  looks.forEach((look, i) => {
    // A gap ends a spell. A second or two of recovery does not.
    if (look == null) close();
    else if (look !== "ok") {
      if (open.length && i - open[open.length - 1] > 3) close();
      totals[look]++;
      open.push(i);
    }
  });
  close();
  return {
    limits,
    fps,
    server,
    ping,
    paired: list.length
      ? list.filter((s) => s.fps != null && s.server != null).length /
        list.length
      : 0,
    total: list.length,
    measured: looks.filter((l) => l != null).length,
    slow: Object.values(totals).reduce((a, b) => a + b, 0),
    totals,
    spells,
    brief,
  };
}
export type Analysis = ReturnType<typeof analyze>;
/** The look behind most of the slow time, when one clearly leads. */
export function mostly(
  totals: Record<Look, number>,
  share = 0.6
): Look | "mixed" | null {
  const slow = Object.values(totals).reduce((a, b) => a + b, 0);
  if (!slow) return null;
  const [look, most] = (Object.entries(totals) as [Look, number][]).sort(
    (a, b) => b[1] - a[1]
  )[0];
  return most / slow >= share ? look : "mixed";
}

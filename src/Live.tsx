import React, { useEffect, useRef, useState } from "react";
import type { Data } from "./app";

// The flight log, its voice, and the small moving parts that make the
// cockpit react to what the game reports. Everything here is display only.

export type Entry = {
  id: number;
  at: number;
  text: string;
  tone: "info" | "good" | "warn" | "danger";
  kind: string;
  say: string;
};
type Engine = {
  feed: (d: Data | null, at?: number) => Entry[];
  log: Entry[];
  time: (e: Entry) => string;
};
declare global {
  interface Window {
    DoglegCallouts: (limit?: number) => Engine;
    /** public/exit.js, shared with the iPad. */
    DoglegExit: ((say: (line: string) => void) => {
      feed: (exit: unknown, sequence?: number) => void;
      stop: () => void;
    }) & { lines: string[] };
  }
}

// Speaks one short line. A danger line cuts in; anything else waits its
// turn and is dropped if a line is already waiting, so speech never lags
// behind the flight.
function speak(text: string, urgent: boolean) {
  const synth = window.speechSynthesis;
  if (!synth || !text) return;
  if (urgent) synth.cancel();
  else if (synth.pending) return;
  const line = new SpeechSynthesisUtterance(text);
  const voices = synth.getVoices();
  line.voice =
    voices.find((v) =>
      /Aria|Jenny|Zira|Samantha|Google US English/.test(v.name)
    ) ||
    voices.find((v) => v.lang === "en-US") ||
    null;
  line.lang = "en-US";
  line.rate = 1.08;
  synth.speak(line);
}
export const canSpeak = () =>
  typeof window !== "undefined" && "speechSynthesis" in window;

// Feeds every frame to the shared rule set in /callouts.js and keeps the
// log, the newest line for the banner, and the voice setting.
export function useCallouts(d: Data | undefined, sequence?: number) {
  const engine = useRef<Engine | null>(null);
  const [log, setLog] = useState<Entry[]>([]);
  const [latest, setLatest] = useState<Entry | null>(null);
  const [voice, setVoice] = useState(
    () => canSpeak() && localStorage.getItem("voice") === "on"
  );
  const spoken = useRef(voice);
  spoken.current = voice;
  useEffect(() => {
    if (!engine.current && window.DoglegCallouts)
      engine.current = window.DoglegCallouts(40);
    const fresh = engine.current?.feed(d || null) || [];
    if (!fresh.length) return;
    setLog(engine.current!.log.slice());
    // The most serious of a burst takes the banner.
    const rank = { danger: 3, warn: 2, good: 1, info: 0 };
    const top = fresh.reduce((a, b) => (rank[b.tone] > rank[a.tone] ? b : a));
    setLatest(top);
    if (spoken.current) {
      const line =
        fresh.find((e) => e.say && e.tone === "danger") ||
        fresh.find((e) => e.say);
      if (line) speak(line.say, line.tone === "danger");
    }
  }, [d, sequence]);
  // The banner clears itself.
  useEffect(() => {
    if (!latest) return;
    const timer = setTimeout(
      () => setLatest(null),
      latest.tone === "danger" ? 6000 : 4200
    );
    return () => clearTimeout(timer);
  }, [latest]);
  return {
    log,
    latest,
    voice,
    time: (e: Entry) => engine.current?.time(e) || "",
    toggleVoice() {
      const on = !voice;
      localStorage.setItem("voice", on ? "on" : "off");
      setVoice(on);
      // Said from the click itself, which is what lets a browser speak later.
      if (on) speak("Voice on", true);
      else window.speechSynthesis?.cancel();
    },
  };
}
// The countdown to leave quantum travel. It plays the iPad's recorded lines,
// since the browser's own voice starts too late for a count.
export function useExit(
  exit: unknown,
  sequence: number | undefined,
  voice: boolean
) {
  const count = useRef<ReturnType<Window["DoglegExit"]> | null>(null);
  const on = useRef(voice);
  on.current = voice;
  useEffect(() => {
    const clips = new Map(
      window.DoglegExit.lines.map((line) => {
        const clip = new Audio(
          "/voice/" + line.toLowerCase().replace(/ /g, "-") + ".wav"
        );
        clip.preload = "auto";
        return [line, clip];
      })
    );
    count.current = window.DoglegExit((line) => {
      if (!on.current) return;
      window.speechSynthesis?.cancel();
      clips
        .get(line)
        ?.play()
        .catch(() => {});
    });
    return () => count.current?.stop();
  }, []);
  useEffect(() => count.current?.feed(exit, sequence), [exit, sequence]);
}
/** Hull at or below this shows amber, the level where the iPad alert starts. */
export const WORN = 0.7;
export type Callouts = ReturnType<typeof useCallouts>;

export function FlightLog({ c, rows = 7 }: { c: Callouts; rows?: number }) {
  const shown = c.log.slice(0, rows);
  return (
    <div className="flight-log" aria-live="polite">
      {shown.length ? (
        shown.map((e, i) => (
          <div key={e.id} className={"entry " + e.tone + (i ? "" : " newest")}>
            <time>{c.time(e)}</time>
            <i />
            <span>{e.text}</span>
          </div>
        ))
      ) : (
        <p>
          Quiet so far. Gear, modes, jumps, shields, warnings and payments are
          logged here as they happen.
        </p>
      )}
    </div>
  );
}

// Keeps the last minute of a reading, two samples a second.
export function useTrail(value?: number | null, seconds = 60) {
  const trail = useRef<number[]>([]);
  const last = useRef(0);
  const now = Date.now();
  if (value != null && isFinite(value) && now - last.current >= 500) {
    last.current = now;
    trail.current.push(value);
    if (trail.current.length > seconds * 2) trail.current.shift();
  }
  return trail.current;
}
// A trace of the trail, scaled to its own range. A flat reading draws a
// level line rather than noise.
export function Spark({
  points,
  floor,
  tone,
}: {
  points: number[];
  floor?: number;
  tone?: string;
}) {
  if (points.length < 4) return null;
  let low = Math.min(...points),
    high = Math.max(...points);
  if (floor != null) low = Math.min(low, floor);
  const span = Math.max(high - low, Math.abs(high) * 0.02, 1e-6),
    mid = (high + low) / 2;
  low = mid - span * 0.6;
  const step = 120 / (points.length - 1),
    y = (v: number) => (30 - ((v - low) / (span * 1.2)) * 30).toFixed(1),
    line = points
      .map((v, i) => (i ? "L" : "M") + (i * step).toFixed(1) + " " + y(v))
      .join("");
  return (
    <svg
      className={"spark" + (tone ? " " + tone : "")}
      viewBox="0 0 120 30"
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <path className="area" d={line + "L120 30L0 30Z"} />
      <path d={line} />
    </svg>
  );
}

const two = (n: number) => String(n).padStart(2, "0");
function clock(s?: number | null) {
  if (s == null || s < 0) return "—";
  const n = Math.round(s);
  return n >= 3600
    ? `${Math.floor(n / 3600)}:${two(Math.floor((n % 3600) / 60))}:${two(n % 60)}`
    : `${Math.floor(n / 60)}:${two(n % 60)}`;
}
function far(m?: number | null) {
  if (m == null || m < 0) return "—";
  return m < 1e3
    ? m.toFixed(0) + " m"
    : m < 1e6
      ? (m / 1e3).toFixed(1) + " km"
      : m < 1e9
        ? (m / 1e6).toFixed(1) + " Mm"
        : (m / 1e9).toFixed(2) + " Gm";
}
/** Where a jump leads. The game leaves out the names of most far stops. */
export function target(d: Data) {
  const state = d.jumpState ?? 0;
  return (
    d.dest ||
    (d.aim
      ? "Likely " + d.aim
      : state >= 3 && state <= 5
        ? "Not named by the game"
        : null)
  );
}
// The jump as one sequence: spool and calibrate, travel, arrive. The travel
// bar measures from the longest distance seen on this jump, since the game
// reports only what is left.
export function Jump({ d }: { d: Data }) {
  const start = useRef(0);
  const state = d.jumpState ?? 0;
  if (state === 4 && d.distance != null)
    start.current = Math.max(start.current, d.distance);
  if (state !== 4 && state !== 5) start.current = 0;
  const spool = Math.min(1, Math.max(0, d.spool ?? 0)),
    cal = Math.min(1, Math.max(0, d.calibration ?? 0)),
    gone =
      state === 5
        ? 1
        : state === 4 && start.current > 0 && d.distance != null
          ? Math.min(1, Math.max(0, 1 - d.distance / start.current))
          : 0,
    step = state === 3 ? (spool >= 1 ? 1 : 0) : state === 4 ? 2 : 3,
    phases = ["Spool", "Calibrate", "Travel", "Arrive"];
  return (
    <div className={"jump s" + state}>
      <ol>
        {phases.map((name, i) => (
          <li
            key={name}
            className={i < step ? "done" : i === step ? "now" : undefined}
          >
            <i />
            {name}
          </li>
        ))}
      </ol>
      <div className="jump-head">
        <div>
          <small>{state === 5 ? "Arrived" : "Destination"}</small>
          <strong title={target(d) || undefined}>
            {target(d) || "No target"}
          </strong>
        </div>
        <div>
          <small>{state === 3 ? "Drive" : "Arrival in"}</small>
          <strong>
            {state === 3
              ? Math.round(spool * 100) + "%"
              : state === 5
                ? "0:00"
                : clock(d.eta)}
          </strong>
        </div>
      </div>
      {state === 3 ? (
        <>
          <div className="jump-bar" title="Drive spool">
            <i style={{ width: spool * 100 + "%" }} />
          </div>
          <div className="jump-bar cal" title="Calibration">
            <i style={{ width: cal * 100 + "%" }} />
          </div>
          <p>
            Spool {Math.round(spool * 100)}% · Calibration{" "}
            {Math.round(cal * 100)}%
          </p>
        </>
      ) : (
        <>
          <div className="jump-bar travel">
            <i style={{ width: gone * 100 + "%" }} />
            <u style={{ left: gone * 100 + "%" }} />
          </div>
          <p>
            {state === 5
              ? "Drive cooling down"
              : far(d.distance) +
                " to go" +
                (start.current > 0 ? " of " + far(start.current) : "")}
          </p>
        </>
      )}
    </div>
  );
}

// What the whole frame should feel like right now. Red for a missile or an
// impact, amber for a ship in trouble. Drawn as a glow at the screen edge so
// it reads from the corner of the eye.
export function threat(d: Data, ground: boolean) {
  const w = d.warnings,
    on = (n?: number) => n != null && n >= 3 && n <= 6;
  if (ground)
    return d.vitalHealth != null && d.vitalHealth < 0.3
      ? "red"
      : d.oxygen != null && d.oxygen < 0.8
        ? "amber"
        : "";
  if (on(w?.missile) || on(w?.hit)) return "red";
  if (d.health != null && d.health < 0.3) return "red";
  if (d.shield != null && d.shield < 0.25 && !d.quiet?.shield) return "amber";
  if (on(w?.proximity)) return "amber";
  return "";
}

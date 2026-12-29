import React, { useState, useEffect, useMemo, useRef } from "react";
import { useFights } from "./Fights";
import { bouts } from "./bouts";
import { Approach, plot, summary, charts, time } from "./Analysis";
import type { Data } from "./app";
import "./history.css";
import { PageHeader } from "./Page";
import { Debrief } from "./Debrief";
import { Compare, sameShip } from "./Compare";
import { Performance, PerformanceHistory } from "./Performance";
import {
  flights,
  assemble,
  transits,
  type Flight,
  type Segment,
  type Recording,
} from "./Flights";
type State = {
  armed: boolean;
  automatic: boolean;
  active: number | null;
  // Where a mark would land: the live sample, or the end of a flight that
  // closed in the last three minutes, such as after a crash.
  mark?: "live" | "ended" | null;
  hours: number;
  mib: number;
  fault: boolean;
  sessions?: Segment[];
};
export type Sample = Data & {
  t: number;
  seq: number;
  utc: number | null;
  quantum?: number;
  boostCritical?: boolean;
  operator?: number;
  /** Signs of a fight: hit 1, missile 2, own gunfire 4. */
  fire?: number;
};

type Point = { index: number; text: string; manual?: boolean };

async function request<T = State>(op: string, id?: number): Promise<T> {
  const r = await fetch("/api/recorder", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ op, id }),
  });
  if (!r.ok)
    throw Error(
      r.status === 403
        ? "Requires CONTROL pairing"
        : r.status === 409
          ? "No active sample or segment still open"
          : r.status === 404
            ? "Recording expired or removed"
            : "Recorder unavailable"
    );
  return r.json();
}
function useStatus(history: boolean) {
  const [state, set] = useState<State>(),
    [error, fail] = useState(""),
    [notice, say] = useState("");
  const generation = useRef(0),
    timer = useRef(0);
  async function send(op: string, id?: number) {
    const version = ++generation.current;
    try {
      if (op !== "poll") await request(op, id);
      const next = await request(history ? "list" : "status");
      if (version === generation.current) {
        set(next);
        fail("");
      }
      if (op === "mark") {
        say("Incident marked");
        clearTimeout(timer.current);
        timer.current = window.setTimeout(() => say(""), 1800);
      }
    } catch (e) {
      if (version === generation.current) fail((e as Error).message);
    }
  }
  useEffect(() => {
    send("poll");
    const poll = window.setInterval(() => send("poll"), 2000);
    return () => {
      clearInterval(poll);
      clearTimeout(timer.current);
      generation.current++;
    };
  }, []);
  return { state, send, notice, error };
}
export function RecorderButtons({ open }: { open: () => void }) {
  const { state, send, notice, error } = useStatus(false);
  return (
    <div className="rec-tools">
      <button
        onClick={open}
        className={state?.armed ? "rec-on" : ""}
        title={error || "Open local recordings"}
      >
        {state?.fault
          ? "Recorder fault"
          : state?.active
            ? "● REC"
            : state?.armed
              ? state.automatic
                ? "Auto REC"
                : "Armed"
              : "Recorder"}
      </button>
      {state?.mark && (
        <button className="mark" onClick={() => send("mark")}>
          {error ||
            notice ||
            (state.mark === "ended" ? "Mark flight end" : "Mark Incident")}
        </button>
      )}
    </div>
  );
}
function events({ frames, markers }: Recording) {
  const points: Point[] = markers.map((index) => ({
    index,
    text: "Incident",
    manual: true,
  }));
  frames.forEach((f, index) => {
    const p = frames[index - 1];
    if (!p || f.seq === p.seq) return;
    const add = (text: string) => points.push({ index, text });
    if (f.seq < p.seq || f.t - p.t > 1500) {
      add("Sample gap");
      return;
    }
    if (f.landed != null && p.landed != null && f.landed !== p.landed)
      add(
        f.landed
          ? "Landing" +
              (p.climb == null
                ? ""
                : " · prior vertical " + p.climb.toFixed(1) + " m/s")
          : "Takeoff"
      );
    if (f.quantum && p.quantum && (f.quantum === 4) !== (p.quantum === 4))
      add(f.quantum === 4 ? "Quantum started" : "Quantum ended");
    if (f.shield != null && p.shield != null) {
      if (f.shield <= 0 && p.shield > 0) add("Shield depleted");
      else if (f.shield <= 0.3 && p.shield > 0.3) add("Shield ≤ 30%");
      if (f.shield >= 0.9 && p.shield < 0.9) add("Shield ≥ 90%");
    }
    if (f.boostCritical === true && p.boostCritical === false)
      add("Boost critical");
    if (f.boost != null && p.boost != null && f.boost <= 0 && p.boost > 0)
      add("Boost exhausted");
    // Operator mode 3 is the seat's guns mode, the default in SCM.
    if (f.operator === 3 && p.operator != null && p.operator !== 3)
      add("Guns mode");
  });
  return points.sort((a, b) => a.index - b.index);
}

function Replay({
  recording,
  session,
  others,
  instruments,
}: {
  recording: Recording;
  session: Flight;
  others: Flight[];
  instruments: (d: Data) => React.ReactNode;
}) {
  const { frames } = recording,
    duration = frames[frames.length - 1].t;
  const plotSection = useRef<HTMLElement>(null);
  const [pos, seek] = useState(0),
    [playing, play] = useState(false),
    [rate, speed] = useState(1),
    [metric, select] = useState(0),
    [overlay, compare] = useState(-1),
    [focus, zoom] = useState<[number, number] | null>(null);
  const [start, end] = focus ?? [0, duration];
  const span = Math.max(1, end - start);
  const points = useMemo(() => events(recording), [recording]);
  const [field, label, unit] = charts[metric];
  const { stats, second } = useMemo(
    () => plot(frames, metric, overlay, start, end),
    [frames, metric, overlay, start, end]
  );
  const { legs, observed } = useMemo(() => transits(frames), [frames]);
  const { data: fights } = useFights();
  const fought = useMemo(() => bouts(frames, fights), [frames, fights]);
  /** What the game's log says about a jump that ended at this moment. */
  const ended = (t: number) => {
    const utc = frames.find((f) => f.t >= t)?.utc;
    const stop = utc && fights?.stops.find((s) => Math.abs(s.at - utc) < 10000);
    return stop ? (stop.jam ? "Interdicted" : "You ended it") : "";
  };
  const report = useMemo(() => summary(frames), [frames]);
  useEffect(() => {
    if (!playing) return;
    let prev = performance.now();
    const id = setInterval(() => {
      const now = performance.now(),
        delta = (now - prev) * rate;
      prev = now;
      seek((v) => Math.min(end, v + delta));
    }, 40);
    return () => clearInterval(id);
  }, [playing, rate, end]);
  useEffect(() => {
    if (pos >= end && playing) play(false);
  }, [pos, end, playing]);
  let l = 0,
    r = frames.length;
  while (l < r) {
    const mid = Math.floor((l + r) / 2);
    if (frames[mid].t <= pos) l = mid + 1;
    else r = mid;
  }
  const current = frames[Math.max(0, l - 1)];
  const inGap =
    pos - current.t > 1500 ||
    (l < frames.length && frames[l].t - current.t > 1500 && pos > current.t);
  function jump(ms: number) {
    play(false);
    if (ms < start || ms > end) zoom(null);
    seek(ms);
  }
  function review(
    a: number,
    b: number,
    t: number,
    metric: number,
    pair: number
  ) {
    play(false);
    zoom([a, b]);
    seek(t);
    select(metric);
    compare(pair);
    plotSection.current?.scrollIntoView({ block: "nearest" });
  }
  return (
    <div className="review">
      <div className="review-head">
        <div>
          <small>
            Recorded instruments · {new Date(session.start).toLocaleString()}
          </small>
          <h1>{session.ship}</h1>
          <small>
            {time(duration)} · {session.parts.length} saved{" "}
            {session.parts.length === 1 ? "segment" : "segments"}
            {session.partial ? " · Partial history" : ""}
            {!session.closed ? " · Saved portion only" : ""}
          </small>
        </div>
        <span className="review-flag">REPLAY</span>
      </div>
      <div className="rec-charts">{instruments(inGap ? {} : current)}</div>
      <div className="report-strip">
        {report.map((x) => (
          <button key={x.name} onClick={() => jump(x.t)}>
            <small>
              {x.name} · {time(x.t)}
            </small>
            <strong>{x.value}</strong>
          </button>
        ))}
      </div>
      <section ref={plotSection} className="trace">
        <div className="trace-head">
          <select
            aria-label="Plot measurement"
            value={metric}
            onChange={(e) => {
              select(+e.target.value);
              if (+e.target.value === overlay) compare(-1);
            }}
          >
            {charts.map(([, name], i) => (
              <option key={name} value={i}>
                {name}
              </option>
            ))}
          </select>
          <strong>
            {inGap || current[field] == null
              ? "—"
              : ((current[field] as number) * (unit === "%" ? 100 : 1)).toFixed(
                  1
                ) +
                " " +
                unit}
          </strong>
          {!!stats.count && (
            <>
              {(
                [
                  ["Min", stats.lo],
                  ["Max", stats.hi],
                ] as const
              ).map(([key, i]) => (
                <button key={key} onClick={() => jump(frames[i].t)}>
                  {key} {(key === "Min" ? stats.min : stats.max).toFixed(1)} ·{" "}
                  {time(frames[i].t)}
                </button>
              ))}
            </>
          )}
        </div>
        <div className="trace-head overlay">
          <select
            aria-label="Overlay measurement"
            value={overlay}
            onChange={(e) => compare(+e.target.value)}
          >
            <option value={-1}>+ Overlay</option>
            {charts.map(([, name], i) => (
              <option key={name} disabled={metric === i} value={i}>
                {name}
              </option>
            ))}
          </select>
          {second && (
            <>
              <strong>
                {inGap || current[second.field] == null
                  ? "—"
                  : ((current[second.field] as number) * second.factor).toFixed(
                      1
                    ) +
                    " " +
                    second.unit}
              </strong>
              <span>
                {second.unit === unit ? "Shared scale" : "Separate scales"} ·{" "}
                {second.range}
              </span>
            </>
          )}
          <span>{stats.range}</span>
          {focus && <button onClick={() => zoom(null)}>Full flight</button>}
        </div>
        <div
          className="trace-plot"
          onClick={(e) => {
            const b = e.currentTarget.getBoundingClientRect();
            jump(
              start +
                span * Math.max(0, Math.min(1, (e.clientX - b.left) / b.width))
            );
          }}
        >
          {legs.map((leg, i) =>
            leg.end > start && leg.start < end ? (
              <div
                key={i}
                className="qt-band"
                title="Quantum travel"
                style={{
                  left:
                    (100 * (Math.max(start, leg.start) - start)) / span + "%",
                  width:
                    (100 *
                      (Math.min(end, leg.end) - Math.max(start, leg.start))) /
                      span +
                    "%",
                }}
              />
            ) : null
          )}
          {stats.count || second?.count ? (
            <svg
              viewBox="0 0 1000 100"
              preserveAspectRatio="none"
              aria-label={label + " over time"}
            >
              <path
                d={stats.line}
                fill="none"
                stroke="currentColor"
                strokeWidth="2"
                vectorEffect="non-scaling-stroke"
              />
              {second && (
                <path
                  d={second.line}
                  fill="none"
                  stroke="#ffaf66"
                  strokeWidth="2"
                  vectorEffect="non-scaling-stroke"
                />
              )}
            </svg>
          ) : (
            <span>Measurement unavailable</span>
          )}
          {points
            .filter(
              (p) => frames[p.index].t >= start && frames[p.index].t <= end
            )
            .map((p, i) => (
              <em
                key={i}
                title={p.text}
                style={{
                  left: (100 * (frames[p.index].t - start)) / span + "%",
                }}
              />
            ))}
          <b style={{ left: (100 * (pos - start)) / span + "%" }} />
        </div>
        <input
          aria-label="Recording position"
          type="range"
          min={start}
          max={end}
          value={pos}
          onChange={(e) => jump(+e.target.value)}
        />
        <div className="trace-head">
          <button
            disabled={!duration}
            onClick={() => {
              if (pos >= end) seek(start);
              play(!playing);
            }}
          >
            {playing ? "Pause" : "Play"}
          </button>
          <select
            aria-label="Replay speed"
            value={rate}
            onChange={(e) => speed(+e.target.value)}
          >
            {[0.25, 0.5, 1, 2, 4, 8, 16, 32, 64].map((n) => (
              <option key={n} value={n}>
                {n}×
              </option>
            ))}
          </select>
          <strong>
            {time(pos)} / {time(end)}
          </strong>
          <small>{inGap ? "Sample gap" : "Frame " + current.seq}</small>
        </div>
      </section>
      <Debrief frames={frames} review={review} />
      <Performance frames={frames} review={review} />
      {!!fought.length && (
        <section className="qt-review">
          <h2>Fights · {fought.length}</h2>
          <p>
            Your shots, hit and missile warnings, and what the game&apos;s log
            says you shot down, until 30 seconds pass without any. The game
            reports no damage, so this is the shield and hull it shows.
            Recordings before 28 Dec 2026 have only the log&apos;s part.
          </p>
          {fought.map((b) => (
            <div key={b.start}>
              <button onClick={() => jump(b.start)}>
                {time(b.start)} to {time(b.end)}
              </button>
              <span>
                {b.shield == null
                  ? "Shield unknown"
                  : "Lowest shield " + Math.round(b.shield * 100) + "%"}
              </span>
              <span>
                {b.damage == null
                  ? "Hull unknown"
                  : b.damage < 0.005
                    ? "No hull damage"
                    : "Hull down " + Math.round(b.damage * 100) + " points"}
              </span>
              <span>
                {[
                  b.kills.length && "Shot down " + b.kills.join(", "),
                  b.lost && "Ship lost",
                  b.missile && "Missile warning",
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              <button
                onClick={() => {
                  play(false);
                  zoom([
                    Math.max(0, b.start - 5000),
                    Math.min(duration, b.end + 5000),
                  ]);
                  seek(b.start);
                }}
              >
                Review
              </button>
            </div>
          ))}
        </section>
      )}
      {!!legs.length && (
        <section className="qt-review">
          <h2>Quantum travel · {time(observed)} observed</h2>
          <p>
            Shaded intervals show recorded QT. Review the 15 seconds on either
            side of an exit. Why a jump ended early comes from the game's log.
          </p>
          {legs.map((leg, i) => (
            <div key={i}>
              <button onClick={() => jump(leg.start)}>
                {leg.entry ? "Entry" : "First seen"} {time(leg.start)}
              </button>
              <span>
                {time(leg.end - leg.start)}
                {!leg.entry || !leg.exit ? " · partial" : ""}
              </span>
              <span>
                {leg.remaining == null
                  ? ""
                  : (leg.remaining / 1000).toLocaleString(undefined, {
                      maximumFractionDigits: 1,
                    }) + " km last reported remaining"}
                {ended(leg.end) && <b> · {ended(leg.end)}</b>}
              </span>
              {leg.exit ? (
                <button
                  onClick={() => {
                    play(false);
                    zoom([
                      Math.max(0, leg.end - 15000),
                      Math.min(duration, leg.end + 15000),
                    ]);
                    seek(leg.end);
                    select(0);
                    compare(3);
                  }}
                >
                  Review exit {time(leg.end)}
                </button>
              ) : (
                <span>Exit unobserved</span>
              )}
            </div>
          ))}
        </section>
      )}
      <Approach
        frames={frames}
        focus={(a, b, t) => {
          play(false);
          zoom([a, b]);
          seek(t);
          select(2);
          compare(0);
        }}
      />
      <Compare
        flight={session}
        frames={frames}
        others={others}
        read={(id) => request<Recording>("read", id)}
      />
      <section>
        <h2>Timeline · {points.length}</h2>
        <div className="point-list">
          {points.map((p, i) => (
            <button
              key={i}
              className={p.manual ? "mark" : ""}
              onClick={() => jump(frames[p.index].t)}
            >
              {time(frames[p.index].t)} · {p.text}
            </button>
          ))}
          {!points.length && "No marked or detected events"}
        </div>
      </section>
      <p className="rec-info">
        {session.count} samples · {session.gaps} skipped frame IDs ·{" "}
        {session.duplicates} duplicates · {session.schema} · {session.build}
      </p>
    </div>
  );
}
export function History({
  initial,
  back,
  home,
  instruments,
  mock,
}: {
  /** Back to where the recorder was opened from. */
  back: () => void;
  /** To the cockpit, when that is not where it was opened from. */
  home: () => void;
  initial?: number;
  instruments: (d: Data) => React.ReactNode;
  mock: boolean;
}) {
  const { state, send, notice, error } = useStatus(true);
  const [filter, search] = useState(""),
    [loaded, show] = useState<{
      session: Flight;
      recording: Recording;
      version: number;
    }>(),
    [message, set] = useState("");
  const req = useRef(0);
  useEffect(
    () => () => {
      req.current++;
    },
    []
  );
  const grouped = useMemo(
    () => flights(state?.sessions || []),
    [state?.sessions]
  );
  useEffect(() => {
    if (
      loaded &&
      state?.sessions &&
      loaded.session.parts.some(
        (part) => !state.sessions!.some((s) => s.id === part.id)
      )
    )
      show(undefined);
    if (error === "Requires CONTROL pairing") {
      req.current++;
      show(undefined);
    }
  }, [state, loaded, error]);
  const pending = useRef(initial);
  useEffect(() => {
    if (pending.current == null || !state?.sessions) return;
    const row = grouped.find((f) => f.id === pending.current);
    pending.current = undefined;
    if (row?.parts.length) void load(row);
    else set("This recording is no longer available.");
  }, [grouped, state?.sessions]);
  async function load(s: Flight) {
    pending.current = undefined;
    const id = ++req.current;
    show(undefined);
    set("Opening flight…");
    try {
      const result = await assemble(
        s,
        (key) => request<Recording>("read", key),
        (i) => {
          if (id !== req.current) return false;
          set("Opening flight · " + (i + 1) + " / " + s.parts.length);
          return true;
        }
      );
      if (result && id === req.current) {
        show({ ...result, version: id });
        set("");
      }
    } catch (e) {
      if (id === req.current) set((e as Error).message);
    }
  }
  return (
    <main className="history">
      <PageHeader
        title="Flight recorder"
        mock={mock}
        back={initial != null ? home : back}
        up={initial != null ? { label: "Hangar", go: back } : undefined}
      />
      <div className="rec-strip">
        <div>
          <h1>
            {state?.fault
              ? "Storage error · stopped"
              : state?.active
                ? state.automatic
                  ? "Recording ship · Auto"
                  : "Recording vehicle"
                : state?.armed
                  ? state.automatic
                    ? "Auto · waiting for ship"
                    : "Armed · waiting for vehicle"
                  : "Recorder off"}
          </h1>
          {state && (
            <p>
              For your own instrument review. Vehicle samples and markers stay
              on this PC and are visible to paired controllers. Up to{" "}
              {state.hours} h / {state.mib} MiB / 200 segments. Oldest segments
              expire first. Auto records on ship entry, stops on exit and
              remembers your choice after restart. Manual arming lasts until
              stop or restart.
            </p>
          )}
        </div>
        {state?.mark && (
          <button className="mark" onClick={() => send("mark")}>
            {notice ||
              (state.mark === "ended"
                ? "Mark flight end"
                : loaded
                  ? "Mark live incident"
                  : "Mark Incident")}
          </button>
        )}
        {state && (
          <>
            <button
              aria-pressed={state.automatic}
              onClick={() => send(state.automatic ? "stop" : "auto")}
            >
              {state.automatic ? "Turn off auto" : "Record on ship entry"}
            </button>
            {(!state.automatic || state.fault) && (
              <button
                className="arm-log"
                onClick={() =>
                  send(
                    state.fault && state.automatic
                      ? "auto"
                      : state.armed
                        ? "stop"
                        : "arm"
                  )
                }
              >
                {state.fault && state.automatic
                  ? "Retry auto"
                  : state.armed
                    ? "Stop recording"
                    : "Arm recorder"}
              </button>
            )}
          </>
        )}
      </div>
      {(error || message) && <p role="status">{error || message}</p>}
      <div className="rec-layout">
        <section className="log-list">
          <h2>Local history</h2>
          <input
            type="search"
            placeholder="Find ship or date"
            aria-label="Find ship or date"
            value={filter}
            onChange={(e) => search(e.target.value)}
          />
          {grouped
            .filter((s) =>
              (s.ship + " " + new Date(s.start).toLocaleString())
                .toLowerCase()
                .includes(filter.toLowerCase())
            )
            .map((s) => (
              <div className="log-item" key={s.id}>
                <button
                  aria-pressed={s.id === loaded?.session.id}
                  disabled={!s.parts.length}
                  onClick={() => load(s)}
                >
                  <strong>{s.ship || "Vehicle"}</strong>
                  <span>{new Date(s.start).toLocaleString()}</span>
                  <small>
                    {!s.closed
                      ? "● REC"
                      : s.closed === 2
                        ? "Recovered"
                        : time(s.duration)}{" "}
                    ·{" "}
                    {s.part == null
                      ? "Legacy segment"
                      : s.part > 1 || s.partial
                        ? "Partial flight"
                        : s.parts.length + (s.closed ? 0 : 1) === 1
                          ? "1 part"
                          : s.parts.length + (s.closed ? 0 : 1) + " parts"}{" "}
                    · {s.count} frames · {s.marks}{" "}
                    {s.marks === 1 ? "mark" : "marks"}
                  </small>
                </button>
                {!!s.closed && (
                  <button
                    aria-label={"Delete recording " + s.id}
                    onClick={() => {
                      if (
                        confirm(
                          "Permanently delete this entire flight (" +
                            s.parts.length +
                            " saved segments) and its markers?"
                        )
                      ) {
                        req.current++;
                        if (loaded?.session.id === s.id) show(undefined);
                        set("");
                        send("deleteFlight", s.id);
                      }
                    }}
                  >
                    ×
                  </button>
                )}
              </div>
            ))}
          {state && !state.sessions?.length && <p>No saved recordings</p>}
        </section>
        {loaded ? (
          <Replay
            key={loaded.version}
            session={loaded.session}
            recording={loaded.recording}
            others={grouped.filter(
              (f) =>
                f.id !== loaded.session.id &&
                !!f.closed &&
                !!f.parts.length &&
                sameShip(f, loaded.session)
            )}
            instruments={instruments}
          />
        ) : (
          <section className="empty-recording">
            <small>Instrument playback</small>
            <h1>
              {state?.active ? "Capture in progress" : "Choose a saved flight"}
            </h1>
            <p>
              Each continuous recording opens as one flight. During capture you
              can review completed parts. Reopen after stopping for the final
              part. Mark incidents from the cockpit or iPad to find them here.
            </p>
          </section>
        )}
        <PerformanceHistory
          list={grouped}
          read={(id) => request<Recording>("read", id)}
          open={load}
        />
      </div>
    </main>
  );
}

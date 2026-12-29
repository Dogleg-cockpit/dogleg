import React, { useState } from "react";
import { Desk, Filter, Table, useStore, type Column } from "./Desk";
import { offers, useKept } from "./Page";
import { across, left } from "./touch";
import "./rates.css";

type Row = {
  name: string;
  from: number;
  to: number;
  secs: number;
  looked: number;
  fps: number;
  low: number;
  server: number | null;
  ping: number | null;
  gpu: number | null;
  cpu: number | null;
};
type Session = Row & { at: number };
type Part = Row & { ship: string; place: string };
/** Start, seconds, FPS, slowest second, and whether the screen was read. */
type Bit = [number, number, number, number, number];
type Cost = {
  name: string;
  secs: number;
  how: "beside" | "alike";
  basis: number;
  with: number | null;
  without: number | null;
};
/** The game's own average for one start of the game. */
type Older = { at: number; fps: number; secs: number; name: string };
type Count = { name: string; secs: number };
type Kind = "doing" | "ship" | "place";
type Answer = {
  mark: string;
  since: number | null;
  total: Row | null;
  sessions: Session[];
  patches: Row[];
  ships: Row[];
  places: Row[];
  doings: Row[];
  lists: Record<Kind, Count[]>;
  /** All the time each list is out of, with what has no name in it. */
  every: Record<Kind, number>;
  costs: Cost[];
  older: Older[];
  picked: { at: number; line: Bit[]; parts: Part[] } | null;
};
const tabs = [
  ["sessions", "Sessions"],
  ["patches", "Patches"],
  ["ships", "Ships"],
  ["places", "Places"],
  ["doings", "Activities"],
  ["costs", "Screen reading"],
  ["older", "Since July"],
] as const;
type TabId = (typeof tabs)[number][0];
const periods = [
  { id: "7", name: "Last 7 days" },
  { id: "30", name: "Last 30 days" },
  { id: "", name: "All of it" },
];

const long = (s: number) => {
  const m = Math.round(s / 60);
  return !m ? s + " s" : m < 60 ? m + " min" : (s / 3600).toFixed(1) + " h";
};
const day = (at: number) =>
  new Date(at).toLocaleDateString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
  });
const clock = (at: number) =>
  new Date(at).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
  });
const show = (n: number | null | undefined, digits = 0) =>
  n == null ? "—" : n.toFixed(digits);
/** The top of a scale that ends on a round number. */
const roof = (n: number) => Math.max(30, Math.ceil((n + 1) / 30) * 30);

/** Every session as a bar from its lows up to its usual rate. */
function Trend({
  rows,
  picked,
  pick,
}: {
  rows: Session[];
  picked: number | null;
  pick: (at: number) => void;
}) {
  const [over, hover] = useState<Session | null>(null);
  const list = rows.slice(-60),
    top = roof(Math.max(...list.map((r) => r.fps)));
  const told = over || list.find((r) => r.at === picked);
  return (
    <div className="rates-trend">
      <div className="rates-plot" onPointerLeave={left(hover)}>
        {[1, 0.5, 0].map((share) => (
          <span key={share} style={{ bottom: share * 100 + "%" }}>
            {top * share}
          </span>
        ))}
        <div
          onPointerDown={across(list, hover)}
          onPointerMove={across(list, hover)}
        >
          {list.map((r, i) => (
            <button
              key={r.at}
              aria-label={day(r.at) + " " + clock(r.at) + ": " + r.fps + " FPS"}
              aria-pressed={r.at === picked}
              className={
                i && list[i - 1].name !== r.name ? "rates-new" : undefined
              }
              onMouseEnter={() => hover(r)}
              onFocus={() => hover(r)}
              onBlur={() => hover(null)}
              onClick={() => pick(r.at)}
            >
              <i
                style={{
                  bottom: (100 * r.low) / top + "%",
                  height: (100 * Math.max(1, r.fps - r.low)) / top + "%",
                }}
              />
            </button>
          ))}
        </div>
      </div>
      <p className="rates-told">
        {told ? (
          <>
            <b>
              {day(told.at)}, {clock(told.at)}
            </b>{" "}
            · usual {told.fps} FPS · lows {told.low} · {long(told.secs)} · game{" "}
            {told.name || "version not known"}
          </>
        ) : (
          "Each bar is a session, from its lows up to its usual FPS. A dashed line marks a new game version."
        )}
      </p>
    </div>
  );
}

/** One session from start to end. Pauses are left as gaps. */
function Line({ line }: { line: Bit[] }) {
  const [over, hover] = useState<Bit | null>(null);
  const start = line[0][0],
    last = line[line.length - 1],
    end = last[0] + last[1] * 1000;
  const top = roof(Math.max(...line.map((b) => b[2])));
  const x = (t: number) => (1000 * (t - start)) / Math.max(1, end - start),
    y = (n: number) => 100 - (100 * n) / top;
  const runs: Bit[][] = [];
  for (const b of line) {
    const run = runs[runs.length - 1],
      before = run && run[run.length - 1];
    if (before && b[0] - before[0] - before[1] * 1000 < 30000) run.push(b);
    else runs.push([b]);
  }
  /** Flat over each stretch, since each is one figure. */
  const steps = (run: Bit[], n: 2 | 3) =>
    run.map((b) => {
      const to = x(b[0] + b[1] * 1000);
      return "L" + x(b[0]).toFixed(1) + " " + y(b[n]).toFixed(1) +
        "L" + to.toFixed(1) + " " + y(b[n]).toFixed(1); // prettier-ignore
    });
  const back = (run: Bit[]) =>
    [...run].reverse().map(
      (b) =>
          "L" + x(b[0] + b[1] * 1000).toFixed(1) + " " + y(b[3]).toFixed(1) +
          "L" + x(b[0]).toFixed(1) + " " + y(b[3]).toFixed(1) // prettier-ignore
    );
  const reads = line.filter((b) => b[4]);
  function read(e: React.PointerEvent) {
    const box = e.currentTarget.getBoundingClientRect(),
      t = start + ((e.clientX - box.left) / box.width) * (end - start);
    let best = line[0];
    for (const b of line)
      if (Math.abs(b[0] - t) < Math.abs(best[0] - t)) best = b;
    hover(best);
  }
  return (
    <div className="rates-line">
      <div
        className="rates-plot"
        onPointerLeave={left(hover)}
        onPointerDown={read}
        onPointerMove={read}
      >
        {[1, 0.5, 0].map((share) => (
          <span key={share} style={{ bottom: share * 100 + "%" }}>
            {top * share}
          </span>
        ))}
        <svg
          viewBox="0 0 1000 100"
          preserveAspectRatio="none"
          role="img"
          aria-label="FPS over the session"
        >
          {runs.map((run) => (
            <g key={run[0][0]}>
              <path
                className="rates-band"
                d={
                  "M" +
                  steps(run, 2).join("").slice(1) +
                  back(run).join("") +
                  "Z"
                }
              />
              <path
                className="rates-fps"
                d={"M" + steps(run, 2).join("").slice(1)}
                vectorEffect="non-scaling-stroke"
              />
            </g>
          ))}
          {over && (
            <path
              className="rates-cross"
              d={"M" + x(over[0]) + " 0V100"}
              vectorEffect="non-scaling-stroke"
            />
          )}
        </svg>
        {reads.map((b) => (
          <i
            key={b[0]}
            className="rates-read"
            style={{
              left: x(b[0]) / 10 + "%",
              width: (x(b[0] + b[1] * 1000) - x(b[0])) / 10 + "%",
            }}
          />
        ))}
      </div>
      <p className="rates-told">
        {over ? (
          <>
            <b>{clock(over[0])}</b> · {over[2]} FPS · slowest second {over[3]}
            {!!over[4] && " · Dogleg was reading the screen"}
          </>
        ) : (
          <>
            {clock(start)} to {clock(end)}. The line is your FPS, the band under
            it goes down to the slowest second.
            {!!reads.length &&
              " Amber marks when Dogleg was reading the screen."}
          </>
        )}
      </p>
    </div>
  );
}

function Picked({ row, found }: { row: Session; found: Answer["picked"] }) {
  const mine = found && found.at === row.at ? found : null;
  return (
    <>
      <h2>{day(row.at)}</h2>
      <p>
        {clock(row.at)} to {clock(row.to)} · game{" "}
        {row.name || "version not known"}
      </p>
      {mine?.line.length ? <Line line={mine.line} /> : null}
      {!!mine?.parts.length && (
        <>
          <h3>Where the time went</h3>
          <ul className="desk-lines">
            {[...mine.parts]
              .sort((a, b) => b.secs - a.secs)
              .slice(0, 14)
              .map((p, i) => (
                <li key={i}>
                  <span>
                    {[p.name, p.ship].filter(Boolean).join(" · ")}
                    <small>
                      {[p.place, long(p.secs)].filter(Boolean).join(" · ")}
                    </small>
                  </span>
                  <span>
                    {p.fps} FPS<small>lows {p.low}</small>
                  </span>
                </li>
              ))}
          </ul>
        </>
      )}
    </>
  );
}

function Costs({ costs }: { costs: Cost[] }) {
  return (
    <>
      <Table<Cost>
        label="What screen reading costs"
        rows={costs}
        id={(c) => c.name}
        first={["What it reads", false]}
        empty=""
        columns={[
          { name: "What it reads", cell: (c) => c.name, by: (c) => c.name },
          {
            name: "Time read",
            number: true,
            cell: (c) => (c.secs ? long(c.secs) : "—"),
            by: (c) => c.secs,
          },
          { name: "FPS with", number: true, cell: (c) => show(c.with, 1) },
          { name: "Without", number: true, cell: (c) => show(c.without, 1) },
          {
            name: "Difference",
            number: true,
            cell: (c) => {
              if (c.with == null || c.without == null)
                return (
                  <small className="desk-dim">
                    {c.secs ? "too little to compare" : "not used yet"}
                  </small>
                );
              const d = c.with - c.without;
              return (
                <span className={d < -c.without * 0.05 ? "amber" : undefined}>
                  {(d > 0 ? "+" : d < 0 ? "−" : "") + Math.abs(d).toFixed(1)}
                </span>
              );
            },
            by: (c) => (c.with ?? 0) - (c.without ?? 0),
          },
          {
            name: "Compared over",
            number: true,
            cell: (c) => (c.with == null ? "—" : long(c.basis)),
            by: (c) => c.basis,
          },
        ]}
      />
      <p className="rates-note">
        Dogleg looks at the screen to read rock numbers while you scan or mine,
        storage lists during an inventory scan, and the refinery screen while
        you are on foot at a refinery. A short look every few seconds is
        compared with the seconds around it, by the FPS the PC could reach with
        that much work. Reading without a pause is compared with the same
        session, ship, place and activity while nothing was read. A menu open on
        the screen or the mining view can change FPS by itself, so a small
        difference is not proof.
      </p>
    </>
  );
}

/** Months of play from the game's own logs, one average for each start. */
function Before({ rows }: { rows: Older[] }) {
  const [over, hover] = useState<Older | null>(null);
  if (!rows.length)
    return (
      <p className="desk-empty">
        No averages in the game's logs yet, or they are still being read.
      </p>
    );
  const top = roof(Math.max(...rows.map((r) => r.fps))),
    patch = (name: string) => name.split(".").slice(0, 3).join(".");
  const versions = new Map<string, Older & { n: number; last: number }>();
  for (const r of rows) {
    const v = versions.get(r.name);
    if (!v) versions.set(r.name, { ...r, n: 1, last: r.at });
    else {
      // Each start counts by its time.
      v.fps = (v.fps * v.secs + r.fps * r.secs) / (v.secs + r.secs);
      v.secs += r.secs;
      v.n++;
      v.last = r.at;
    }
  }
  return (
    <>
      <div className="rates-trend">
        <div className="rates-plot rates-older" onPointerLeave={left(hover)}>
          {[1, 0.5, 0].map((share) => (
            <span key={share} style={{ bottom: share * 100 + "%" }}>
              {top * share}
            </span>
          ))}
          <div
            onPointerDown={across(rows, hover)}
            onPointerMove={across(rows, hover)}
          >
            {rows.map((r, i) => (
              <b
                key={r.at}
                className={
                  i && patch(rows[i - 1].name) !== patch(r.name)
                    ? "rates-new"
                    : undefined
                }
                onMouseEnter={() => hover(r)}
              >
                <i style={{ bottom: (100 * r.fps) / top + "%" }} />
              </b>
            ))}
          </div>
        </div>
        <p className="rates-told">
          {over ? (
            <>
              <b>
                {day(over.at)}, {clock(over.at)}
              </b>{" "}
              · {over.fps.toFixed(1)} FPS on average · {long(over.secs)} · game{" "}
              {over.name}
            </>
          ) : (
            "Each dot is one start of the game, oldest first. A dashed line marks a new game version."
          )}
        </p>
      </div>
      <Table<Older & { n: number; last: number }>
        label="Game versions since July"
        rows={[...versions.values()]}
        id={(v) => v.name}
        first={["Last played", true]}
        empty=""
        columns={[
          { name: "Game version", cell: (v) => v.name, by: (v) => v.at },
          {
            name: "Average FPS",
            number: true,
            cell: (v) => v.fps.toFixed(1),
            by: (v) => v.fps,
          },
          { name: "Starts", number: true, cell: (v) => v.n, by: (v) => v.n },
          {
            name: "Time",
            number: true,
            cell: (v) => long(v.secs),
            by: (v) => v.secs,
          },
          {
            name: "Last played",
            number: true,
            cell: (v) => day(v.last),
            by: (v) => v.last,
          },
        ]}
      />
      <p className="rates-note">
        The game logs one average each time it closes, menus and loading screens
        included, with no place, ship or lows. Do not compare these numbers with
        the other tabs. A session that ended in a crash may be missing.
      </p>
    </>
  );
}

/** The game's frame rate over all play: by session, version, ship and place. */
export function Rates({ mock, back }: { mock: boolean; back: () => void }) {
  const [tab, open] = useKept<TabId>(
      "performance",
      "sessions",
      tabs.map(([id]) => id).filter((id) => id !== "costs" || offers("scan"))
    ),
    [days, period] = useState("30"),
    [doing, setDoing] = useState(""),
    [ship, setShip] = useState(""),
    [place, setPlace] = useState(""),
    [picked, pick] = useState<number | null>(null);
  const ask = new URLSearchParams();
  if (days) ask.set("days", days);
  if (doing) ask.set("doing", doing);
  if (ship) ask.set("ship", ship);
  if (place) ask.set("place", place);
  if (picked != null && tab === "sessions") ask.set("session", "" + picked);
  const { state, failed } = useStore<Answer>("/api/rates?" + ask, 10000);
  const usual = state?.total?.fps ?? 0;
  const row = state?.sessions.find((s) => s.at === picked);

  const figures: Column<Row>[] = [
    {
      name: "FPS",
      number: true,
      cell: (r) => (
        <span className={r.fps < usual * 0.8 ? "amber" : undefined}>
          {r.fps}
        </span>
      ),
      by: (r) => r.fps,
    },
    { name: "Lows", number: true, cell: (r) => r.low, by: (r) => r.low },
    {
      name: "Server",
      number: true,
      cell: (r) => show(r.server),
      by: (r) => r.server ?? 0,
    },
    {
      name: "GPU ms",
      number: true,
      cell: (r) => show(r.gpu, 1),
      by: (r) => r.gpu ?? 0,
    },
    {
      name: "CPU ms",
      number: true,
      cell: (r) => show(r.cpu, 1),
      by: (r) => r.cpu ?? 0,
    },
    {
      name: "Time",
      number: true,
      cell: (r) => long(r.secs),
      by: (r) => r.secs,
    },
  ];
  const groups: Record<
    Exclude<TabId, "sessions" | "costs" | "older">,
    { name: string; empty: string }
  > = {
    patches: { name: "Game version", empty: "No play in this selection." },
    ships: { name: "Ship", empty: "No time in a ship in this selection." },
    places: { name: "Place", empty: "No named place in this selection." },
    doings: { name: "Activity", empty: "No play in this selection." },
  };
  const options = (list?: Count[]) =>
    [...(list || [])]
      .sort((a, b) => b.secs - a.secs)
      .slice(0, 10)
      .map((c) => ({
        id: c.name,
        name: c.name,
        n: Math.max(1, Math.round(c.secs / 60)),
      }));
  const lists: [string, string, string, (id: string) => void, Kind][] = [
    ["Activity", "All play", doing, setDoing, "doing"],
    ["Ship", "Any or none", ship, setShip, "ship"],
    ["Place", "Everywhere", place, setPlace, "place"],
  ];
  return (
    <Desk
      title="Performance"
      mock={mock}
      back={back}
      tabs={tabs
        .filter(([id]) => id !== "costs" || offers("scan"))
        .map(([id, name]) => ({ id, name }))}
      tab={tab}
      open={(id) => open(id as TabId)}
      rail={
        <>
          {tab !== "older" && (
            <div className="desk-filter" role="group" aria-label="Period">
              <h3>Period</h3>
              {periods.map((p) => (
                <button
                  key={p.id}
                  aria-pressed={days === p.id}
                  onClick={() => period(p.id)}
                >
                  <span>{p.name}</span>
                </button>
              ))}
            </div>
          )}
          {tab !== "costs" &&
            tab !== "older" &&
            lists.map(([name, all, value, set, kind]) => (
              <Filter
                key={name}
                name={name + ", minutes"}
                all={all}
                value={value}
                set={set}
                options={options(state?.lists[kind])}
                total={Math.round((state?.every[kind] ?? 0) / 60)}
              />
            ))}
        </>
      }
      side={
        tab === "sessions" && row ? (
          <Picked row={row} found={state!.picked} />
        ) : undefined
      }
    >
      {failed && (
        <p role="alert">
          The frame rates are unavailable. This display needs a CONTROL pairing.
        </p>
      )}
      {state && tab === "older" ? (
        <Before rows={state.older} />
      ) : state && !state.since ? (
        <p className="desk-empty">
          Nothing yet. Dogleg notes the frame rate every 20 seconds while the
          game runs and its debug readings are on.
        </p>
      ) : !state || tab === "older" ? null : tab === "costs" ? (
        <Costs costs={state.costs} />
      ) : (
        <>
          {state.total && (
            <dl className="rates-sum">
              {[
                ["Usual FPS", state.total.fps],
                ["Lows", state.total.low],
                ["Server FPS", show(state.total.server)],
                ["Ping", show(state.total.ping) + " ms"],
                ["Time", long(state.total.secs)],
              ].map(([name, value]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{value}</dd>
                </div>
              ))}
            </dl>
          )}
          {tab === "sessions" ? (
            <>
              {!!state.sessions.length && (
                <Trend rows={state.sessions} picked={picked} pick={pick} />
              )}
              <Table<Session>
                label="Sessions"
                rows={state.sessions}
                id={(r) => "" + r.at}
                picked={picked == null ? "" : "" + picked}
                pick={(id) => pick(id ? +id : null)}
                first={["Session", true]}
                empty="No play in this selection."
                columns={[
                  {
                    name: "Session",
                    cell: (r) => (
                      <>
                        {day(r.at)}
                        <small>
                          {clock(r.at)} to {clock(r.to)}
                        </small>
                      </>
                    ),
                    by: (r) => r.at,
                  },
                  {
                    name: "Game version",
                    cell: (r) => r.name || "—",
                    by: (r) => r.name,
                  },
                  ...(figures as Column<Session>[]),
                ]}
              />
            </>
          ) : (
            <Table<Row>
              key={tab}
              label={groups[tab].name + "s"}
              rows={state[tab]}
              id={(r) => r.name}
              first={tab === "patches" ? ["Last played", true] : ["Time", true]}
              empty={groups[tab].empty}
              columns={[
                {
                  name: groups[tab].name,
                  cell: (r) => r.name,
                  by: (r) => r.name,
                },
                ...figures,
                {
                  name: "Last played",
                  number: true,
                  cell: (r) => day(r.to),
                  by: (r) => r.to,
                },
              ]}
            />
          )}
          <p className="rates-note">
            Usual is the middle of the time. Lows is the slowest second of the
            worst tenth of all 20 second stretches. Amber is a fifth or more
            under the usual rate of this selection. Menus and loading screens
            count only when picked. To judge a new version, pick the same
            activity, ship and place, because those change FPS more than most
            patches. GPU and CPU ms are the time each needs for one picture: the
            higher one holds your FPS back. The game sends averages about once a
            second, so a single stutter does not show. Flights from before this
            page existed have no place and no GPU or CPU time.
          </p>
        </>
      )}
    </Desk>
  );
}

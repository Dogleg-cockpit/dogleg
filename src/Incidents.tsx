import { Sheet, useKept } from "./Page";
import { Table } from "./Desk";
import { Kills, Losses, Stops, useFights } from "./Fights";
import React, { useEffect, useState } from "react";
import { lasting, type Rental } from "./Goal";
import { Spark } from "./Live";
import "./incidents.css";

export type Death = {
  id: number;
  /** The moment itself, where it is known better than by the log. */
  at?: number;
  title: string;
  detail: string;
  basis: string;
  place: string;
  age?: number;
};
export type Low = {
  level: number;
  free: number;
  total: number;
  game: number | null;
  used: number;
};
type Crash = {
  start: number;
  at: number;
  end: "crash" | "gpu" | "memory" | "video" | "hang" | "cut";
  error: string;
  game: number | null;
  free: number | null;
  ship: string;
  scene: {
    at: number;
    ship: string;
    place: string;
    doing: string;
    game: number | null;
    free: number | null;
  } | null;
};
type Answer = {
  deaths: Death[];
  /** Knocked down and up again. */
  downs: Death[];
  crashes: Crash[];
  memory: {
    running: boolean;
    game: number | null;
    all: number | null;
    free: number;
    total: number;
    spare: number;
    level: number;
    left: number | null;
    past: [number, number, number][];
  } | null;
};
const gb = (mb?: number | null) =>
  mb == null ? "—" : (mb / 1024).toFixed(1) + " GB";
export const when = (at: number) =>
  new Date(at).toLocaleString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
const ends: Record<Crash["end"], [string, string]> = {
  crash: ["The game crashed", "Its own crash report names a program error."],
  gpu: ["The graphics card crashed", "The game's crash report blames the GPU."],
  memory: ["The PC ran out of memory", "The game's crash report says so."],
  video: ["The graphics card ran out of memory", "The crash report says so."],
  hang: ["The game stopped responding", "Its own crash report says so."],
  cut: [
    "The game stopped without closing",
    "It left no crash report. It may have been ended by hand, or the PC went down.",
  ],
};

function remembered(): string[] {
  try {
    const list = JSON.parse(sessionStorage.getItem("notices.closed") || "[]");
    return Array.isArray(list) ? list.map(String).slice(-20) : [];
  } catch {
    return [];
  }
}
/** Things left in the storage of a ship, when the player gets in or out. */
export type Gear = { id: string; title: string; text: string; note: string };
/** Pop-ups on every page: a death, gear left in a ship, short memory and a
 *  rental about to end. */
export function Notices({
  f,
  rentals,
}: {
  f: { death?: Death | null; memory?: Low | null; gear?: Gear | null };
  rentals?: Rental[];
}) {
  const [closed, close] = useState<string[]>(remembered);
  // A closed pop-up stays closed on the next page and after a reload.
  useEffect(() => {
    try {
      sessionStorage.setItem("notices.closed", JSON.stringify(closed));
    } catch {}
  }, [closed]);
  const list: {
    id: string;
    tone: string;
    title: string;
    text: string;
    note?: string;
  }[] = [];
  if (f.death)
    list.push({
      id: "death" + f.death.id,
      tone: "bad",
      title: f.death.title,
      text: f.death.detail,
      note: [f.death.place, f.death.basis].filter(Boolean).join(" · "),
    });
  if (f.gear)
    list.push({
      id: "gear" + f.gear.id,
      tone: "warn",
      title: f.gear.title,
      text: f.gear.text,
      note: f.gear.note,
    });
  const m = f.memory;
  // A warning that was closed comes back once, when it turns urgent.
  if (m)
    list.push({
      id: "memory" + m.level,
      tone: m.level > 1 ? "bad" : "warn",
      title:
        m.level > 1
          ? "The PC is almost out of memory"
          : "Memory is running low",
      text:
        gb(m.free) +
        " free of " +
        gb(m.total) +
        (m.game == null ? "" : " · the game holds " + gb(m.game)),
      note: "Restart the game at the next safe place.",
    });
  for (const r of rentals || []) {
    const left = r.ends - Date.now();
    if (left > 0 && left < 3 * 3600000)
      list.push({
        id: "rental" + r.at,
        tone: "warn",
        title: "Your " + r.ship + " rental ends soon",
        text: "About " + lasting(left) + " left",
        note: "Worked out from when you paid",
      });
  }
  // Once the memory is fine again, its next warning is a new one.
  useEffect(() => {
    if (!m) close((c) => c.filter((id) => !id.startsWith("memory")));
  }, [!m]);
  const open = list.filter((n) => !closed.includes(n.id));
  if (!open.length) return null;
  return (
    <div className="notices">
      {open.map((n) => (
        <section key={n.id} className={n.tone} role="alert">
          <div>
            <b>{n.title}</b>
            <p>{n.text}</p>
            {n.note && <small>{n.note}</small>}
          </div>
          <button
            aria-label={"Close: " + n.title}
            onClick={() => close([...closed, n.id])}
          >
            ×
          </button>
        </section>
      ))}
    </div>
  );
}

export function IncidentsPage({
  mock,
  close,
}: {
  mock?: boolean;
  close: () => void;
}) {
  const [data, set] = useState<Answer>(),
    [error, fail] = useState(""),
    [tab, open] = useKept<string>("incidents", "deaths", [
      "deaths",
      "lost",
      "stops",
      "kills",
    ]),
    fights = useFights(),
    more = fights.data;
  useEffect(() => {
    let gone = false;
    async function load() {
      try {
        const r = await fetch("/api/incidents", { cache: "no-store" });
        if (gone) return;
        if (!r.ok)
          throw Error(
            r.status === 403
              ? "Pair this display for controls to see incidents."
              : "Incidents are unavailable. Check the connection."
          );
        set(await r.json());
        fail("");
      } catch (e) {
        if (!gone) fail((e as Error).message);
      }
    }
    load();
    const poll = setInterval(() => !document.hidden && load(), 5000);
    return () => {
      gone = true;
      clearInterval(poll);
    };
  }, []);
  const m = data?.memory;
  const tabs: [string, string, number?][] = [
    ["deaths", "Deaths and crashes"],
    ["lost", "Ships lost", more?.lost.length],
    ["stops", "Jumps cut short", more?.stops.length],
    ["kills", "Ships shot down", more?.kills.length],
  ];
  return (
    <Sheet
      title="Incidents"
      kind="incidents"
      mock={mock}
      back={close}
      tools={
        <nav className="desk-tabs" aria-label="Incidents views">
          {tabs.map(([id, name, n]) => (
            <button key={id} aria-pressed={id === tab} onClick={() => open(id)}>
              {name}
              {n != null && <i>{n}</i>}
            </button>
          ))}
        </nav>
      }
    >
      {error && <p role="alert">{error}</p>}
      {tab !== "deaths" && fights.error && <p role="alert">{fights.error}</p>}
      {more && tab === "lost" && <Losses data={more} />}
      {more && tab === "stops" && <Stops data={more} />}
      {more && tab === "kills" && <Kills data={more} />}
      {data && tab === "deaths" && (
        <div className="sheet-cols">
          <div>
            <h4>Memory now</h4>
            {!m ? (
              <p>Not read yet.</p>
            ) : (
              <section
                className={"memory" + ["", " warn", " bad"][m.level]}
                aria-label="Memory"
              >
                <div className="earn-tiles">
                  <div>
                    <small>Free of {gb(m.total)}</small>
                    <b>{gb(m.free)}</b>
                  </div>
                  <div>
                    <small>The game holds</small>
                    <b>{m.running ? gb(m.game) : "Not running"}</b>
                  </div>
                </div>
                {m.past.length > 3 && (
                  <div
                    className="memory-trace"
                    title={
                      "Game memory over " +
                      lasting(m.past[m.past.length - 1][0] - m.past[0][0])
                    }
                  >
                    <Spark points={m.past.map((p) => p[1])} floor={0} />
                  </div>
                )}
                <p>
                  {!m.running
                    ? "The watch starts with the game."
                    : m.left != null && m.left < 120
                      ? "At this pace the memory is gone in about " +
                        lasting(m.left * 60000) +
                        "."
                      : m.level
                        ? "Restart the game at the next safe place."
                        : "There is enough. You get a warning before it runs out."}
                </p>
              </section>
            )}
            <p className="contracts-source">
              Read from the game's own logs, at first back to 45 days, and kept
              encrypted on the gaming PC. The log names what destroyed a ship.
              For other deaths it names no cause. The moment of a death or a
              knockdown on foot comes from the telemetry when the game sends it.
              What you were doing is known for crashes that happen while Dogleg
              runs. Memory figures come from Windows, never from inside the
              game.
            </p>
          </div>
          <div>
            <h4>
              Deaths · {data.deaths.length}
              {!!data.downs.length && " · knocked down " + data.downs.length}
            </h4>
            {!!(data.deaths.length + data.downs.length) && (
              <Table
                label="Deaths"
                rows={[...data.deaths, ...data.downs]}
                id={(d) => String(d.id)}
                first={["When", true]}
                empty=""
                columns={[
                  {
                    name: "When",
                    cell: (d) => (
                      <span className="line">{when(d.at ?? d.id)}</span>
                    ),
                    by: (d) => d.at ?? d.id,
                    number: true,
                  },
                  {
                    name: "What happened",
                    cell: (d) => (
                      <>
                        <b>{d.title}</b>
                        <small>{d.detail}</small>
                      </>
                    ),
                    by: (d) => d.title,
                  },
                  {
                    name: "Where",
                    cell: (d) => d.place || "—",
                    by: (d) => d.place || "",
                  },
                  {
                    name: "Known from",
                    cell: (d) => <small>{d.basis}</small>,
                    by: (d) => d.basis || "",
                  },
                ]}
              />
            )}
            {!data.deaths.length && <p>None in the logs that are kept.</p>}
            <button
              onClick={() =>
                fetch("/api/incidents", {
                  method: "POST",
                  headers: { "Content-Type": "application/json" },
                  body: JSON.stringify({ op: "sample" }),
                })
                  .then((r) => {
                    if (!r.ok) throw Error();
                  })
                  .catch(() => fail("The example could not be shown."))
              }
            >
              Show an example pop-up
            </button>
            <h4>Game crashes · {data.crashes.length}</h4>
            {!!data.crashes.length && (
              <Table
                label="Game crashes"
                rows={data.crashes}
                id={(c) => String(c.start)}
                first={["When", true]}
                empty=""
                columns={[
                  {
                    name: "When",
                    cell: (c) => <span className="line">{when(c.at)}</span>,
                    by: (c) => +c.at,
                    number: true,
                  },
                  {
                    name: "After",
                    cell: (c) => lasting(c.at - c.start),
                    by: (c) => c.at - c.start,
                    number: true,
                  },
                  {
                    name: "What happened",
                    cell: (c) => (
                      <>
                        <b>{ends[c.end][0]}</b>
                        <small>
                          {ends[c.end][1]}
                          {c.error && " " + c.error}
                        </small>
                      </>
                    ),
                    by: (c) => ends[c.end][0],
                  },
                  {
                    name: "What you were doing",
                    cell: (c) =>
                      c.scene
                        ? [c.scene.doing, c.scene.ship, c.scene.place]
                            .filter(Boolean)
                            .join(" · ")
                        : c.ship
                          ? "Last seat: " + c.ship
                          : "Not recorded",
                  },
                  {
                    name: "Game held",
                    cell: (c) =>
                      (c.game ?? c.scene?.game) != null
                        ? gb(c.game ?? c.scene?.game)
                        : "—",
                    by: (c) => c.game ?? c.scene?.game ?? 0,
                    number: true,
                  },
                  {
                    name: "Free",
                    cell: (c) =>
                      (c.free ?? c.scene?.free) != null
                        ? gb(c.free ?? c.scene?.free)
                        : "—",
                    by: (c) => c.free ?? c.scene?.free ?? 0,
                    number: true,
                  },
                ]}
              />
            )}
            {!data.crashes.length && <p>None in the logs that are kept.</p>}
          </div>
        </div>
      )}
    </Sheet>
  );
}

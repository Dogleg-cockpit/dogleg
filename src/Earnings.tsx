import { Sheet, useKept } from "./Page";
import { Table } from "./Desk";
import React, { useEffect, useRef, useState } from "react";
import { Icon } from "./Icons";
import { Backup } from "./Backup";
import { Asked, Jobs, Ships, type Costs } from "./Jobs";
import { GoalTab } from "./Goal";
import "./earnings.css";
import { Pick } from "./Pick";
import { Past } from "./Past";

type Head = {
  id: number;
  start: number;
  last: number;
  played: number;
  idle: number;
  net: number;
};
type Load = {
  id: number;
  at: number;
  work: string;
  name: string;
  scu: number;
  value: number;
};
type Report = Head & {
  opening: number;
  closing: number;
  earned: number;
  spent: number;
  explained: number;
  perHour: number | null;
  netPerHour: number | null;
  groups: { name: string; sum: number; count: number }[];
  changes: number;
  rows: {
    at: number;
    delta: number;
    group: string;
    label: string;
    place: string;
    basis: "amount" | "time" | "ship" | "you" | null;
  }[];
  contracts: number;
  ready: { at: number; label: string }[];
  loads: Load[];
};
type Answer = Costs & {
  sessions: Head[];
  session: Report | null;
  timers: { id: number; place: string; left: number }[];
};
export type Typed = { work: string; name: string; scu: number; value: number };

const whole = (n: number) => Math.round(n).toLocaleString("en-US");
const signed = (n: number) =>
  (n > 0 ? "+" : n < 0 ? "−" : "") + whole(Math.abs(n));
const clock = (at: number) =>
  new Date(at).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
  });
const span = (ms: number) => {
  const m = Math.floor(ms / 60000);
  return m < 60 ? m + " min" : Math.floor(m / 60) + " h " + (m % 60) + " min";
};
const day = (at: number) =>
  new Date(at).toLocaleDateString(undefined, {
    weekday: "short",
    day: "numeric",
    month: "short",
  });
// What each kind of work sells, to set typed figures beside real sales.
const sold: Record<string, string> = {
  Mining: "Ore and minerals sold",
  Salvage: "Salvage sold",
  Hauling: "Cargo sold",
};

async function call(
  body?: object,
  session?: number,
  path = "/api/earnings"
): Promise<Answer> {
  const r = await fetch(
    path + (!body && session ? "?session=" + session : ""),
    body
      ? {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        }
      : { cache: "no-store" }
  );
  if (!r.ok)
    throw Error(
      {
        403: "Pair this display for controls to see earnings.",
        404: "That is no longer in the report.",
        409: "That entry does not fit there.",
        400: "Check the figures you typed.",
      }[r.status] || "Earnings are unavailable. Check the connection."
    );
  return r.json();
}
/** Send a load sheet to the running session. */
export const logLoads = (loads: Typed[]) =>
  call({ op: "add", session: null, loads });

export function EarningsPage({
  mock,
  close,
  recap,
}: {
  mock?: boolean;
  close: () => void;
  /** Open the one-page recap of a session. */
  recap: (session: number) => void;
}) {
  const [data, set] = useState<Answer>(),
    [pick, choose] = useState<number>(),
    [tab, show] = useKept<"jobs" | "ships" | "sessions" | "past" | "goal">(
      "earnings",
      "jobs",
      ["jobs", "ships", "sessions", "past", "goal"]
    ),
    [error, fail] = useState("");
  const turn = useRef(0);
  async function run(body?: object, path?: string) {
    const mine = ++turn.current;
    try {
      const next = await call(body, pick, path);
      if (mine !== turn.current) return false;
      set(next);
      fail("");
      return true;
    } catch (e) {
      if (mine === turn.current) fail((e as Error).message);
      return false;
    }
  }
  useEffect(() => {
    run();
    const poll = setInterval(() => !document.hidden && run(), 5000);
    return () => {
      clearInterval(poll);
      turn.current++;
    };
  }, [pick]);
  const s = data?.session;
  const tag = (body: object) => run(body, "/api/spending");
  const income = s?.groups.filter((g) => g.sum > 0) || [],
    costs = (s?.groups.filter((g) => g.sum < 0) || []).slice().reverse();
  const bars = (list: Report["groups"], total: number, kind: string) =>
    list.map((g) => (
      <div className={"earn-bar " + kind} key={g.name}>
        <span>
          {g.name}
          <small>× {g.count}</small>
        </span>
        <b>{signed(g.sum)}</b>
        <i>
          <u style={{ width: (100 * Math.abs(g.sum)) / total + "%" }} />
        </i>
      </div>
    ));
  return (
    <Sheet
      title="Earnings"
      kind="earnings"
      mock={mock}
      back={close}
      tools={
        <nav className="desk-tabs" aria-label="Earnings views">
          {(["jobs", "ships", "sessions", "past", "goal"] as const).map((t) => (
            <button key={t} aria-pressed={tab === t} onClick={() => show(t)}>
              {
                {
                  jobs: "Jobs",
                  ships: "Ships",
                  sessions: "Sessions",
                  past: "Since summer",
                  goal: "Goal",
                }[t]
              }
            </button>
          ))}
        </nav>
      }
    >
      {error && <p role="alert">{error}</p>}
      {tab === "past" && <Past />}
      {tab !== "sessions" && tab !== "past" && (
        <div className="sheet-cards">
          {(tab === "jobs" || tab === "ships") && data && (
            <Asked data={data} tag={tag} />
          )}
          {tab === "goal" && <GoalTab ships={data?.ships} />}
          {tab === "ships" && data && (
            <Ships
              data={data}
              tag={tag}
              assign={(body) => run(body, "/api/jobs")}
            />
          )}
          {tab === "jobs" && data && (
            <Jobs
              jobs={data.jobs}
              refining={data.refining}
              run={(body) => run(body, "/api/jobs")}
              refresh={() => run()}
            />
          )}
        </div>
      )}
      {tab === "sessions" && data && !s && !error && (
        <p>
          No session yet. One starts as soon as the game reports your balance in
          play.
        </p>
      )}
      {tab === "sessions" && !!data?.sessions.length && (
        <select
          aria-label="Session"
          value={s?.id}
          onChange={(e) =>
            choose(
              +e.target.value === data.sessions[0].id
                ? undefined
                : +e.target.value
            )
          }
        >
          {data.sessions.map((h) => (
            <option key={h.id} value={h.id}>
              {day(h.start)} {clock(h.start)}–{clock(h.last)} · {span(h.played)}{" "}
              · {signed(h.net)}
            </option>
          ))}
        </select>
      )}
      {tab === "sessions" && s && (
        <div className="sheet-cols two">
          <div>
            <button className="earn-recap" onClick={() => recap(s.id)}>
              <Icon name="log" />
              Session recap
            </button>
            <div className="earn-head">
              <strong>
                {s.perHour == null ? "—" : whole(s.perHour)}
                <small>aUEC earned per hour</small>
              </strong>
              <p>
                {s.perHour == null
                  ? "The hourly figure starts after five minutes of play."
                  : signed(s.netPerHour!) +
                    " per hour after spending" +
                    (s.idle >= 60000
                      ? " · " + span(s.idle) + " idle left out"
                      : "")}
              </p>
            </div>
            <div className="earn-tiles">
              {[
                ["Earned", whole(s.earned)],
                ["Spent", whole(s.spent)],
                ["Balance change", signed(s.closing - s.opening)],
                ["Time played", span(s.played)],
              ].map(([k, v]) => (
                <div key={k}>
                  <small>{k}</small>
                  <b>{v}</b>
                </div>
              ))}
            </div>
            <h4>What earned it</h4>
            {income.length ? (
              bars(income, s.earned, "in")
            ) : (
              <p>Nothing earned in this session yet.</p>
            )}
            {!!costs.length && (
              <>
                <h4>What it cost</h4>
                {bars(costs, s.spent, "out")}
              </>
            )}
            <h4>Work this session</h4>
            <div className="contract-row">
              <span>Contracts completed</span>
              <b>{s.contracts}</b>
            </div>
            {s.ready.map((r, i) => (
              <div className="contract-row done" key={i}>
                <time>{clock(r.at)}</time>
                <span>Refinery ready: {r.label}</span>
              </div>
            ))}
            {pick == null &&
              data!.timers.map((t) => (
                <div className="contract-row" key={"t" + t.id}>
                  <span>Refinery timer: {t.place || "order"}</span>
                  <b>{t.left ? span(t.left * 1000 + 59999) : "Ready"}</b>
                </div>
              ))}
            <details className="earn-hand" open={!!s.loads.length}>
              <summary>Add yield or cargo by hand</summary>
              {Object.keys(sold).map((work) => {
                const list = s.loads.filter((l) => l.work === work);
                if (!list.length) return null;
                const sum = (k: "scu" | "value") =>
                  list.reduce((n, l) => n + l[k], 0);
                return (
                  <div className="earn-work" key={work}>
                    <p>
                      <b>{work}</b> {+sum("scu").toFixed(3)} SCU · valued at{" "}
                      {whole(sum("value"))} ·{" "}
                      {whole(
                        s.groups.find((g) => g.name === sold[work])?.sum || 0
                      )}{" "}
                      {sold[work].toLowerCase()}
                    </p>
                    {list.map((l) => (
                      <div className="contract-row" key={l.id}>
                        <span>{l.name}</span>
                        <b>
                          {l.scu} SCU · {whole(l.value)}
                        </b>
                        <button
                          aria-label={"Remove " + l.name}
                          onClick={() =>
                            run({ op: "remove", session: s.id, id: l.id })
                          }
                        >
                          ×
                        </button>
                      </div>
                    ))}
                  </div>
                );
              })}
              <form
                className="earn-form"
                onSubmit={async (e) => {
                  e.preventDefault();
                  const form = e.currentTarget,
                    f = new FormData(form);
                  const ok = await run({
                    op: "add",
                    session: s.id,
                    loads: [
                      {
                        work: f.get("work"),
                        name: f.get("name"),
                        scu: Number(f.get("scu")),
                        value: Number(f.get("value")),
                      },
                    ],
                  });
                  if (ok) form.reset();
                }}
              >
                <select name="work" aria-label="Kind of work">
                  {Object.keys(sold).map((w) => (
                    <option key={w}>{w}</option>
                  ))}
                </select>
                <Pick
                  name="name"
                  required
                  lists={["goods", "items"]}
                  maxLength={80}
                  aria-label="Material or cargo"
                  placeholder="Material or cargo"
                />
                <input
                  name="scu"
                  type="number"
                  required
                  min="0.001"
                  max="1000000"
                  step="0.001"
                  aria-label="SCU"
                  placeholder="SCU"
                />
                <input
                  name="value"
                  type="number"
                  min="0"
                  step="any"
                  aria-label="Total value in aUEC"
                  placeholder="Total aUEC"
                />
                <button>Add</button>
              </form>
            </details>
          </div>
          <div>
            <h4>Every change · {s.changes}</h4>
            <Table
              label="Every change"
              rows={s.rows.map((r, i) => ({ ...r, i }))}
              id={(r) => String(r.i)}
              first={["Time", true]}
              empty="No change in this session yet."
              columns={[
                {
                  name: "Time",
                  cell: (r) => clock(r.at),
                  by: (r) => r.at,
                  number: true,
                },
                {
                  name: "What",
                  cell: (r) => <b>{r.label || r.group}</b>,
                  by: (r) => r.label || r.group,
                },
                {
                  name: "Kind",
                  cell: (r) => (r.basis ? r.group : "Not explained"),
                  by: (r) => (r.basis ? r.group : ""),
                },
                {
                  name: "Where",
                  cell: (r) => r.place || "—",
                  by: (r) => r.place || "",
                },
                {
                  name: "Known from",
                  cell: (r) =>
                    r.basis === "amount" ? (
                      "The game log"
                    ) : r.basis === "time" ? (
                      "Matched by time"
                    ) : r.basis === "you" || r.basis === "ship" ? (
                      <button
                        className="desk-link"
                        aria-label={
                          "Change what " + whole(-r.delta) + " was for"
                        }
                        onClick={async () => {
                          if (await tag({ at: r.at })) show("ships");
                        }}
                      >
                        {r.basis === "ship" ? "Worked out" : "You"} · change
                      </button>
                    ) : r.basis ? (
                      "The game log"
                    ) : (
                      "Not in the game log"
                    ),
                },
                {
                  name: "aUEC",
                  cell: (r) => (
                    <span className={r.delta > 0 ? "mint" : ""}>
                      {signed(r.delta)}
                    </span>
                  ),
                  by: (r) => r.delta,
                  number: true,
                },
              ]}
            />
            {s.changes > s.rows.length && (
              <p>The newest {s.rows.length} changes are listed.</p>
            )}
            <button
              className="earn-delete"
              onClick={async () => {
                if (
                  confirm(
                    "Permanently delete this session's earnings and what you typed for it? Copies in the daily backups go away within 30 backup days."
                  ) &&
                  (await run({ op: "delete", session: s.id }))
                )
                  choose(undefined);
              }}
            >
              Delete this session
            </button>
          </div>
        </div>
      )}
      {tab === "sessions" && (
        <p className="contracts-source">
          Changes come from the balance the game reports. Sales and purchases
          are matched to the game's own log by their exact amount. The log has
          no contract payouts and no amount for raw ore, so those are matched by
          time. Refinery fees and ship services are not logged at all, and an
          insurance claim has no price there: see Ships. Saved encrypted on the
          gaming PC only, for up to 90 days or 60 sessions. A break of 30
          minutes starts a new session.
        </p>
      )}
      <Backup />
    </Sheet>
  );
}

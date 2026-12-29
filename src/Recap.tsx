import React, { useEffect, useState } from "react";
import { Icon, type IconName } from "./Icons";
import { Backup } from "./Backup";
import { PageHeader } from "./Page";
import type { Got } from "./Contracts";
import "./recap.css";

type Totals = {
  airborne: number;
  takeoffs: number;
  landings: number;
  jumps: number;
  meters: number;
};
type Answer = {
  sessions?: { id: number }[];
  session: {
    id: number;
    start: number;
    last: number;
    played: number;
    net: number;
    earned: number;
    spent: number;
    closing: number;
    perHour: number | null;
    groups: { name: string; sum: number; count: number }[];
    done: { at: number; title: string; paid: number | null }[];
    flights: { ship: string; class: string; totals: Totals }[];
  } | null;
  blueprints: Got[];
  timers: { id: number; place: string; left: number }[];
  collect: { at: number; place: string }[];
};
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
const far = (m: number) =>
  m < 1e6
    ? (m / 1e3).toFixed(0) + " km"
    : m < 1e9
      ? (m / 1e6).toFixed(1) + " Mm"
      : (m / 1e9).toFixed(1) + " Gm";
const many = (n: number, word: string) => n + " " + word + (n === 1 ? "" : "s");

function Block({
  icon,
  title,
  count,
  children,
}: {
  icon: IconName;
  title: string;
  count?: string | number;
  children: React.ReactNode;
}) {
  return (
    <section aria-label={title}>
      <h2>
        <Icon name={icon} />
        {title}
        {count != null && <b>{count}</b>}
      </h2>
      <div>{children}</div>
    </section>
  );
}
/** One page about a play session. Opens by itself when the game closes. */
export function Recap({
  session,
  mock,
  back,
  home,
  from,
}: {
  session?: number;
  mock?: boolean;
  /** Back to where the recap was opened from. */
  back: () => void;
  /** To the cockpit, when that is not where it was opened from. */
  home?: () => void;
  /** The page it was opened from, when that is not the cockpit. */
  from?: string;
}) {
  const [data, set] = useState<Answer>(),
    [error, fail] = useState("");
  useEffect(() => {
    let gone = false;
    async function load() {
      try {
        const r = await fetch(
          "/api/recap" + (session ? "?session=" + session : ""),
          { cache: "no-store" }
        );
        if (gone) return;
        if (!r.ok)
          throw Error(
            r.status === 403
              ? "Pair this display for controls to see the recap."
              : "The recap is unavailable. Check the connection."
          );
        set(await r.json());
        fail("");
      } catch (e) {
        if (!gone) fail((e as Error).message);
      }
    }
    load();
    const timer = setInterval(() => !document.hidden && load(), 10000);
    return () => {
      gone = true;
      clearInterval(timer);
    };
  }, [session]);
  const s = data?.session;
  const flown = s?.flights.filter((f) => f.totals.airborne > 0) || [];
  const latest = !!s && data?.sessions?.[0]?.id === s.id;
  const total = (k: keyof Totals) => flown.reduce((n, f) => n + f.totals[k], 0);
  return (
    <main className="recap" aria-label="Last session">
      <PageHeader
        title="Last session"
        mock={mock}
        back={(from && home) || back}
        up={from ? { label: from, go: back } : undefined}
      />
      <div className="recap-title">
        <div>
          <small>Session recap</small>
          <h1>
            {s
              ? new Date(s.start).toLocaleDateString(undefined, {
                  weekday: "long",
                  day: "numeric",
                  month: "long",
                })
              : "Session recap"}
          </h1>
        </div>
        {s && (
          <p>
            {clock(s.start)}–{clock(s.last)} · {span(s.played)} played
          </p>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
      {data && !s && !error && <p>No play session has been saved yet.</p>}
      {data && s && (
        <div className="recap-grid">
          <Block icon="coins" title="Money">
            <strong className={s.net < 0 ? "minus" : ""}>
              {signed(s.net)}
              <small>aUEC</small>
            </strong>
            <p>
              Earned {whole(s.earned)} · spent {whole(s.spent)}
              {s.perHour != null &&
                " · " + whole(s.perHour) + " earned an hour"}
            </p>
            {s.groups.map((g) => (
              <div className="contract-row" key={g.name}>
                <span>
                  {g.name} <small>× {g.count}</small>
                </span>
                <b className={g.sum > 0 ? "plus" : "minus"}>{signed(g.sum)}</b>
              </div>
            ))}
            <p>Balance at the end: {whole(s.closing)}</p>
          </Block>
          <Block
            icon="speed"
            title="Flights"
            count={flown.length ? span(total("airborne")) : undefined}
          >
            {flown.length ? (
              <>
                {flown.map((f) => (
                  <div className="contract-row" key={f.class}>
                    <span>
                      {f.ship}
                      <small>
                        {many(f.totals.takeoffs, "takeoff")} ·{" "}
                        {many(f.totals.landings, "landing")} ·{" "}
                        {many(f.totals.jumps, "jump")}
                      </small>
                    </span>
                    <b>
                      {span(f.totals.airborne)}
                      <small>{far(f.totals.meters)}</small>
                    </b>
                  </div>
                ))}
              </>
            ) : (
              <p>No time in the air as pilot.</p>
            )}
          </Block>
          <Block icon="brief" title="Contracts" count={s.done.length}>
            {s.done.map((c, i) => (
              <div className="contract-row" key={i}>
                <time>{clock(c.at)}</time>
                <span>{c.title}</span>
                <b className={c.paid ? "plus" : ""}>
                  {c.paid ? signed(c.paid) : "Payout not seen"}
                </b>
              </div>
            ))}
            {s.done.length ? (
              <p>
                Payouts are matched by time. The game log does not give them.
              </p>
            ) : (
              <p>None completed.</p>
            )}
          </Block>
          <Block icon="print" title="Blueprints" count={data.blueprints.length}>
            {data.blueprints.map((b) => (
              <div className="contract-row" key={b.name}>
                <time>{clock(+new Date(b.at))}</time>
                <span>
                  {b.name}
                  {b.from && <small>From {b.from}</small>}
                </span>
              </div>
            ))}
            {!data.blueprints.length && <p>No new ones.</p>}
          </Block>
          {latest && (
            <Block icon="ops" title="Still refining">
              {data.timers.map((t) => (
                <div className="contract-row" key={t.id}>
                  <span>
                    {t.place || "Refinery order"}
                    <small>
                      {t.left
                        ? "Ready around " +
                          new Date(Date.now() + t.left * 1000).toLocaleString(
                            "en-GB",
                            {
                              weekday: "short",
                              hour: "2-digit",
                              minute: "2-digit",
                            }
                          )
                        : "Your timer ran out"}
                    </small>
                  </span>
                  <b className={t.left ? "" : "plus"}>
                    {t.left ? span(t.left * 1000 + 59999) : "Ready"}
                  </b>
                </div>
              ))}
              {data.collect.map((c) => (
                <div className="contract-row" key={c.place + c.at}>
                  <span>
                    {c.place}
                    <small>Finished, and nothing sold from it since</small>
                  </span>
                  <b className="plus">Collect</b>
                </div>
              ))}
              {!data.timers.length && !data.collect.length && (
                <p>No refinery timer set.</p>
              )}
              <p>
                The game does not report running orders. This shows the timers
                you set under Mining.
              </p>
            </Block>
          )}
        </div>
      )}
      <Backup />
    </main>
  );
}

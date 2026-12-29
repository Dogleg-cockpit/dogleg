import React, { useEffect, useState } from "react";
import { Pick } from "./Pick";

// What the player saves for, when rentals run out, and how far the fuel goes.

export type Rental = {
  at: number;
  ship: string;
  days: number;
  price: number;
  shop: string;
  ends: number;
  left: number;
};
export type Plan = {
  goal: {
    name: string;
    price: number;
    left: number | null;
    hours: number | null;
  } | null;
  balance: number | null;
  hourly: number | null;
  played: number;
  rentals: Rental[];
};
export type Range = {
  /** Seconds of hydrogen left at the burn of the last two minutes. */
  h2s?: number | null;
  h2idle?: boolean;
  /** Quantum range in gigameters, once a jump in this ship has shown it. */
  far?: number;
  jumps?: number;
  usual?: number;
  /** Quantum fuel left on arrival, as a share of the tank. */
  after?: number;
  /** What the plotted jump takes and leaves, as shares of the tank. */
  need?: number;
  then?: number;
};
const whole = (n: number) => Math.round(n).toLocaleString("en-US");
/** "4 h 40 min", or days once it is that long. */
export function lasting(ms: number) {
  const m = Math.max(0, Math.round(ms / 60000));
  if (m < 60) return m + " min";
  if (m < 48 * 60) return Math.floor(m / 60) + " h " + (m % 60) + " min";
  return Math.floor(m / 1440) + " days " + Math.floor((m % 1440) / 60) + " h";
}

/** A short note beside a fuel reading. */
export function FuelNote({
  range,
  tank,
}: {
  range?: Range | null;
  tank: "h2" | "qt";
}) {
  if (!range) return null;
  if (tank === "h2") {
    const text = range.h2s
      ? "≈ " + lasting(range.h2s * 1000) + " left"
      : range.h2idle
        ? "Hardly burning now"
        : "";
    return text ? (
      <small
        className={"fuel-note" + (range.h2s && range.h2s < 900 ? " short" : "")}
        title="How long the hydrogen lasts at this burn, worked out from the last two minutes of flight"
      >
        {text}
      </small>
    ) : null;
  }
  if (range.after == null && range.need != null && range.then != null)
    return (
      <small
        className={"fuel-note" + (range.then < 0.05 ? " short" : "")}
        title="The fuel the game's log gives for the route you plotted, against the size of this ship's tank. Set beside earlier jumps it lay within about half a point."
      >
        {range.then < 0
          ? "Too low · needs " + Math.round(range.need * 100) + "%"
          : "Jump " +
            Math.round(range.need * 100) +
            "% · leaves " +
            Math.round(range.then * 100) +
            "%"}
      </small>
    );
  if (range.far == null && range.after == null)
    return (
      <small
        className="fuel-note"
        title="The game gives no quantum range. Dogleg learns it for each ship from a jump of about 1 Gm or more."
      >
        Range after a jump
      </small>
    );
  return (
    <small
      className={
        "fuel-note" +
        ((range.after ?? 1) < 0.05 || range.jumps === 0 ? " short" : "")
      }
      title={
        "Worked out from this ship's own jumps." +
        (range.usual
          ? " Jumps are counted at " + range.usual + " Gm, its usual long one."
          : "")
      }
    >
      {range.after != null
        ? "≈ " + Math.max(0, Math.round(range.after * 100)) + "% on arrival"
        : "≈ " +
          Math.round(range.far ?? 0) +
          " Gm" +
          (range.jumps == null
            ? ""
            : range.jumps === 0
              ? " · no full jump"
              : " · " + range.jumps + (range.jumps === 1 ? " jump" : " jumps"))}
    </small>
  );
}

async function call(body?: object): Promise<Plan> {
  const r = await fetch(
    "/api/goal",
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
        400: "Type a name and a price of at least 1 aUEC.",
        403: "Pair this display for controls to see the goal.",
      }[r.status] || "The goal is unavailable. Check the connection."
    );
  return r.json();
}
/** The goal for the header. Read again when the Earnings page closes. */
export function useGoal(on: boolean, open: boolean) {
  const [plan, set] = useState<Plan>();
  useEffect(() => {
    if (!on || open) return;
    let gone = false;
    const load = () =>
      call()
        .then((p) => !gone && set(p))
        .catch(() => {});
    load();
    const timer = setInterval(() => !document.hidden && load(), 60000);
    return () => {
      gone = true;
      clearInterval(timer);
    };
  }, [on, open]);
  return plan;
}

export function GoalTab({ ships }: { ships?: [string, string][] }) {
  const [plan, set] = useState<Plan>(),
    [error, fail] = useState(""),
    [editing, edit] = useState(false);
  async function run(body?: object) {
    try {
      set(await call(body));
      fail("");
      return true;
    } catch (e) {
      fail((e as Error).message);
      return false;
    }
  }
  useEffect(() => {
    run();
    const timer = setInterval(() => !document.hidden && run(), 10000);
    return () => clearInterval(timer);
  }, []);
  const g = plan?.goal,
    share =
      g && plan.balance != null
        ? Math.min(1, Math.max(0, plan.balance / g.price))
        : 0;
  return (
    <>
      {error && <p role="alert">{error}</p>}
      {plan && g && !editing && (
        <section className="goal" aria-label="Savings goal">
          <small>Saving for</small>
          <h3>{g.name}</h3>
          <strong className={g.left === 0 ? "enough" : ""}>
            {g.left == null
              ? "—"
              : g.left === 0
                ? "You have enough"
                : whole(g.left)}
            {!!g.left && <small>aUEC to go</small>}
          </strong>
          <div
            className="goal-bar"
            role="img"
            aria-label={Math.floor(share * 100) + "% saved"}
          >
            <i style={{ width: share * 100 + "%" }} />
          </div>
          <p>
            {plan.balance == null
              ? "Your balance shows once the game is in play."
              : whole(plan.balance) +
                " of " +
                whole(g.price) +
                " · " +
                Math.floor(share * 100) +
                "%"}
          </p>
          {!!g.left && (
            <p>
              {g.hours != null ? (
                <>
                  <b>≈ {lasting(g.hours * 3600000)} of play</b> at your{" "}
                  {whole(plan.hourly!)} aUEC an hour
                </>
              ) : plan.hourly == null ? (
                "The time left shows after an hour of saved play."
              ) : (
                "You spent more than you earned lately, so there is no time to give."
              )}
            </p>
          )}
          <div className="goal-buttons">
            <button onClick={() => edit(true)}>Change goal</button>
            <button
              onClick={() =>
                confirm("Remove this savings goal?") && run({ op: "clear" })
              }
            >
              Remove goal
            </button>
          </div>
        </section>
      )}
      {plan && (!g || editing) && (
        <form
          className="goal-form"
          onSubmit={async (e) => {
            e.preventDefault();
            const f = new FormData(e.currentTarget);
            const price = Number(String(f.get("price")).replace(/[\s,.]/g, ""));
            if (!Number.isSafeInteger(price)) {
              fail("Type the price as a whole number.");
              return;
            }
            if (await run({ op: "set", name: f.get("name"), price }))
              edit(false);
          }}
        >
          <h4>{g ? "Change your goal" : "What are you saving for?"}</h4>
          <Pick
            name="name"
            required
            maxLength={80}
            lists={["ships", "items"]}
            first={() => (ships || []).map(([name]) => ({ name }))}
            aria-label="Ship or item"
            placeholder="Ship or item"
            defaultValue={g?.name}
          />
          <input
            name="price"
            required
            inputMode="numeric"
            aria-label="Price in aUEC"
            placeholder="Price in aUEC"
            defaultValue={g ? whole(g.price) : undefined}
          />
          <div className="goal-buttons">
            <button>Save goal</button>
            {g && (
              <button type="button" onClick={() => edit(false)}>
                Cancel
              </button>
            )}
          </div>
          <p>The game gives no ship prices, so type the one from the shop.</p>
        </form>
      )}
      {plan && (
        <>
          <h4>Rented ships</h4>
          {plan.rentals.map((r) => (
            <div
              className={
                "contract-row rental" +
                (r.left <= 0 ? " over" : r.left < 86400000 ? " soon" : "")
              }
              key={r.at}
            >
              <span>
                {r.ship}
                <small>
                  {r.days} {r.days === 1 ? "day" : "days"} for {whole(r.price)}{" "}
                  aUEC · until{" "}
                  {new Date(r.ends).toLocaleString("en-GB", {
                    weekday: "short",
                    day: "numeric",
                    month: "short",
                    hour: "2-digit",
                    minute: "2-digit",
                  })}
                </small>
              </span>
              <b>{r.left > 0 ? lasting(r.left) : "Ran out"}</b>
              <button
                aria-label={"Take " + r.ship + " off the list"}
                onClick={() =>
                  confirm(
                    "Take this rental off the list? It changes nothing in the game."
                  ) && run({ op: "hide", at: r.at })
                }
              >
                ×
              </button>
            </div>
          ))}
          {!plan.rentals.length && <p>No paid rental is running.</p>}
          <p className="contracts-source">
            Your pace is the last 14 days of play: what came in less what went
            out, without shop purchases such as a ship or a rental. Rentals come
            from the game log, which gives the offer you took but not its
            length. The days are worked out from that offer, and the end counts
            from the moment you paid. Free loans are not listed. Check the
            game's own timer before you rely on it.
          </p>
        </>
      )}
    </>
  );
}

import React from "react";
import { Load } from "./Load";
import { offers } from "./Page";

type Sale = {
  id: number;
  at: number;
  label: string;
  amount: number;
  scu: number;
  place: string;
  paid: boolean;
  raw: boolean;
};
export type Spend = {
  at: number;
  amount: number;
  for: "service" | "refinery" | "other";
  what: string;
  ship: string;
  class: string;
  job: number | null;
  guess: boolean;
};
export type Craft = { class: string; ship: string };
export type Costs = {
  jobs: Job[];
  /** Refinery orders whose run is not known. */
  refining: Batch[];
  /** Contract payouts and cargo sales, with the ship they go to. */
  takes: {
    id: number;
    at: number;
    amount: number;
    group: string;
    label: string;
    ship: Craft | null;
    picked: boolean;
  }[];
  spent: Spend[];
  /** Guns, missiles and components, with the ship each was for. */
  parts: {
    at: number;
    n: number;
    amount: number;
    label: string;
    class: string;
    ship: string;
  }[];
  /** Costs without an answer. A claim is one the log has an insurance claim for. */
  open: {
    at: number;
    amount: number;
    ship: string;
    class: string;
    claim: boolean;
  }[];
  ships: [string, string][];
};
export type Batch = {
  place: string;
  /** Amounts in hundredths of an SCU. */
  goods: { name: string; quality: number | null; amount: number }[];
  due: number;
  whole: boolean;
  picked: boolean;
};
export type Job = {
  id: number;
  work: "Mining" | "Salvage";
  start: number;
  worked: number;
  ready: { at: number; place: string }[];
  sales: Sale[];
  done: number | null;
  stage:
    | "working"
    | "refining"
    | "collect"
    | "stored"
    | "hauling"
    | "selling"
    | "confirm"
    | "done";
  earned: number;
  /** Everything it cost: refinery orders and bought salvage claims. */
  fees: number;
  orders: { at: number; amount: number }[];
  claims: { at: number; amount: number }[];
  wrecks: { at: number; ship: string }[];
  landed: number | null;
  /** Orders as the refinery's screen showed them. */
  batches: Batch[];
  /** What its orders gave and is not sold, in hundredths of an SCU. */
  left: { name: string; amount: number }[];
  /** Taking the refined goods to a buyer, in any ship. */
  haul: {
    ships: string[];
    stops: string[];
    flights: number;
    time: number;
    cost: number;
  } | null;
  /** What was not sold stayed with the player. */
  kept: boolean;
  /** Null while not known. A blank class means no ship. */
  ship: Craft | null;
};
const stages: Record<Job["stage"], string> = {
  working: "In progress",
  refining: "At the refinery",
  collect: "Ready to pick up",
  stored: "In storage",
  hauling: "On the ship",
  selling: "Selling",
  confirm: "All sold?",
  done: "Done",
};
const whole = (n: number) => Math.round(n).toLocaleString("en-US");
const when = (at: number) =>
  new Date(at).toLocaleString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
const span = (ms: number) => {
  const m = Math.floor(ms / 60000);
  return m < 60 ? m + " min" : Math.floor(m / 60) + " h " + (m % 60) + " min";
};
const place = (s: string) => s.replace(/ Refinery OreSales$/, "");
const name = (j: Job) => j.work + " · " + when(j.start);

const scu = (n: number) =>
  (n / 100).toLocaleString("en-US", { maximumFractionDigits: 2 }) + " SCU";
/** What an order gives, and when. */
function Order({ batch }: { batch: Batch }) {
  const due = batch.due <= Date.now();
  return (
    <>
      <div className="contract-row">
        <span>
          Refinery order · {batch.place}
          <small>
            {batch.picked
              ? "picked up"
              : (due ? "ready since " : "ready ") + when(batch.due)}
          </small>
        </span>
        <b>{scu(batch.goods.reduce((n, g) => n + g.amount, 0))}</b>
      </div>
      {batch.goods.map((g) => (
        <div className="contract-row" key={g.name + g.quality + g.amount}>
          <span>
            {g.name}
            {g.quality !== null && <small>quality {g.quality}</small>}
          </span>
          <b>{scu(g.amount)}</b>
        </div>
      ))}
      {!batch.whole && !batch.picked && (
        <p>
          Not every line was read. Scroll through the order at the refinery to
          complete it.
        </p>
      )}
    </>
  );
}
function Card({
  job,
  jobs,
  run,
}: {
  job: Job;
  jobs: Job[];
  run: (body: object) => Promise<boolean>;
}) {
  const goods = new Map<string, { sum: number; scu: number }>();
  for (const s of job.sales.filter((s) => s.amount)) {
    const g = goods.get(s.label) || { sum: 0, scu: 0 };
    goods.set(s.label, { sum: g.sum + s.amount, scu: g.scu + s.scu });
  }
  const haul = job.haul,
    net = job.earned - job.fees - (haul ? haul.cost : 0),
    spent = job.worked + (haul ? haul.time : 0),
    paid = (list: { amount: number }[]) =>
      list.reduce((n, x) => n + x.amount, 0),
    wrecks = new Map<string, number>();
  for (const w of job.wrecks) wrecks.set(w.ship, (wrecks.get(w.ship) || 0) + 1);
  const order = job.orders.length
    ? Math.max(...job.orders.map((o) => o.at))
    : null;
  const others = jobs.filter(
    (j) => j.id !== job.id && j.work === job.work && !j.done
  );
  const sure = job.sales.filter((s) => s.paid).length;
  return (
    <section className={"job " + job.stage} aria-label={name(job)} key={job.id}>
      <header>
        <b>{name(job)}</b>
        <em>
          {job.done && job.kept ? "Done · not all sold" : stages[job.stage]}
        </em>
      </header>
      <strong>
        {job.sales.length || job.fees || haul?.cost
          ? whole(net).replace("-", "−")
          : "—"}
        <small>
          aUEC
          {job.sales.length
            ? job.fees || haul?.cost
              ? " after costs"
              : ""
            : " · nothing sold yet"}
        </small>
      </strong>
      {job.worked > 0 && (
        <p>
          {span(job.worked)} in {job.work.toLowerCase()} mode
          {!!haul?.time && <> + {span(haul.time)} hauling</>}
          {job.sales.length > 0 && job.worked >= 300000 && (
            <>
              {" "}
              · {whole((net * 3600000) / spent)} per hour
              {haul?.time ? " with the haul" : " of it"}
            </>
          )}
        </p>
      )}
      {!!job.claims.length && (
        <div className="contract-row">
          <span>
            {job.claims.length === 1
              ? "Salvage claim"
              : "Salvage claims · " + job.claims.length}
          </span>
          <b>−{whole(paid(job.claims))}</b>
        </div>
      )}
      {!!job.wrecks.length && (
        <div className="contract-row">
          <span>
            {job.wrecks.length === 1
              ? "Wreck broken up"
              : job.wrecks.length + " wrecks broken up"}
            <small>
              {[...wrecks]
                .map(([ship, n]) => ship + (n > 1 ? " × " + n : ""))
                .join(", ")}
            </small>
          </span>
        </div>
      )}
      {job.landed && (
        <div className="contract-row">
          <span>
            Landed with the load
            <small>{when(job.landed)}</small>
          </span>
        </div>
      )}
      {job.batches.map((b) => (
        <Order key={b.due} batch={b} />
      ))}
      {job.stage === "refining" && order && !job.batches.length && (
        <div className="contract-row">
          <span>
            Refinery order running
            <small>paid {when(order)}</small>
          </span>
        </div>
      )}
      {job.ready.map((n) => (
        <div className="contract-row job-order" key={n.place}>
          <span>
            Refinery order finished · {n.place}
            <small>reported {when(n.at)}</small>
          </span>
        </div>
      ))}
      {haul && (
        <div className="contract-row">
          <span>
            Hauled in {haul.ships.join(", ")}
            <small>
              {haul.flights} {haul.flights === 1 ? "flight" : "flights"}
              {haul.stops.length > 1 && " · " + haul.stops.join(" → ")}
            </small>
          </span>
          {haul.cost > 0 && <b>−{whole(haul.cost)}</b>}
        </div>
      )}
      {job.sales
        .filter((s) => s.raw && !s.amount)
        .map((s) => (
          <div className="contract-row job-order" key={s.id}>
            <span>
              Raw ore sold
              <small>
                {when(s.at)} · {place(s.place)} · amount not seen
              </small>
            </span>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const amount = Number(
                  new FormData(e.currentTarget).get("amount")
                );
                run({ op: "amount", sale: s.id, amount: Math.round(amount) });
              }}
            >
              <input
                name="amount"
                type="number"
                required
                min="0"
                max="1000000000"
                placeholder="aUEC, 0 removes"
                aria-label="What the raw ore paid in aUEC"
              />
              <button>Save</button>
            </form>
          </div>
        ))}
      {!!job.orders.length && (
        <div className="contract-row">
          <span>Refinery fees</span>
          <b>−{whole(paid(job.orders))}</b>
        </div>
      )}
      {[...goods]
        .sort((a, b) => b[1].sum - a[1].sum)
        .map(([label, g]) => (
          <div className="contract-row" key={label}>
            <span>{label}</span>
            <b>+{whole(g.sum)}</b>
          </div>
        ))}
      {!job.done && job.earned > 0 && !!job.left.length && (
        <div className="contract-row">
          <span>
            Not sold yet
            <small>{job.left.map((g) => g.name).join(", ")}</small>
          </span>
          <b>{scu(job.left.reduce((n, g) => n + g.amount, 0))}</b>
        </div>
      )}
      {!!job.sales.length && (
        <details>
          <summary>
            {job.sales.length} {job.sales.length === 1 ? "sale" : "sales"} ·{" "}
            {sure === job.sales.length
              ? "all seen in your balance"
              : sure
                ? sure + " seen in your balance"
                : "from the game log"}
          </summary>
          {job.sales.map((s) => (
            <div className="contract-row job-sale" key={s.id}>
              <span>
                {s.label} · +{whole(s.amount)}
                <small>
                  {when(s.at)} · {place(s.place)}
                  {s.paid ? " · seen in your balance" : ""}
                </small>
              </span>
              <select
                aria-label={"Run for " + s.label + " " + whole(s.amount)}
                value={job.id}
                onChange={(e) =>
                  run({
                    op: "move",
                    sale: s.id,
                    job: e.target.value === "new" ? null : +e.target.value,
                  })
                }
              >
                <option value={job.id}>This run</option>
                {others.map((j) => (
                  <option key={j.id} value={j.id}>
                    {name(j)}
                  </option>
                ))}
                <option value="new">A run of its own</option>
              </select>
            </div>
          ))}
        </details>
      )}
      {job.stage === "confirm" && (
        <p>Nothing sold for a while. If everything is sold, close this run.</p>
      )}
      <footer>
        {job.done ? (
          <button onClick={() => run({ op: "reopen", job: job.id })}>
            Open again
          </button>
        ) : (
          <button
            className={job.stage === "confirm" ? "primary" : ""}
            title="Goods still at the refinery, in storage or on a ship stay there"
            onClick={() =>
              run({ op: "done", job: job.id, kept: !!job.left.length })
            }
          >
            Close run
          </button>
        )}
        <button
          onClick={() =>
            confirm(
              "Permanently delete this run and its " +
                job.sales.length +
                " sales from the report?"
            ) && run({ op: "delete", job: job.id })
          }
        >
          Delete
        </button>
      </footer>
    </section>
  );
}
type Pick = { id: string; what: string[] };
const INSURANCE = "Insurance";
/** What a ship can cost, as saved and as the button says it, in the order of
 * the game's own terminal. */
const SERVICES = [
  ["Repair", "Repair"],
  ["Rearm", "Rearm"],
  ["Quantum refuel", "Quantum"],
  ["Hydrogen refuel", "Hydrogen"],
  [INSURANCE, INSURANCE],
];
/** One more or one less. A claim is paid on its own. */
function toggle(what: string[], w: string) {
  if (what.includes(w)) return what.filter((x) => x !== w);
  return w === INSURANCE ? [w] : [...what.filter((x) => x !== INSURANCE), w];
}
/** Costs the log does not explain, each with the ship flown at that moment. */
export function Asked({
  data,
  tag,
}: {
  data: Costs;
  tag: (body: object) => void;
}) {
  const jobs = data.jobs.filter((j) => !j.done);
  // The ship and services picked for each cost. The ship starts as the one
  // flown at that moment.
  const [picks, setPicks] = React.useState<Record<number, Pick>>({});
  if (!data.open.length) return null;
  return (
    <section className="job collect" aria-label="Unexplained costs">
      <header>
        <b>What was this?</b>
        <em>{data.open.length}</em>
      </header>
      {data.open.map((c) => {
        const pick = picks[c.at] || {
          id: c.class,
          what: c.claim ? [INSURANCE] : [],
        };
        const setPick = (next: Pick) =>
          setPicks((all) => ({ ...all, [c.at]: next }));
        return (
          <div className="contract-row job-sale" key={c.at}>
            <span>
              −{whole(c.amount)}
              <small>
                {when(c.at)}
                {c.claim && " · insurance claim in the log"}
              </small>
            </span>
            <select
              aria-label={"What " + whole(c.amount) + " was for"}
              value={pick.id && "service:" + pick.id}
              onChange={(e) => {
                const [kind, id] = e.target.value.split(":");
                if (kind === "service") {
                  setPick({ ...pick, id });
                  return;
                }
                tag({
                  at: c.at,
                  for: kind,
                  ...(kind === "refinery" && id ? { job: +id } : {}),
                });
              }}
            >
              <option value="" disabled>
                {c.claim ? "Which ship?" : "Choose"}
              </option>
              <optgroup label="Ship cost">
                {data.ships.map(([ship, id]) => (
                  <option key={id} value={"service:" + id}>
                    {ship}
                  </option>
                ))}
              </optgroup>
              <optgroup label="Refinery fee">
                {jobs.map((j) => (
                  <option key={j.id} value={"refinery:" + j.id}>
                    for {name(j)}
                  </option>
                ))}
                <option value="refinery">I will pick the run later</option>
              </optgroup>
              <option value="other">Something else</option>
            </select>
            {pick.id && (
              <div className="job-parts">
                {SERVICES.map(([w, text]) => (
                  <button
                    key={w}
                    aria-pressed={pick.what.includes(w)}
                    onClick={() =>
                      setPick({ ...pick, what: toggle(pick.what, w) })
                    }
                  >
                    {text}
                  </button>
                ))}
                <button
                  disabled={!pick.what.length}
                  onClick={() => {
                    tag({
                      at: c.at,
                      for: "service",
                      class: pick.id,
                      what: pick.what,
                    });
                    setPicks(({ [c.at]: _, ...rest }) => rest);
                  }}
                >
                  Save
                </button>
              </div>
            )}
          </div>
        );
      })}
    </section>
  );
}
/** What each ship earned, less its fuel, repairs, rearms and insurance. */
export function Ships({
  data,
  tag,
  assign,
}: {
  data: Costs;
  tag: (body: object) => void;
  assign: (body: object) => void;
}) {
  type Row = {
    key: string;
    at: number;
    amount: number;
    label: string;
    group: string;
    why: string;
    pick: object;
    ship: Craft | null;
  };
  const income: Row[] = [
    ...data.jobs
      .filter((j) => j.earned > 0)
      .map((j) => ({
        key: "j" + j.id,
        at: j.start,
        amount: j.earned - j.fees,
        label: name(j),
        group: j.work,
        why: j.fees ? "after refinery fees" : "job",
        pick: { job: j.id },
        ship: j.ship,
      })),
    ...data.takes.map((t) => ({
      key: "t" + t.id,
      at: t.at,
      amount: t.amount,
      label: t.label || t.group,
      group: t.group,
      why:
        when(t.at) + (t.picked ? " · set by you" : " · the ship you flew last"),
      pick: { take: t.id },
      ship: t.ship,
    })),
  ].sort((a, b) => b.at - a.at);
  const ships = new Map<
    string,
    { ship: string; income: Row[]; costs: Spend[] }
  >();
  const at = (id: string, ship: string) => {
    if (!ships.has(id)) ships.set(id, { ship, income: [], costs: [] });
    return ships.get(id)!;
  };
  for (const r of income)
    if (r.ship?.class) at(r.ship.class, r.ship.ship).income.push(r);
  for (const s of data.spent)
    if (s.for === "service") at(s.class, s.ship).costs.unshift(s);
  for (const p of data.parts)
    if (p.class)
      at(p.class, p.ship).costs.unshift({
        at: p.at,
        amount: p.amount,
        for: "service",
        what: "Weapons and parts",
        ship: p.ship,
        class: p.class,
        job: null,
        guess: false,
      });
  const lost = income.filter((r) => !r.ship),
    none = income.filter((r) => r.ship && !r.ship.class);
  const sum = (list: { amount: number }[]) =>
    list.reduce((n, s) => n + s.amount, 0);
  const signed = (n: number) => (n < 0 ? "−" : "+") + whole(Math.abs(n));
  const list = [...ships].map(([id, s]) => ({
    ...s,
    id,
    earned: sum(s.income),
    cost: sum(s.costs),
  }));
  const top = Math.max(1, ...list.flatMap((s) => [s.earned, s.cost]));
  const known = new Map(data.ships.map(([ship, id]) => [id, ship]));
  for (const s of list) if (!known.has(s.id)) known.set(s.id, s.ship);
  const row = (r: Row) => (
    <div className="contract-row job-sale" key={r.key}>
      <span>
        {r.label} · {signed(r.amount)}
        <small>{r.why}</small>
      </span>
      <select
        aria-label={"Ship for " + r.label + " " + whole(r.amount)}
        value={r.ship ? r.ship.class : "?"}
        onChange={(e) =>
          assign({ op: "ship", ...r.pick, class: e.target.value })
        }
      >
        {!r.ship && (
          <option value="?" disabled>
            Which ship?
          </option>
        )}
        {[...known].map(([id, ship]) => (
          <option key={id} value={id}>
            {ship}
          </option>
        ))}
        <option value="">No ship</option>
      </select>
    </div>
  );
  return (
    <>
      {!list.length && !lost.length && (
        <p>No ship has earned or cost anything yet.</p>
      )}
      {!!lost.length && (
        <section className="job collect" aria-label="Income without a ship">
          <header>
            <b>Which ship earned this?</b>
            <em>{lost.length}</em>
          </header>
          {lost.map(row)}
        </section>
      )}
      {list
        .sort((a, b) => b.earned - b.cost - (a.earned - a.cost))
        .map((s) => {
          const groups = new Map<string, Row[]>();
          for (const r of s.income)
            groups.set(r.group, [...(groups.get(r.group) || []), r]);
          // The same mix of services counts together, the dearest first.
          const kinds = new Map<string, Spend[]>();
          for (const c of s.costs) {
            const what = c.what.split(", ").sort().join(", ");
            kinds.set(what, [...(kinds.get(what) || []), c]);
          }
          return (
            <section
              className={"job " + (s.earned > s.cost ? "done" : "confirm")}
              key={s.id}
              aria-label={s.ship}
            >
              <header>
                <b>{s.ship}</b>
                <em>
                  {!s.income.length
                    ? "No income yet"
                    : s.earned > s.cost
                      ? "Pays its way"
                      : "Costs more than it earns"}
                </em>
              </header>
              <strong>
                {signed(s.earned - s.cost)}
                <small>aUEC after ship costs</small>
              </strong>
              {[...groups].map(([group, rows]) => (
                <div className="earn-bar in" key={group}>
                  <span>
                    {group}
                    <small>× {rows.length}</small>
                  </span>
                  <b>{signed(sum(rows))}</b>
                  <i>
                    <u style={{ width: (100 * sum(rows)) / top + "%" }} />
                  </i>
                </div>
              ))}
              {[...kinds]
                .sort((a, b) => sum(b[1]) - sum(a[1]))
                .map(([what, costs]) => (
                  <div className="earn-bar out" key={what}>
                    <span>
                      {what}
                      <small>× {costs.length}</small>
                    </span>
                    <b>−{whole(sum(costs))}</b>
                    <i>
                      <u style={{ width: (100 * sum(costs)) / top + "%" }} />
                    </i>
                  </div>
                ))}
              {!!s.income.length && (
                <details>
                  <summary>What it earned · {s.income.length}</summary>
                  {s.income.map(row)}
                </details>
              )}
              {!!s.costs.length && (
                <details>
                  <summary>
                    What it cost · {s.costs.length} · {whole(s.cost)} aUEC
                  </summary>
                  {s.costs.map((c) => (
                    <div className="contract-row job-sale" key={c.at}>
                      <span>
                        {c.what} · −{whole(c.amount)}
                        <small>
                          {when(c.at)} ·{" "}
                          {!c.guess
                            ? "set by you"
                            : c.what === INSURANCE
                              ? "claim in the log"
                              : "worked out from the ship"}
                        </small>
                      </span>
                      <button
                        aria-label={"Not this ship: " + whole(c.amount)}
                        onClick={() => tag({ at: c.at })}
                      >
                        Undo
                      </button>
                    </div>
                  ))}
                </details>
              )}
            </section>
          );
        })}
      {!!none.length && (
        <details className="jobs-done">
          <summary>
            Earned without a ship · {none.length} · {whole(sum(none))} aUEC
          </summary>
          {none.map(row)}
        </details>
      )}
      <p className="contracts-source">
        The game names no ship for any payment, so this is worked out. Mining
        and salvage count for the ship that did the work. Contracts and cargo
        count for the ship you flew last before the money came. Change the ship
        if that is wrong. Gear you sold, purchases and income nobody explained
        are left out. Everything goes back one year at most.
      </p>
      <p className="contracts-source">
        The game does not report a refuel, repair or rearm, or its price.
        Dogleg works it out: your balance drops, nothing in the log explains
        it, and the landed ship you fly has more fuel, hull or decoys than
        before. If two costs fit, or none of that was seen, it asks you. Missile
        and gun ammunition is not reported.
      </p>
      <p className="contracts-source">
        An insurance claim is in the log, but without its price or the ship's
        name. The price is the drop of your balance beside it. The ship is the
        one you board next, and Dogleg remembers it for its next claim. Undo a
        cost to change what it was or its ship.
      </p>
    </>
  );
}
/** Mining and salvage runs, from the work to the last sale. */
export function Jobs({
  jobs,
  refining,
  run,
  refresh,
}: {
  jobs: Job[];
  /** Orders whose run is not known. */
  refining: Batch[];
  run: (body: object) => Promise<boolean>;
  refresh: () => void;
}) {
  const open = jobs.filter((j) => !j.done),
    done = jobs.filter((j) => j.done);
  const cards = (list: Job[]) =>
    list.map((j) => <Card key={j.id} job={j} jobs={jobs} run={run} />);
  return (
    <>
      {offers("load") && (
        <div className="jobs-board">
          <Load changed={refresh} />
        </div>
      )}
      <h4>Runs · what each one earned</h4>
      {open.length ? (
        cards(open)
      ) : (
        <p>
          No open run. One starts by itself after a minute of mining or salvage,
          a finished refinery order, or a sale of ore or salvage.
        </p>
      )}
      {!offers("load") && !!refining.length && (
        <section className="job" aria-label="Refinery orders without a run">
          <header>
            <b>At the refinery</b>
            <em>No run known</em>
          </header>
          {refining.map((b) => (
            <Order key={b.due} batch={b} />
          ))}
          <p>Say which run its refinery fee was for, and it moves there.</p>
        </section>
      )}
      {!!done.length && (
        <details className="jobs-done">
          <summary>
            Closed runs · {done.length} ·{" "}
            {whole(done.reduce((n, j) => n + j.earned - j.fees, 0))} aUEC
          </summary>
          {cards(done)}
        </details>
      )}
      <details className="jobs-done">
        <summary>How this works</summary>
        <p className="contracts-source">
          Runs, claims, wrecks, fees and sales are found by themselves. The game
          does not say when you pick up an order, store it or load it, so those
          steps are yours to press. A missed step is made up for when the goods
          are sold. A run closes by itself once all its orders gave is sold.
        </p>
        <p className="contracts-source">
          Dogleg reads an order's goods, yield and time off the refinery's
          screen while you look at it. Raw ore sold to a refinery is logged
          without the amount, so that comes from your balance. No sale names its
          order, so Dogleg picks the run by what its orders gave, or else by
          timing. Move a sale if that is wrong. The haul is the flight from the
          refinery to the sale in whatever ship made it, with that ship's fuel
          and repairs.
        </p>
      </details>
    </>
  );
}

import React, { useEffect, useMemo, useRef, useState } from "react";
import { useKept } from "./Page";
import {
  Desk,
  Filter,
  Search,
  Table,
  matches,
  tally,
  useStore,
  type Tab,
} from "./Desk";

type Need = { name: string; n: number };
type Gift = {
  name: string;
  n: number;
  ship?: boolean;
  oneOf?: Gift[][];
};
type Contract = {
  id: string;
  title: string;
  org: string;
  wikelo?: boolean;
  event?: boolean;
  /** The lowest rank it is offered at, by name. */
  rank?: string;
  wants: Need[];
  where: { near?: boolean; spots: string[]; systems: string[] };
  /** Where it is offered, and what has to be done once before. */
  from: Pickup;
  first?: string;
  paid: boolean;
  /** The least and the most it pays, worked out from the game files. */
  pay?: [number, number];
  gives?: Gift[];
  rep?: { who: string; n: number }[];
  /** The number of the list of blueprints it can give. */
  prints?: number;
  /** How often it gives one, in percent. Always when not given. */
  chance?: number;
  /** Added by the shared script. */
  ship: boolean;
  reward: string;
  plain: string;
};
type Lot = {
  name: string;
  n: number;
  scu: boolean;
  place: string | null;
  ship?: string;
  at: number;
};
type Use = { lot: Lot; n: number };
type Line = {
  name: string;
  any: string[] | null;
  need: number;
  scu: boolean;
  have: number;
  short: number;
  ok: boolean;
  vehicle: boolean;
  uses: Use[];
  /** What the player can hand in instead. */
  instead?: string;
};
type Plan = { rows: Line[]; part: number; ok: boolean };
type State = "ready" | "spread" | "part" | "none";
type Judged = {
  state: State;
  at: string;
  times: number;
  plan: Plan;
  there: boolean;
};
type Paid = { at: number; paid: number };
type Store = {
  mark: string;
  control: boolean;
  stock: Lot[];
  goals: string[];
  paid: Record<string, Paid>;
  prints: Record<string, Gives>;
  /** What Wikelo wants that can be crafted: whether the player can. */
  crafts: Record<string, boolean>;
  /** Reputation by company, and when the player set it, if they did. */
  ranks: Record<string, { points: number; set: number | null }>;
  /** Missions that pay in scrip and are not offered at the player's rank. */
  closed: Record<string, { past: boolean; needs: string }>;
  /** First missions that are done. */
  opened: string[];
};
/** One company's scale of ranks, and where the player is on it. */
type Ladder = {
  who: string;
  steps: [string, number][];
  points: number;
  /** Whether the log has anything on it or the player set it. */
  known: boolean;
  /** When the player set it, if they did. */
  set: number | null;
  /** Missions that go by it, and those the player gets. */
  all: number;
  open: number;
  pages: string[] | null;
};
type Board = { mark: string; control: boolean; ladders: Ladder[] };
type Pickup = { areas?: string[]; systems: string[]; board?: string; wide?: boolean };
type First = { title: string; from: Pickup };
type Gives = Parameters<Window["DoglegBlueprints"]["mission"]>[1];
/** A way to get something: a trade, crafting, a trip or a shop. */
type Way = {
  id: string;
  how: string;
  name: string;
  where?: string;
  tip?: string;
  from?: string;
  jobs?: Job[];
};
type Job = {
  id: string;
  title: string;
  org: string;
  n: number;
  systems: string[];
  rank?: string;
  pay?: number;
};
type Trip = { key: string; way: Way; items: string[]; goals: Contract[] };
type HandinTable = {
  version: string;
  contracts: object[];
  sources: { items: Record<string, object[]>; trips: Way[] };
  firsts: Record<string, First>;
};
type Row = {
  contract: Contract;
  judged: Judged;
  gives: Gives;
  /** How many of its blueprints the player does not have. */
  lacks: number;
};

declare global {
  interface Window {
    /** public/handins.js, shared with the iPad. */
    DoglegHandins: {
      prepare: (table: HandinTable) => Contract[];
      judge: (contract: Contract, stock: Lot[]) => Judged;
      total: (goals: Contract[], stock: Lot[]) => (Line & { by: Contract[] })[];
      rivals: (
        contract: Contract,
        name: string,
        others: Contract[]
      ) => Contract[];
      say: (need: Need) => string;
      given: (gift: Gift) => string;
      where: (contract: Contract) => string;
      kept: (use: Use) => string;
      paid: (contract: Contract, list: Record<string, Paid>) => Paid | null;
      worth: (plan: Plan, prices: unknown) => number | null;
      counted: (stock: Lot[]) => number;
      missing: (plan: Plan, most?: number) => string;
      amount: (n: number, scu: boolean) => string;
      prints: (
        contract: Contract,
        state: Store
      ) => Pick<Row, "gives" | "lacks">;
      pay: (contract: Contract) => string;
      ways: (name: string, table: HandinTable, state: Store) => Way[];
      job: (job: Job) => string;
      lacks: (plan: Plan, contract: Contract) => (Line & { by: Contract[] })[];
      trips: (
        lines: (Line & { by: Contract[] })[],
        table: HandinTable,
        state: Store
      ) => Trip[];
      rep: (contract: Contract, who?: string) => number;
      offered: (contract: Contract, state: Store) => "yes" | "past" | "above";
      needs: (contract: Contract) => string;
      gap: (contract: Contract, state: Store) => string;
      owed: (contract: Contract, state: Store) => string;
      standing: (ladder: Ladder) => { name: string; least: number };
      companies: (ladders: Ladder[], search: string) => Ladder[];
      pages: (ladder: Ladder) => string;
      pickup: (from: Pickup) => string;
      known: (from: Pickup) => boolean;
      near: (contract: Contract, system: string) => boolean;
      before: (
        contract: Contract,
        table: HandinTable,
        state: Store
      ) => First | null;
      open: (jobs: Job[] | undefined, state: Store) => Job[];
      basis: (ladder: Ladder) => string;
      easiest: (a: Row, b: Row) => number;
      states: Record<State, string>;
    };
  }
}

/** Something the server has that does not change while the page is open. */
function useOnce<T>(path: string) {
  const [value, set] = useState<T | null>(null);
  useEffect(() => {
    let gone = false,
      timer = 0;
    async function load() {
      try {
        const r = await fetch(path);
        if (!r.ok) throw Error();
        const got = await r.json();
        if (!gone) set(got);
      } catch {
        if (!gone) timer = window.setTimeout(load, 3000);
      }
    }
    load();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [path]);
  return value;
}
const auec = (n: number) => n.toLocaleString("en-US") + " aUEC";
const full = (r: Row) =>
  r.judged.state === "ready" || r.judged.state === "spread";

const missions: Record<string, [string, (r: Row) => boolean]> = {
  ready: ["Ready now", (r) => !r.contract.event && r.judged.state === "ready"],
  spread: [
    "At several stations",
    (r) => !r.contract.event && r.judged.state === "spread",
  ],
  part: ["Some missing", (r) => !r.contract.event && r.judged.state === "part"],
  event: ["Event missions", (r) => !!r.contract.event],
  all: ["All missions", (r) => !r.contract.event],
};

/** Missions that take goods the player has already, and Wikelo's trades. */
export function Handins({ mock, back }: { mock: boolean; back: () => void }) {
  const hand = window.DoglegHandins,
    { state, failed, send, again } = useStore<Store>("/api/handins"),
    table = useOnce<HandinTable>("/api/handins/table"),
    prices = useOnce<unknown>("/api/prices"),
    [tab, turn] = useKept<string>("handins", "easy", [
      "easy",
      "wikelo",
      "goals",
      "ranks",
    ]),
    [view, look] = useState("ready"),
    [trades, trade] = useState(""),
    [org, employ] = useState(""),
    [system, go] = useState(""),
    [source, stand] = useState(""),
    [lacking, lack] = useState(false),
    [other, widen] = useState(false),
    [faction, meet] = useState(""),
    [search, find] = useState(""),
    [picked, pick] = useState(""),
    [problem, warn] = useState("");
  const contracts = useMemo(
      () => (table ? hand.prepare(table) : null),
      [table]
    ),
    rows = useMemo(
      () =>
        contracts &&
        state &&
        contracts
          .map((contract): Row => ({
            contract,
            judged: hand.judge(contract, state.stock),
            ...hand.prints(contract, state),
          }))
          .sort(hand.easiest),
      [contracts, state?.mark]
    );
  const every = rows?.filter((r) => !r.contract.wikelo) || [],
    mine = (r: Row) => !!state && hand.offered(r.contract, state) === "yes",
    easy = every.filter((r) => other !== mine(r)),
    wikelo = rows?.filter((r) => r.contract.wikelo) || [],
    isGoal = (r: Row) => !!state?.goals.includes(r.contract.id),
    goals = wikelo.filter(isGoal);
  const tabs: Tab[] = [
    {
      id: "easy",
      name: "Easy missions",
      count: rows
        ? every.filter((r) => mine(r) && missions.ready[1](r)).length
        : undefined,
    },
    {
      id: "wikelo",
      name: "Wikelo",
      count: rows ? wikelo.length : undefined,
    },
    { id: "goals", name: "Goals together", count: goals.length || undefined },
    { id: "ranks", name: "My ranks" },
  ];
  function open(id: string) {
    turn(id);
    for (const clear of [find, pick, warn]) clear("");
  }
  const shell = { title: "Hand-ins", mock, back, tabs, tab, open };
  if (!state || !rows || !table)
    return (
      <Desk {...shell}>
        <p className="desk-empty" role="status">
          {failed ? "The list did not load. Trying again." : "Loading"}
        </p>
      </Desk>
    );
  const read = hand.counted(state.stock),
    when = read
      ? " Storage read " + window.DoglegInventory.when(read) + "."
      : " Nothing is counted yet. Open Items, then Scan, at a storage terminal.",
    one = rows.find((r) => r.contract.id === picked),
    side = one && (
      <Detail
        key={picked}
        row={one}
        goals={goals.map((r) => r.contract)}
        table={table}
        state={state}
        prices={prices}
        problem={problem}
        aim={async (on) =>
          warn(
            (await send({ goal: one.contract.id, on }))
              ? ""
              : "Not saved. Check the connection."
          )
        }
      />
    );
  if (tab === "goals")
    return <Goals shell={shell} goals={goals} state={state} table={table} />;
  if (tab === "ranks") return <Ranks shell={shell} changed={again} />;
  const finder = (
    <Search
      key={tab}
      label="Search hand-ins"
      hint="Mission, item or reward"
      value={search}
      set={find}
    />
  );
  if (tab === "wikelo") {
    const views: Record<string, [string, (r: Row) => boolean]> = {
      "": ["Every trade", () => true],
      goals: ["My goals", isGoal],
      ready: ["Ready now", (r) => full(r) && mine(r)],
      begun: ["Started", (r) => r.judged.plan.part > 0 && !full(r)],
      ships: ["Ships", (r) => r.contract.ship],
      gear: ["Gear and the rest", (r) => !r.contract.ship],
    };
    const found = wikelo.filter((r) => matches(r.contract.plain, search));
    return (
      <Desk
        {...shell}
        rail={
          <>
            {finder}
            <div className="desk-filter" role="group" aria-label="Show">
              <h3>Show</h3>
              {Object.entries(views).map(([id, [name, test]]) => (
                <button
                  key={id}
                  aria-pressed={trades === id}
                  onClick={() => trade(id)}
                >
                  <span>{name}</span>
                  <i>{found.filter(test).length}</i>
                </button>
              ))}
            </div>
          </>
        }
        side={side}
      >
        <p role="status">
          Each trade is counted on its own, so the same goods can count for
          several. Goals together shows what your goals need in all.{when}
        </p>
        <Table
          label="Wikelo trades"
          rows={found.filter(views[trades][1])}
          id={(r) => r.contract.id}
          picked={picked}
          pick={(id) => {
            pick(id);
            warn("");
          }}
          first={["Progress", true]}
          empty="No trade fits."
          columns={[
            {
              name: "Reward",
              wide: true,
              by: (r) => r.contract.reward,
              cell: (r) => (
                <>
                  {isGoal(r) && <span className="mint">★ </span>}
                  {r.contract.reward}
                  <small>
                    {r.contract.title}
                    {hand.needs(r.contract) && (
                      <span className={mine(r) ? "" : "amber"}>
                        {" · needs " + hand.needs(r.contract)}
                      </span>
                    )}
                  </small>
                </>
              ),
            },
            {
              name: "Progress",
              number: true,
              by: (r) => r.judged.plan.part,
              cell: (r) => <Bar part={r.judged.plan.part} />,
            },
            {
              name: "Still missing",
              cell: (r) =>
                r.judged.plan.ok && mine(r) ? (
                  <span className="mint">
                    {r.judged.state === "ready"
                      ? "Ready" +
                        (r.judged.times > 1
                          ? ", " + r.judged.times + " times"
                          : "")
                      : "Ready, at several stations"}
                  </span>
                ) : (
                  [
                    r.judged.plan.ok ? "" : hand.missing(r.judged.plan, 3),
                    hand.owed(r.contract, state),
                  ]
                    .filter(Boolean)
                    .join(", ")
                ),
            },
          ]}
        />
      </Desk>
    );
  }
  const fits = (r: Row, but = "") =>
    (but === "view" || missions[view][1](r)) &&
    (but === "org" || !org || r.contract.org === org) &&
    (but === "system" ||
      !system ||
      r.contract.where.systems.includes(system)) &&
    (but === "from" || hand.near(r.contract, source)) &&
    (but === "prints" || !lacking || r.lacks > 0) &&
    (but === "rep" ||
      !faction ||
      r.contract.rep?.some((x) => x.who === faction)) &&
    matches(r.contract.plain, search);
  const short =
    view === "ready"
      ? easy.filter((r) => fits(r, "view") && missions.part[1](r)).length
      : 0;
  const systems = easy
    .filter((r) => fits(r, "system"))
    .flatMap((r) => r.contract.where.systems);
  return (
    <Desk
      {...shell}
      rail={
        <>
          {finder}
          <div className="desk-filter" role="group" aria-label="Show">
            <h3>Show</h3>
            {Object.entries(missions).map(([id, [name, test]]) => (
              <button
                key={id}
                aria-pressed={view === id}
                onClick={() => look(id)}
              >
                <span>{name}</span>
                <i>{easy.filter((r) => fits(r, "view") && test(r)).length}</i>
              </button>
            ))}
          </div>
          <div className="desk-filter" role="group" aria-label="My rank">
            <h3>My rank</h3>
            {[false, true].map((to) => (
              <button
                key={String(to)}
                aria-pressed={other === to}
                onClick={() => widen(to)}
              >
                <span>{to ? "Not offered to me" : "Offered at my rank"}</span>
                <i>{every.filter((r) => to !== mine(r) && fits(r)).length}</i>
              </button>
            ))}
          </div>
          <div className="desk-filter" role="group" aria-label="Blueprints">
            <h3>Blueprints</h3>
            <button aria-pressed={lacking} onClick={() => lack(!lacking)}>
              <span>Can give one I miss</span>
              <i>
                {easy.filter((r) => fits(r, "prints") && r.lacks > 0).length}
              </i>
            </button>
          </div>
          <Filter
            name="Reputation with"
            all="Anyone"
            value={faction}
            set={meet}
            options={tally(
              easy
                .filter((r) => fits(r, "rep"))
                .flatMap((r) => r.contract.rep?.map((x) => x.who) || []),
              (who) => who
            )}
            total={easy.filter((r) => fits(r, "rep")).length}
          />
          <Filter
            name="Employer"
            all="Every employer"
            value={org}
            set={employ}
            options={tally(
              easy.filter((r) => fits(r, "org")),
              (r) => r.contract.org
            )}
          />
          <Filter
            name="Pick up in"
            all="Any system"
            value={source}
            set={stand}
            options={["Nyx", "Pyro", "Stanton"].map((s) => ({
              id: s,
              name: s,
              n: easy.filter((r) => fits(r, "from") && hand.near(r.contract, s))
                .length,
            }))}
            total={easy.filter((r) => fits(r, "from")).length}
          />
          <Filter
            name="Deliver in"
            all="Any system"
            value={system}
            set={go}
            options={tally(systems, (s) => s)}
            total={easy.filter((r) => fits(r, "system")).length}
          />
        </>
      }
      side={side}
    >
      <p role="status">
        {view === "event"
          ? "These are offered only while their event runs."
          : other
            ? "Your ranks do not get these. Correct them under My ranks."
            : "Accept it, load what you own, deliver it. The mobiGlas shows which are offered now."}
        {when}
      </p>
      {short > 0 && (
        <p>
          <button className="desk-link" onClick={() => look("part")}>
            {short} more {short === 1 ? "has" : "have"} some missing
          </button>
        </p>
      )}
      <Table
        label="Missions"
        rows={easy.filter((r) => fits(r))}
        id={(r) => r.contract.id}
        picked={picked}
        pick={pick}
        first={["", false]}
        empty="No mission fits these filters."
        columns={[
          {
            name: "Mission",
            wide: true,
            by: (r) => r.contract.title,
            cell: (r) => (
              <>
                {r.contract.title}
                <small>
                  {r.contract.org}
                  {hand.needs(r.contract) && " · " + hand.needs(r.contract)}
                </small>
              </>
            ),
          },
          {
            name: "Hand in",
            wide: true,
            by: (r) => hand.where(r.contract),
            cell: (r) => (
              <>
                {r.contract.wants.map(hand.say).join(" and ")}
                <small>Deliver to: {hand.where(r.contract)}</small>
              </>
            ),
          },
          {
            name: "Pick up",
            wide: true,
            by: (r) => hand.pickup(r.contract.from),
            cell: (r) => {
              const first = hand.before(r.contract, table, state);
              return (
                <>
                  {hand.pickup(r.contract.from)}
                  {first && (
                    <small className="amber">First: {first.title}</small>
                  )}
                </>
              );
            },
          },
          {
            name: "Your goods",
            by: (r) => r.judged.plan.part,
            cell: (r) => <Status judged={r.judged} />,
          },
          {
            name: "Pay",
            number: true,
            by: (r) => r.contract.pay?.[1] || 0,
            cell: (r) => r.contract.pay?.[1].toLocaleString("en-US") || "",
          },
          {
            name: "To find",
            number: true,
            by: (r) => r.lacks,
            cell: (r) =>
              r.gives ? (
                <span className={r.lacks ? "amber" : "desk-dim"}>
                  {r.lacks} of {r.gives.items.length + r.gives.more}
                </span>
              ) : (
                ""
              ),
          },
          {
            name: "Rep",
            number: true,
            by: (r) => hand.rep(r.contract, faction),
            cell: (r) => (
              <>
                {hand.rep(r.contract, faction) || (
                  <small className="desk-dim">unknown</small>
                )}
              </>
            ),
          },
        ]}
      />
    </Desk>
  );
}

/** The player's rank with each company: worked out, and theirs to correct. */
function Ranks({
  shell,
  changed,
}: {
  shell: Omit<React.ComponentProps<typeof Desk>, "children">;
  changed: () => void;
}) {
  const hand = window.DoglegHandins,
    { state, failed, send } = useStore<Board>("/api/ranks"),
    [search, find] = useState(""),
    [page, only] = useState(""),
    [problem, warn] = useState("");
  if (!state)
    return (
      <Desk {...shell}>
        <p className="desk-empty" role="status">
          {failed ? "The list did not load. Trying again." : "Loading"}
        </p>
      </Desk>
    );
  const found = hand.companies(state.ladders, search),
    kinds: Record<string, [string, (l: Ladder) => boolean]> = {
      "": ["Everyone", () => true],
      known: ["Started", (l) => l.known],
      fresh: ["Not started", (l) => !l.known],
      hand: ["Has hand-ins", (l) => !!l.pages?.includes("Hand-ins")],
      prints: ["Gives blueprints", (l) => !!l.pages?.includes("Blueprints")],
    };
  async function set(who: string, least: number | null) {
    const saved = await send({ who, least });
    warn(saved ? "" : "Not saved. Check the connection.");
    if (saved) changed();
  }
  return (
    <Desk
      {...shell}
      rail={
        <>
          <Search
            label="Search ranks"
            hint="Company or contact"
            value={search}
            set={find}
          />
          <div className="desk-filter" role="group" aria-label="Show">
            <h3>Show</h3>
            {Object.entries(kinds).map(([id, [name, test]]) => (
              <button
                key={id}
                aria-pressed={page === id}
                onClick={() => only(id)}
              >
                <span>{name}</span>
                <i>{found.filter(test).length}</i>
              </button>
            ))}
          </div>
        </>
      }
    >
      <p role="status">
        Missions on every page follow these ranks. The REP page in the mobiGlas
        has your real ones, so correct any that differ. It leaves out those you
        have not worked for yet.
      </p>
      {problem && <p role="alert">{problem}</p>}
      <Table
        label="My ranks"
        rows={found.filter(kinds[page][1])}
        id={(l) => l.who}
        first={["", false]}
        empty="No company fits."
        columns={[
          { name: "Company", by: (l) => l.who, cell: (l) => <b>{l.who}</b> },
          {
            name: "My rank",
            by: (l) => hand.standing(l).least,
            cell: (l) => (
              <select
                aria-label={"Rank with " + l.who}
                value={hand.standing(l).least}
                disabled={!state.control}
                onChange={(e) =>
                  set(
                    l.who,
                    e.target.value === "none" ? null : Number(e.target.value)
                  )
                }
              >
                {l.set && <option value="none">Go by my logs again</option>}
                {l.steps.map(([name, least]) => (
                  <option key={least} value={least}>
                    {name}
                  </option>
                ))}
              </select>
            ),
          },
          {
            name: "From",
            by: (l) => (l.known ? l.points : ""),
            cell: (l) => <small>{hand.basis(l)}</small>,
          },
          {
            name: "Listed under",
            by: (l) => hand.pages(l),
            cell: (l) => <small>{hand.pages(l)}</small>,
          },
          {
            name: "Missions by rank",
            number: true,
            by: (l) => l.open,
            cell: (l) => l.open + " of " + l.all + " offered",
          },
        ]}
      />
    </Desk>
  );
}
function Status({ judged }: { judged: Judged }) {
  if (judged.state === "ready")
    return (
      <span className="mint">
        {judged.there
          ? "Goods already at " + judged.at
          : judged.at
            ? "Goods at " + judged.at
            : "Goods in your ship"}
        {judged.times > 1 ? ", " + judged.times + " times" : ""}
      </span>
    );
  if (judged.state === "part") return <Bar part={judged.plan.part} />;
  return (
    <span className={judged.state === "spread" ? "amber" : "desk-dim"}>
      {window.DoglegHandins.states[judged.state]}
    </span>
  );
}
function Bar({ part }: { part: number }) {
  // Nothing short of all of it reads 100.
  const percent = Math.floor(part * 100);
  return (
    <span className={"desk-part" + (part >= 1 ? " good" : "")}>
      <b>{percent}%</b>
      <i>
        <u style={{ width: percent + "%" }} />
      </i>
    </span>
  );
}
function Have({ line }: { line: Line }) {
  const { amount } = window.DoglegHandins;
  return (
    <b className={line.ok ? "mint" : "amber"}>
      {amount(line.have, line.scu).replace(/ SCU|×/, "")} of{" "}
      {amount(line.need, line.scu).replace("×", "")}
    </b>
  );
}

function Detail({
  row: { contract, judged, gives },
  goals,
  table,
  state,
  prices,
  problem,
  aim,
}: {
  row: Row;
  goals: Contract[];
  table: HandinTable;
  state: Store;
  prices: unknown;
  problem: string;
  aim: (on: boolean) => void;
}) {
  const hand = window.DoglegHandins,
    goal = state.goals.includes(contract.id),
    first = hand.before(contract, table, state),
    last = contract.paid ? hand.paid(contract, state.paid) : null,
    sold = contract.wikelo ? null : hand.worth(judged.plan, prices);
  const names = (list: Contract[]) => list.map((c) => c.reward).join(", ");
  return (
    <>
      <h2>{contract.wikelo ? contract.reward : contract.title}</h2>
      <p>
        {contract.wikelo ? contract.title : contract.org}
        {hand.needs(contract) && ". Offered to " + hand.needs(contract)}
      </p>
      {hand.gap(contract, state) && (
        <p className="amber">{hand.gap(contract, state)}.</p>
      )}
      {contract.wikelo && (
        <div className="desk-actions">
          <button disabled={!state.control} onClick={() => aim(!goal)}>
            {goal ? "Remove goal" : "Make it a goal"}
          </button>
        </div>
      )}
      <p role="alert">{problem}</p>
      <h3>Hand in</h3>
      <ul className="desk-lines">
        {judged.plan.rows.map((line, n) => {
          const also = contract.wikelo
            ? hand.rivals(contract, line.name, goals)
            : [];
          return (
            <li key={line.name + n}>
              <span>
                {line.name}
                {line.uses.map((use, i) => (
                  <small key={i}>
                    {hand.amount(use.n, line.scu)}{" "}
                    {line.any ? use.lot.name + " " : ""}
                    {hand.kept(use)}
                  </small>
                ))}
                {line.instead && <small>You choose: {line.instead}</small>}
                {line.vehicle && (
                  <small>A vehicle, which Dogleg cannot count</small>
                )}
                {also.length > 0 && (
                  <small className="amber">
                    Your goal {names(also)} needs it too
                  </small>
                )}
              </span>
              <Have line={line} />
            </li>
          );
        })}
      </ul>
      {contract.wikelo && !judged.plan.ok && (
        <>
          <h3>Where to get what is missing</h3>
          <Trips
            trips={hand.trips(hand.lacks(judged.plan, contract), table, state)}
            state={state}
          />
        </>
      )}
      {!contract.wikelo && (
        <>
          <h3>Pick up</h3>
          <p>{hand.pickup(contract.from)}</p>
        </>
      )}
      {first && (
        <p className="amber">
          First do “{first.title}” once.{" "}
          {hand.known(first.from) && hand.pickup(first.from) + ". "}Your logs do
          not have it done.
        </p>
      )}
      <h3>Deliver to</h3>
      <p>{hand.where(contract)}</p>
      <h3>You get</h3>
      <ul className="desk-lines">
        {contract.gives?.map((g, n) => (
          <li key={n}>
            <span>{hand.given(g)}</span>
          </li>
        ))}
        {contract.wikelo && !contract.gives && (
          <li>
            <span>The game files do not name the reward</span>
          </li>
        )}
        {contract.paid && (
          <li>
            <span>
              Pay
              <small>
                {contract.pay
                  ? "Worked out from the game files"
                  : "The mobiGlas shows it"}
                {last &&
                  ". A mission with this title paid you " +
                    auec(last.paid) +
                    " " +
                    window.DoglegInventory.when(last.at)}
              </small>
            </span>
            {contract.pay && <b className="mint">{hand.pay(contract)}</b>}
          </li>
        )}
        {contract.rep?.map((r) => (
          <li key={r.who}>
            <span>Reputation with {r.who}</span>
            <b>{r.n.toLocaleString("en-US")}</b>
          </li>
        ))}
        {!contract.rep && (
          <li>
            <span>
              Reputation
              <small>The game files give none for this one</small>
            </span>
          </li>
        )}
      </ul>
      {gives && (
        <>
          <h3>Blueprints it can give</h3>
          {contract.chance && (
            <p>It gives one {contract.chance}% of the time.</p>
          )}
          <Prints of={gives} id={contract.id} />
        </>
      )}
      {sold != null && (
        <p>
          Selling the same goods brings about {auec(sold)} at the best price
          known. Take the mission if it pays more.
        </p>
      )}
    </>
  );
}

/** The same list an accepted contract shows. */
function Prints({ of: gives, id }: { of: Gives; id: string }) {
  const root = useRef<HTMLDivElement>(null),
    text = JSON.stringify(gives);
  useEffect(
    () =>
      window.DoglegBlueprints.mission(root.current!, gives, "hand " + id, true),
    [id, text]
  );
  return <div ref={root} />;
}

/** Every way to get one thing. */
function Ways({
  name,
  table,
  state,
}: {
  name: string;
  table: HandinTable;
  state: Store;
}) {
  const ways = window.DoglegHandins.ways(name, table, state);
  return (
    <div className="desk-ways">
      <h4>{name}</h4>
      {ways.map((way, n) => (
        <Way key={n} way={way} state={state} />
      ))}
    </div>
  );
}
function Trips({
  trips,
  state,
  count,
}: {
  trips: Trip[];
  state: Store;
  count?: boolean;
}) {
  return (
    <>
      {trips.map((trip) => (
        <div className="desk-ways" key={trip.key}>
          {count && (
            <h4>
              Helps {trip.goals.length}{" "}
              {trip.goals.length === 1 ? "goal" : "goals"}
            </h4>
          )}
          <Way way={trip.way} state={state} />
          <p>
            <span className="amber">For {trip.items.join(", ")}</span>
          </p>
        </div>
      ))}
    </>
  );
}
function Way({ way, state }: { way: Way; state: Store }) {
  return (
    <p>
      <b>
        {way.how}
        {way.name && ": " + way.name}
      </b>
      {way.where && <span>{way.where}</span>}
      {window.DoglegHandins.open(way.jobs, state)
        .slice(0, 4)
        .map((job) => (
          <span key={job.title}>
            <b className="mint">{job.n}×</b> {window.DoglegHandins.job(job)}
            {state.closed[job.id] && (
              <span className="amber">
                {state.closed[job.id].past
                  ? "Your rank is too high for it"
                  : "Not at your rank yet"}
              </span>
            )}
          </span>
        ))}
      {way.tip && <span>{way.tip}</span>}
      {way.from && <small>From {way.from}</small>}
    </p>
  );
}

/** What all the goals need, where the same goods cannot count twice. */
function Goals({
  shell,
  goals,
  state,
  table,
}: {
  shell: Omit<React.ComponentProps<typeof Desk>, "children">;
  goals: Row[];
  state: Store;
  table: HandinTable;
}) {
  const hand = window.DoglegHandins,
    all = hand.total(
      goals.map((r) => r.contract),
      state.stock
    ),
    [picked, pick] = useState(""),
    one = all.find((l) => l.name === picked),
    trips = hand.trips(all, table, state);
  const side = one ? (
    <>
      <div className="desk-actions">
        <button onClick={() => pick("")}>Show all trips</button>
      </div>
      <Ways name={one.name} table={table} state={state} />
    </>
  ) : (
    trips.length > 0 && (
      <>
        <h2>Go here first</h2>
        <p>The trips that help the most goals are on top.</p>
        <Trips trips={trips.slice(0, 8)} state={state} count />
      </>
    )
  );
  return (
    <Desk {...shell} side={side}>
      <p role="status">
        {goals.length
          ? "Everything your goals need, added up. What you own counts once. Pick an item to see where to get it."
          : "Open Wikelo, pick a trade and make it a goal. What your goals need is added up here."}
      </p>
      {goals.length > 0 && (
        <Table
          label="What the goals need"
          rows={all}
          id={(l) => l.name}
          picked={picked}
          pick={pick}
          first={["", false]}
          empty=""
          columns={[
            {
              name: "Item",
              wide: true,
              by: (l) => l.name,
              cell: (l) => l.name,
            },
            {
              name: "Have",
              number: true,
              by: (l) => l.have / l.need,
              cell: (l) => <Have line={l} />,
            },
            {
              name: "Still missing",
              number: true,
              by: (l) => l.short,
              cell: (l) => (l.ok ? "" : hand.amount(l.short, l.scu)),
            },
            {
              name: "For",
              cell: (l) => l.by.map((c) => c.reward).join(", "),
            },
          ]}
        />
      )}
    </Desk>
  );
}

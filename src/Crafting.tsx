import React, { useEffect, useMemo, useState } from "react";
import { useKept } from "./Page";
import {
  Desk,
  Filter,
  Quality,
  Search,
  Table,
  matches,
  tally,
  useStore,
  type Tab,
} from "./Desk";
import {
  Facts,
  PartFilters,
  anyPart,
  bySize,
  far,
  fitsPart,
  metres,
  partColumns,
  useBook,
} from "./Facts";
import type { Lot } from "./Items";

type Option = { name: string; amount: number; unit?: string; min?: number };
type Recipe = { pick?: number; parts: { slot?: string; any: Option[] }[] };
type Item = {
  id: string;
  name: string;
  kind: string;
  seconds: number;
  needs: { name: string }[];
  from: { org: string; title: string }[];
  recipe: Recipe;
  plain: string;
};
type Bit = { quality: number | null; left: number };
type Fill = {
  name: string;
  need: number;
  loose: boolean;
  min: number;
  uses: { quality: number | null; amount: number }[];
  ok: boolean;
  short: number;
  /** What there is too little of for one part. */
  bits: Bit[];
  quality: number | null;
};
type Stat = {
  id: number;
  name: string;
  adds: boolean;
  value: number;
  low: number;
  high: number;
  best: number;
  gain: number;
  /** How many parts change it, and how many of those do with this material. */
  all: number;
  parts: number;
  known: boolean;
};
type Plan = {
  parts: { slot?: string; fill: Fill; any: Option[]; fx?: unknown[] }[];
  ok: boolean;
  missing: string[];
  low: number | null;
  high: number | null;
  unknown: boolean;
  stats: Stat[];
  gain: number;
};
type Want = { n: number; q: number };
type Short = {
  name: string;
  need: number;
  have: number;
  q: number;
  loose: boolean;
  /** What is left here, by quality: too little for a part. */
  bits: Bit[];
  /** What other stations have of the rest. */
  away?: number;
};
type Used = { name: string; quality: number | null; amount: number };
type Bench = {
  mark: string;
  control: boolean;
  stock: Lot[];
  items: { name: string; n: number; place: string }[];
  have: Record<string, string>;
  wants: Record<string, Want>;
  made: { at: number; id: string; n: number; uses: Used[] }[];
  short: Short[];
  scanned: number | null;
  /** The station to craft at, of those with materials. */
  at: string;
  stations: string[];
};
type Places = { name: string; system: string; how: string; share: number };
type Trip = {
  id: string;
  name: string;
  system: string;
  finds: { name: string; share: number; how: string }[];
};
type Broken = {
  name: string;
  n: number;
  places: string[];
  gives: number;
  need: number;
  enough: boolean;
  spare: boolean;
};
type CraftTable = { version: string; stats: string[]; caves: string[] };
type Prints = { version: string; dismantle: unknown };
type Prices = { at: number; now?: number };
type Pool = Record<string, { quality: number | null; left: number }[]>;

declare global {
  interface Window {
    /** public/crafting.js, shared with the iPad. */
    DoglegCrafting: {
      grades: (
        root: HTMLElement,
        lots: Lot[],
        send: (body: object, done: (ok: boolean) => void) => void
      ) => void;
      join: (table: CraftTable, prints: Prints) => Item[];
      pool: (stock: Lot[]) => Pool;
      here: (state: Bench) => Lot[];
      elsewhere: (
        name: string,
        q: number,
        state: Bench
      ) => {
        place: string;
        box: string | null;
        quality: number | null;
        amount: number;
      }[];
      kept: (fill: Fill) => { text: string; sure: boolean } | null;
      lost: (short: Short[]) => Short[];
      topped: (bits: Bit[], short: number) => number;
      plan: (
        recipe: Recipe,
        from: Pool,
        floor: number,
        names: string[],
        spend: boolean
      ) => Plan;
      times: (recipe: Recipe, from: Pool, floor: number) => number | null;
      used: (made: Plan) => Used[];
      told: (stat: Stat) => string;
      reach: (stat: Stat) => string;
      utmost: (stat: Stat) => string;
      does: (part: Plan["parts"][number], names: string[]) => string;
      gaps: (parts: Plan["parts"], names?: string[]) => string;
      amount: (n: number, loose: boolean) => string;
      breakdown: (
        name: string,
        short: number,
        owned: Bench["items"],
        items: Item[],
        rule: unknown
      ) => Broken[];
      signals: (name: string, table: CraftTable) => number[];
      where: (name: string, table: CraftTable) => Places[];
      trips: (names: string[], table: CraftTable) => Trip[];
      shops: (
        name: string,
        prices: Prices | null,
        now: number
      ) => {
        name: string;
        system: string;
        price: number;
        at: number;
        old: boolean;
      }[];
      line: (
        wants: Record<string, Want>,
        items: Item[],
        stock: Lot[],
        names: string[]
      ) => { item: Item; want: Want; ready: number; plan: Plan }[];
      ways: Record<string, string>;
    };
  }
}
type Row = {
  item: Item;
  plan: Plan;
  times: number | null;
  have: boolean;
  own: number;
};
const UNSAVED = "Not saved. Check the connection.";
const FLOORS = [0, 500, 600, 700, 800, 900];
const views: Record<string, [string, (r: Row) => boolean]> = {
  today: ["Can build today", (r) => r.have && r.plan.ok],
  better: [
    "Better than what I own",
    (r) => r.have && r.plan.ok && r.own > 0 && r.plan.gain > 0,
  ],
  near: ["One material short", (r) => r.have && r.plan.missing.length === 1],
  chase: [
    "Blueprints worth finding",
    (r) => !r.have && r.plan.ok && r.plan.gain > 0 && r.item.from.length > 0,
  ],
  mine: ["All my blueprints", (r) => r.have],
  "": ["Every blueprint", () => true],
};
const hints: Record<string, string> = {
  today:
    "Your blueprints that your materials are enough for. Each part takes your best material that there is enough of.",
  better:
    "Things you already have, that you could build better than the ones sold in shops. The scan does not show the quality of the ones you have.",
  near: "Your blueprints that lack only one material.",
  chase:
    "Blueprints you do not have, that missions give, and that you already have the materials for.",
  mine: "Every blueprint you have.",
  "": "Every blueprint in the game files.",
};
function duration(s: number) {
  const h = Math.floor(s / 3600),
    m = Math.floor((s % 3600) / 60);
  return [h && h + " h", m && m + " min", s % 60 && (s % 60) + " s"]
    .filter(Boolean)
    .join(" ");
}
const top = (plan: Plan) =>
  plan.stats
    .filter((s) => s.known && s.gain > 0)
    .sort((a, b) => b.gain - a.gain)[0];
const grade = (plan: Plan) =>
  plan.low == null
    ? "not shown"
    : plan.low === plan.high
      ? String(plan.low)
      : plan.low + " to " + plan.high;
const aUEC = (n: number) => Math.round(n).toLocaleString("en-US") + " aUEC";

/** A table that comes with this build, read once. */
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

/** What can be built today, what is missing, and where to get it. */
export function Crafting({ mock, back }: { mock: boolean; back: () => void }) {
  const craft = window.DoglegCrafting,
    { state, failed, send } = useStore<Bench>("/api/crafting"),
    table = useOnce<CraftTable>("/api/crafting/table"),
    prints = useOnce<Prints>("/api/blueprints/table"),
    prices = useOnce<Prices>("/api/prices"),
    book = useBook(),
    [tab, turn] = useKept<string>("crafting", "build", [
      "build",
      "list",
      "mine",
    ]),
    [view, look] = useState("today"),
    [kind, sort] = useState(""),
    [size, fit] = useState(""),
    [parts, choose] = useState(anyPart),
    [search, find] = useState(""),
    [picked, pick] = useState(""),
    [floor, least] = useState(0),
    [problem, warn] = useState("");
  const items = useMemo(
      () => (table && prints ? craft.join(table, prints) : null),
      [table, prints]
    ),
    rows = useMemo(() => {
      if (!items || !state || !table) return null;
      const from = craft.pool(craft.here(state)),
        own = new Map<string, number>();
      for (const i of state.items)
        own.set(i.name, (own.get(i.name) || 0) + i.n);
      return items.map((item): Row => ({
        item,
        plan: craft.plan(item.recipe, from, floor, table.stats, false),
        times: craft.times(item.recipe, from, floor),
        have: state.have[item.id] != null,
        own: own.get(item.name) || 0,
      }));
    }, [items, state?.mark, table, floor]);
  function open(id: string) {
    turn(id);
    for (const clear of [find, pick, warn]) clear("");
  }
  const wants = Object.keys(state?.wants || {}).length,
    lacks = state?.short.filter((s) => s.have < s.need) || [];
  const tabs: Tab[] = [
    { id: "build", name: "Build" },
    { id: "list", name: "Build list", count: wants },
    {
      id: "mine",
      name: "Where to mine",
      count: new Set(craft.lost(state?.short || []).map((s) => s.name)).size,
    },
  ];
  const shell = { title: "Crafting", mock, back, tabs, tab, open };
  if (!state || !rows || !table || !items || !prints)
    return (
      <Desk {...shell}>
        <p className="desk-empty" role="status">
          {failed ? "The list did not load. Trying again." : "Loading"}
        </p>
      </Desk>
    );
  async function change(body: object) {
    const saved = await send(body);
    warn(saved ? "" : UNSAVED);
    return saved;
  }
  const alert = <p role="alert">{problem}</p>;
  const station = state.stations.length > 1 && (
    <div className="desk-filter" role="group" aria-label="Craft at">
      <h3>Craft at</h3>
      {state.stations.map((name) => (
        <button
          key={name}
          aria-pressed={name === state.at}
          disabled={!state.control}
          onClick={() => change({ op: "at", place: name })}
        >
          <span>{name}</span>
        </button>
      ))}
    </div>
  );
  const source = (short: Short) => (
    <Sources
      key={short.name + short.q}
      short={short}
      state={state}
      items={items}
      table={table}
      rule={prints.dismantle}
      prices={prices}
    />
  );
  if (tab === "mine")
    return (
      <Mining
        shell={shell}
        lacks={craft.lost(state.short)}
        moves={lacks.length > 0}
        table={table}
        picked={picked}
        pick={pick}
      />
    );
  if (tab === "list")
    return (
      <List
        shell={{ ...shell, rail: station || undefined }}
        alert={alert}
        state={state}
        items={items}
        names={table.stats}
        lacks={lacks}
        book={book}
        picked={picked}
        pick={pick}
        change={change}
        source={source}
      />
    );
  const sheet = (r: Row) => book?.of(r.item),
    part = (r: Row) => window.DoglegParts.describe(sheet(r)),
    sized = (r: Row) => sheet(r)?.size || "";
  const fits = (r: Row, but = "") =>
    (but === "view" || views[view][1](r)) &&
    (but === "kind" || !kind || r.item.kind === kind) &&
    fitsPart(part(r), parts, but) &&
    (but === "size" || !size || sized(r) === size) &&
    matches(
      r.item.name +
        " " +
        (window.DoglegParts.brief(part(r)) || sheet(r)?.is || "") +
        " " +
        r.item.needs.map((n) => n.name).join(" "),
      search
    );
  const shown = rows.filter((r) => fits(r)),
    sorts = shown.some(sized),
    // Only where most of the list are weapons.
    columns = partColumns(shown, part, !!picked),
    armed =
      !columns.length &&
      shown.filter((r) => sheet(r)?.dps).length * 2 > shown.length,
    one = rows.find((r) => r.item.id === picked);
  return (
    <Desk
      {...shell}
      rail={
        <>
          <Search
            label="Search blueprints"
            hint="Item, type or material"
            value={search}
            set={find}
          />
          {station}
          <div className="desk-filter" role="group" aria-label="Show">
            <h3>Show</h3>
            {Object.entries(views).map(([id, [name, test]]) => (
              <button
                key={id}
                aria-pressed={view === id}
                onClick={() => look(id)}
              >
                <span>{name}</span>
                <i>{rows.filter((r) => fits(r, "view") && test(r)).length}</i>
              </button>
            ))}
          </div>
          <div className="desk-filter" role="group" aria-label="Quality">
            <h3>Use materials from quality</h3>
            <div className="desk-steps">
              {FLOORS.map((q) => (
                <button
                  key={q}
                  aria-pressed={floor === q}
                  onClick={() => least(q)}
                >
                  {q || "Any"}
                </button>
              ))}
            </div>
          </div>
          <Filter
            name="Kind"
            all="Every kind"
            value={kind}
            set={sort}
            options={tally(
              rows.filter((r) => fits(r, "kind")),
              (r) => r.item.kind
            )}
          />
          <PartFilters
            rows={(but) => rows.filter((r) => fits(r, but))}
            get={part}
            value={parts}
            set={choose}
          />
          {(size || rows.some(sized)) && (
            <Filter
              name="Size"
              all="Every size"
              value={size}
              set={fit}
              options={tally(
                rows.filter((r) => fits(r, "size") && sized(r)),
                sized
              ).sort((a, b) => bySize(a.id) - bySize(b.id))}
            />
          )}
        </>
      }
      side={
        one && (
          <Detail
            key={picked}
            row={one}
            names={table.stats}
            floor={floor}
            book={book}
            state={state}
            alert={alert}
            change={change}
            source={source}
          />
        )
      }
    >
      {!one && alert}
      <p role="status">
        {state.at
          ? hints[view] +
            " Only materials at " +
            state.at +
            " count" +
            (state.scanned
              ? ", as scanned " + window.DoglegInventory.when(state.scanned)
              : ", and only what you entered for Stor-Alls there") +
            (state.made.length ? ", less what you made since." : ".")
          : "No materials scanned yet. Open Items, then Scan, and read the Cargo section at a storage terminal."}
      </p>
      <Table
        label="Blueprints"
        rows={shown}
        id={(r) => r.item.id}
        picked={picked}
        pick={(id) => {
          pick(id);
          warn("");
        }}
        first={["Best gain", true]}
        empty="Nothing fits these filters."
        columns={[
          {
            name: "Item",
            wide: true,
            by: (r) => r.item.name,
            cell: (r) => (
              <>
                {r.item.name}
                <small>
                  {(!columns.length && window.DoglegParts.brief(part(r))) ||
                    sheet(r)?.is ||
                    r.item.kind}
                  {r.own ? " · you own " + r.own : ""}
                  {!r.have ? " · no blueprint" : ""}
                </small>
              </>
            ),
          },
          ...(sorts
            ? [
                {
                  name: "Size",
                  by: (r: Row) => bySize(sized(r)),
                  cell: (r: Row) => sized(r),
                },
              ]
            : []),
          ...columns,
          ...(armed
            ? [
                {
                  name: "DPS",
                  number: true,
                  by: (r: Row) => sheet(r)?.dps ?? -1,
                  cell: (r: Row) =>
                    sheet(r)?.dps?.toLocaleString("en-US", {
                      maximumFractionDigits: 0,
                    }) ?? "",
                },
                {
                  name: "Range",
                  number: true,
                  by: (r: Row) => far(sheet(r)) || -1,
                  cell: (r: Row) => metres(far(sheet(r))),
                },
              ]
            : []),
          {
            name: "Best gain",
            number: true,
            by: (r) =>
              r.plan.ok
                ? r.plan.gain
                : (top(r.plan)?.gain ?? 0) - 1000 * r.plan.missing.length,
            cell: (r) => {
              const s = top(r.plan);
              return s ? (
                <span className="mint">
                  {craft.told(s)} {picked && columns.length ? <br /> : null}
                  <small>{s.name}</small>
                </span>
              ) : (
                <small className="desk-dim">
                  {!r.plan.ok
                    ? ""
                    : r.plan.stats.length
                      ? r.plan.stats.some((s) => s.known && s.gain < 0)
                        ? "below stock"
                        : r.plan.stats.some((s) => !s.known)
                          ? "quality not known"
                          : "as sold"
                      : "no stats"}
                </small>
              );
            },
          },
          {
            name: "Quality",
            by: (r) => r.plan.low ?? -1,
            cell: (r) =>
              r.plan.ok ? (
                <span className="line">
                  {grade(r.plan)}
                  {unsure(r.plan) ? " ?" : ""}
                </span>
              ) : (
                <span className="amber">
                  short of {r.plan.missing.join(", ")}
                </span>
              ),
          },
          // An open panel leaves no room for it beside a part's figures.
          ...(columns.length && picked && window.innerWidth < 1700
            ? []
            : [
                {
                  name: "Enough for",
                  number: true,
                  by: (r: Row) => (r.plan.ok ? (r.times ?? 1) : 0),
                  cell: (r: Row) =>
                    !r.plan.ok
                      ? ""
                      : r.times == null
                        ? "1+"
                        : r.times > 99
                          ? "99+"
                          : r.times,
                },
              ]),
          // The details have it too, and weapons need the room.
          ...(armed || columns.length
            ? []
            : [
                {
                  name: "Time",
                  number: true,
                  by: (r: Row) => r.item.seconds,
                  cell: (r: Row) => duration(r.item.seconds),
                },
              ]),
        ]}
      />
      {shown.some((r) => unsure(r.plan)) && (
        <p>
          ? A material is in a Stor-All that may have changed since you entered
          what is in it. Check it under Items, Stor-Alls.
        </p>
      )}
    </Desk>
  );
}

/** Whether it takes a material from a Stor-All that may have changed. */
const unsure = (plan: Plan) =>
  plan.ok &&
  plan.parts.some((p) => window.DoglegCrafting.kept(p.fill)?.sure === false);
type Shell = Omit<React.ComponentProps<typeof Desk>, "children">;
type Change = (body: object) => Promise<boolean>;

/** The stats of a craft against one as it is sold. */
function Stats({
  plan,
  names,
  shown = [],
}: {
  plan: Plan;
  names?: string[];
  /** Stats that are above it as figures already. */
  shown?: string[];
}) {
  const { reach, utmost, gaps } = window.DoglegCrafting,
    why = gaps(plan.parts, names),
    rows = plan.stats.filter((s) => !shown.includes(s.name));
  if (!plan.stats.length)
    return <p>The game files give no numbers for what quality does to it.</p>;
  return (
    <>
      <ul className="desk-lines desk-stats">
        {rows.map((s) => (
          <li key={s.id}>
            <span>
              {s.name}
              {s.all > 1 && " †"}
              {utmost(s) && <small>{utmost(s)} with the best material</small>}
            </span>
            <span
              className={
                !s.known ? "" : s.gain > 0 ? "mint" : s.gain < 0 ? "amber" : ""
              }
            >
              {reach(s)}
            </span>
          </li>
        ))}
      </ul>
      {why && <p>{why}</p>}
      {plan.stats.some((s) => s.all > 1) && (
        <p>
          {rows.some((s) => s.all > 1) && "† "}
          {shown.length
            ? "Several parts can change one figure."
            : "Several parts change it."}{" "}
          The game files do not say how they add up, so this is an estimate.
          Compare it with the fabricator.
        </p>
      )}
    </>
  );
}
function Detail({
  row,
  names,
  floor,
  book,
  state,
  alert,
  change,
  source,
}: {
  row: Row;
  names: string[];
  floor: number;
  book: React.ComponentProps<typeof Facts>["book"];
  state: Bench;
  alert: React.ReactNode;
  change: Change;
  source: (short: Short) => React.ReactNode;
}) {
  const { item, plan } = row,
    { amount, used, kept, does } = window.DoglegCrafting,
    want = state.wants[item.id],
    [n, many] = useState(String(want?.n || 1)),
    [q, from] = useState(want?.q ?? floor),
    [bad, mark] = useState(false);
  // A material that two parts lack is looked for once.
  const missing = new Map<string, Short>();
  for (const { fill: f } of plan.parts) {
    if (f.ok) continue;
    const was = missing.get(f.name);
    missing.set(f.name, {
      name: f.name,
      loose: f.loose,
      q: Math.max(f.min, was?.q || 0),
      need: f.need + (was?.need || 0),
      have: 0,
      bits: f.bits,
    });
  }
  return (
    <>
      <h2>{item.name}</h2>
      <p>
        {item.kind} · {duration(item.seconds)} to craft
        {row.own ? " · you own " + row.own : ""}
      </p>
      {alert}
      <Facts book={book} item={item} stats={plan.stats} />
      <h3>Parts</h3>
      <ul className="desk-lines desk-parts">
        {plan.parts.map((p, i) => (
          <li key={i}>
            <span>
              {p.slot && <small>{p.slot}</small>}
              {amount(p.fill.need, p.fill.loose)} {p.fill.name}
              {p.any.length > 1 && (
                <small>
                  or{" "}
                  {p.any
                    .filter((o) => o.name !== p.fill.name)
                    .map((o) => o.name)
                    .join(", ")}
                </small>
              )}
              {kept(p.fill) && (
                <small className={kept(p.fill)!.sure ? "" : "amber"}>
                  {kept(p.fill)!.text}
                </small>
              )}
              {p.fx && <small>{does(p, names)}</small>}
              {p.any[0].min && (
                <small>needs quality {p.any[0].min} or better</small>
              )}
            </span>
            {p.fill.ok ? (
              <Quality value={p.fill.quality} />
            ) : (
              <span className="amber">
                {amount(p.fill.short, p.fill.loose)} short
              </span>
            )}
          </li>
        ))}
      </ul>
      <h3>With your materials, against one as it is sold</h3>
      <Stats plan={plan} />
      {state.control && (
        <>
          <h3>Build list</h3>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const ok = /^\d{1,2}$/.test(n.trim()) && Number(n) > 0;
              mark(!ok);
              if (ok) change({ op: "want", id: item.id, n: Number(n), q });
            }}
          >
            <input
              className="few"
              inputMode="numeric"
              aria-label="How many to build"
              value={n}
              onChange={(e) => many(e.target.value)}
            />
            <select
              aria-label="Lowest quality to use"
              value={q}
              onChange={(e) => from(Number(e.target.value))}
            >
              {FLOORS.map((f) => (
                <option key={f} value={f}>
                  {f ? "Quality " + f + " or better" : "Any quality"}
                </option>
              ))}
            </select>
            <button>{want ? "Change" : "Add to build list"}</button>
            {want && (
              <button
                type="button"
                onClick={() => change({ op: "want", id: item.id, n: 0, q: 0 })}
              >
                Take off
              </button>
            )}
          </form>
          {bad && <p role="alert">Type a number from 1 to 99.</p>}
          {plan.ok && (
            <div className="desk-actions" style={{ marginTop: 10 }}>
              <button
                title="Takes the materials shown above off your amounts, until the next scan"
                onClick={() =>
                  change({
                    op: "made",
                    id: item.id,
                    n: 1,
                    uses: used(plan),
                    place: state.at,
                  })
                }
              >
                I made one with these
              </button>
            </div>
          )}
        </>
      )}
      {[...missing.values()].map(source)}
      {!row.have && (
        <>
          <h3>The blueprint</h3>
          {item.from.length ? (
            <ul className="desk-lines">
              {item.from.slice(0, 6).map((s, i) => (
                <li key={i}>
                  <span>
                    {/[a-z]/i.test(s.title) ? s.title : "Name set by the game"}
                  </span>
                  <span className="desk-dim">{s.org}</span>
                </li>
              ))}
            </ul>
          ) : (
            <p>The game files name no mission that gives it.</p>
          )}
          {item.from.length > 6 && (
            <p>and {item.from.length - 6} more, under Blueprints.</p>
          )}
        </>
      )}
    </>
  );
}

/** Everything that brings a missing material: what to break down, where to
    mine it, and where it is sold. */
function Sources({
  short,
  state,
  items,
  table,
  rule,
  prices,
}: {
  short: Short;
  state: Bench;
  items: Item[];
  table: CraftTable;
  rule: unknown;
  prices: Prices | null;
}) {
  const { amount, breakdown, elsewhere, topped, where, signals, shops, ways } =
      window.DoglegCrafting,
    open = short.need - short.have,
    most = short.bits[0],
    away = elsewhere(short.name, short.q, state),
    broken =
      short.q > 500
        ? null
        : breakdown(
            short.name,
            topped(short.bits, open),
            state.items,
            items,
            rule
          ),
    mined = where(short.name, table),
    scan = signals(short.name, table),
    // Prices are reported for the material as it is sold, by the SCU.
    sold = shops(short.name, prices, prices?.now || Date.now());
  return (
    <div className="desk-source" role="group" aria-label={"Get " + short.name}>
      <h2>
        {short.name}
        <small className="amber">{amount(open, short.loose)} short</small>
      </h2>
      {most && (
        <p>
          You have {amount(most.left, short.loose)}
          {most.quality ? " of quality " + most.quality : ""}, which is too
          little. One part takes a single quality
          {most.left < open
            ? ", so " +
              amount(open - most.left, short.loose) +
              " more of the same would do."
            : "."}
        </p>
      )}
      {!!away.length && (
        <>
          <h3>At another station</h3>
          <ul className="desk-lines">
            {away.map((e) => (
              <li key={[e.place, e.quality, e.box].join("|")}>
                <span>
                  {e.place}
                  {!!e.quality && <small>quality {e.quality}</small>}
                  {e.box && <small>in {e.box}</small>}
                </span>
                <span className="mint">{amount(e.amount, short.loose)}</span>
              </li>
            ))}
          </ul>
          <p>Bring it to {state.at}. The fabricator does not reach it there.</p>
        </>
      )}
      <h3>Break down</h3>
      {!broken ? (
        <p>Broken down items give quality 500, which is too low for this.</p>
      ) : broken.length ? (
        <>
          <ul className="desk-lines">
            {broken.slice(0, 6).map((b) => (
              <li key={b.name}>
                <span>
                  {b.name}
                  <small>
                    gives {amount(b.gives, short.loose)} each ·{" "}
                    {b.places.join(", ")}
                  </small>
                </span>
                <span className={b.enough ? "mint" : "amber"}>
                  {b.need} of your {b.n}
                  <small>
                    {b.enough
                      ? b.spare
                        ? "enough"
                        : "enough, but all of them"
                      : "not enough alone"}
                  </small>
                </span>
              </li>
            ))}
          </ul>
          {broken.length > 6 && (
            <p>and {broken.length - 6} more kinds you own.</p>
          )}
        </>
      ) : (
        <p>Nothing you own gives it back.</p>
      )}
      <h3>Mine</h3>
      {mined.length ? (
        <>
          <ul className="desk-lines">
            {mined.slice(0, 5).map((w, i) => (
              <li key={i}>
                <span>
                  {w.name}
                  <small>
                    {w.system} · {ways[w.how]}
                  </small>
                </span>
                <span>{w.share}%</span>
              </li>
            ))}
          </ul>
          <p>
            The share of rocks or deposits there that hold it.
            {!!scan.length && " A scan shows " + scan.join(", ") + "."}
            {table.caves.includes(short.name) && " Also found in caves."}
          </p>
        </>
      ) : table.caves.includes(short.name) ? (
        <p>Found in caves.</p>
      ) : (
        <p>The game files name no place for it.</p>
      )}
      {!!sold.length && (
        <>
          <h3>Buy</h3>
          <ul className="desk-lines">
            {sold.slice(0, 3).map((s, i) => (
              <li key={i}>
                <span>
                  {s.name}
                  <small>
                    {s.system}
                    {s.old ? " · old report" : ""}
                  </small>
                </span>
                <span>
                  {aUEC(s.price)}
                  <small>for each SCU</small>
                </span>
              </li>
            ))}
          </ul>
          <p>Prices from UEX. The quality of bought material is not known.</p>
        </>
      )}
    </div>
  );
}

function List({
  shell,
  alert,
  state,
  items,
  names,
  lacks,
  book,
  picked,
  pick,
  change,
  source,
}: {
  shell: Shell;
  alert: React.ReactNode;
  state: Bench;
  items: Item[];
  names: string[];
  lacks: Short[];
  book: React.ComponentProps<typeof Facts>["book"];
  picked: string;
  pick: (id: string) => void;
  change: Change;
  source: (short: Short) => React.ReactNode;
}) {
  const { line, amount } = window.DoglegCrafting,
    { when } = window.DoglegInventory,
    key = (s: Short) => s.name + "|" + s.q,
    wanted = line(state.wants, items, window.DoglegCrafting.here(state), names),
    one =
      state.short.find((s) => key(s) === picked && s.have < s.need) || lacks[0];
  const called = (id: string) => items.find((i) => i.id === id)?.name || id;
  return (
    <Desk {...shell} side={one && source(one)}>
      {alert}
      {!wanted.length && (
        <div className="desk-empty">
          <p>
            Nothing on it yet. Pick an item under Build and press Add to build
            list. Dogleg then adds up what is missing for all of it, and marks
            rocks over the game that hold it.
          </p>
          <button onClick={() => shell.open("build")}>Pick under Build</button>
        </div>
      )}
      <div className="desk-cards">
        {wanted.map(({ item, want, ready, plan }) => (
          <div
            key={item.id}
            role="region"
            aria-label={item.name}
            className={"desk-card" + (ready === want.n ? " full" : "")}
          >
            <h2>
              {item.name}
              <em className={ready === want.n ? "" : "amber"}>
                {ready === want.n ? "Ready" : ready + " of " + want.n}
              </em>
            </h2>
            <p>
              {want.q ? "Quality " + want.q + " or better" : "Any quality"}
              {" · "}
              {plan.ok
                ? "from quality " + grade(plan)
                : "short of " + plan.missing.join(", ")}
              {state.have[item.id] == null &&
                " · you do not have the blueprint"}
            </p>
            <Facts book={book} item={item} stats={plan.stats} only />
            {!!plan.stats.length && (
              <Stats
                plan={plan}
                names={names}
                shown={book?.of(item)?.facts.flatMap((f) => f.by || [])}
              />
            )}
            {state.control && (
              <div className="desk-actions">
                <button
                  aria-label={"One less " + item.name}
                  onClick={() =>
                    change({
                      op: "want",
                      id: item.id,
                      n: want.n - 1,
                      q: want.q,
                    })
                  }
                >
                  −
                </button>
                <b>{want.n}</b>
                <button
                  aria-label={"One more " + item.name}
                  disabled={want.n >= 99}
                  onClick={() =>
                    change({
                      op: "want",
                      id: item.id,
                      n: want.n + 1,
                      q: want.q,
                    })
                  }
                >
                  +
                </button>
                <select
                  aria-label={"Lowest quality for " + item.name}
                  value={want.q}
                  onChange={(e) =>
                    change({
                      op: "want",
                      id: item.id,
                      n: want.n,
                      q: Number(e.target.value),
                    })
                  }
                >
                  {[...new Set([...FLOORS, want.q])].map((f) => (
                    <option key={f} value={f}>
                      {f ? f + "+" : "Any quality"}
                    </option>
                  ))}
                </select>
                {plan.ok && (
                  <button
                    onClick={() =>
                      change({
                        op: "made",
                        id: item.id,
                        n: 1,
                        uses: window.DoglegCrafting.used(plan),
                        place: state.at,
                      })
                    }
                  >
                    I made one
                  </button>
                )}
              </div>
            )}
          </div>
        ))}
      </div>
      {!!wanted.length && (
        <>
          <h3 style={{ marginTop: 24 }}>
            Materials for all of it, at {state.at}
          </h3>
          <Table
            label="Materials for the build list"
            rows={state.short}
            id={key}
            picked={one && key(one)}
            pick={pick}
            first={["Missing", true]}
            empty=""
            columns={[
              {
                name: "Material",
                wide: true,
                by: (s) => s.name,
                cell: (s) => (
                  <>
                    {s.name}
                    {!!s.q && <small>quality {s.q} or better</small>}
                  </>
                ),
              },
              {
                name: "Needed",
                number: true,
                by: (s) => s.need,
                cell: (s) => amount(s.need, s.loose),
              },
              {
                name: "Have",
                number: true,
                by: (s) => s.have,
                cell: (s) => (
                  <>
                    {amount(s.have, s.loose)}
                    {!!s.bits.length && (
                      <small>
                        {" "}
                        and {amount(s.bits[0].left, s.loose)}, too little for a
                        part
                      </small>
                    )}
                  </>
                ),
              },
              {
                name: "Missing",
                number: true,
                by: (s) => (s.need - s.have) / s.need,
                cell: (s) =>
                  s.have < s.need ? (
                    <span className="amber">
                      {amount(s.need - s.have, s.loose)}
                      {!!s.away && (
                        <small> {amount(s.away, s.loose)} elsewhere</small>
                      )}
                    </span>
                  ) : (
                    <span className="mint">enough</span>
                  ),
              },
            ]}
          />
        </>
      )}
      {!!state.made.length && (
        <>
          <h3 style={{ marginTop: 24 }}>Made since the last scan</h3>
          <ul className="desk-lines">
            {state.made.map((m) => (
              <li key={m.at}>
                <span>
                  {called(m.id)}
                  <small>
                    {when(m.at)} ·{" "}
                    {m.uses
                      .map((u) => u.name + (u.quality ? " " + u.quality : ""))
                      .join(", ")}
                  </small>
                </span>
                {state.control && (
                  <button onClick={() => change({ op: "undo", at: m.at })}>
                    Undo
                  </button>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </Desk>
  );
}

function Mining({
  shell,
  lacks,
  moves,
  table,
  picked,
  pick,
}: {
  shell: Shell;
  lacks: Short[];
  /** Something is missing here that another station has. */
  moves: boolean;
  table: CraftTable;
  picked: string;
  pick: (id: string) => void;
}) {
  const { trips, where, signals, amount, ways } = window.DoglegCrafting,
    names = [...new Set(lacks.map((s) => s.name))],
    all = trips(names, table),
    one = all.find((t) => t.id === picked) || all[0],
    nowhere = names.filter((n) => !where(n, table).length);
  if (!names.length)
    return (
      <Desk {...shell}>
        <div className="desk-empty">
          <p>
            {moves
              ? "Nothing to mine. What is missing is at another station."
              : "Nothing is missing. Put something on the build list first."}
          </p>
          <button onClick={() => shell.open(moves ? "list" : "build")}>
            {moves ? "See the build list" : "Pick under Build"}
          </button>
        </div>
      </Desk>
    );
  return (
    <Desk
      {...shell}
      side={
        one && (
          <>
            <h2>{one.name}</h2>
            <p>{one.system}</p>
            <h3>On your list there</h3>
            <ul className="desk-lines">
              {one.finds.map((f) => (
                <li key={f.name}>
                  <span>
                    {f.name}
                    <small>
                      {ways[f.how]}
                      {signals(f.name, table).length
                        ? " · scans as " + signals(f.name, table).join(", ")
                        : ""}
                    </small>
                  </span>
                  <span>{f.share}%</span>
                </li>
              ))}
            </ul>
            <p>
              A rock that holds something you lack says ON YOUR LIST over the
              game, when you type its scan number under Mining or have Dogleg
              read the number off the screen.
            </p>
          </>
        )
      }
    >
      <p>
        One trip for as much of the list as possible: places with the most of
        what is missing come first. The share says how many of the rocks or
        deposits there hold it, from the game files.
        {!!nowhere.length &&
          " The files name no place for " + nowhere.join(", ") + "."}
      </p>
      <Table
        label="Places to mine"
        rows={all}
        id={(t) => t.id}
        picked={one?.id}
        pick={pick}
        first={["Covers", true]}
        empty="The game files name no place for any of it."
        columns={[
          {
            name: "Place",
            wide: true,
            by: (t) => t.name,
            cell: (t) => (
              <>
                {t.name}
                <small>{t.system}</small>
              </>
            ),
          },
          {
            name: "Covers",
            number: true,
            by: (t) =>
              t.finds.length * 1e4 + t.finds.reduce((s, f) => s + f.share, 0),
            cell: (t) => t.finds.length + " of " + names.length,
          },
          {
            name: "What is there",
            cell: (t) => (
              <span className="desk-dim">
                {t.finds
                  .slice(0, 5)
                  .map((f) => f.name + " " + f.share + "%")
                  .join(", ")}
                {t.finds.length > 5 ? " and more" : ""}
              </span>
            ),
          },
        ]}
      />
      <h3 style={{ marginTop: 24 }}>Still missing</h3>
      <ul className="desk-lines">
        {lacks.map((s) => (
          <li key={s.name + s.q}>
            <span>
              {s.name}
              {!!s.q && <small>quality {s.q} or better</small>}
            </span>
            <span className="amber">
              {amount(s.need - s.have - (s.away || 0), s.loose)}
            </span>
          </li>
        ))}
      </ul>
    </Desk>
  );
}

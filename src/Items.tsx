import React, { useEffect, useRef, useState } from "react";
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
import { offers, useKept } from "./Page";
import { Pick } from "./Pick";

type Move = { at: number; n: number; how: string };
type Item = {
  item: string;
  place: string;
  name: string;
  section: string | null;
  in: number;
  out: number;
  moves: Move[];
  count: {
    now: number;
    set: number;
    at: number;
    unread: number;
    short: boolean;
    from: "scan" | "patch" | "you" | "empty";
  } | null;
};
type Box = {
  id: string;
  place: string;
  name: string;
  size: string;
  named: boolean;
  station: string | null;
  /** When it was last open, at a freight elevator or a storage screen. */
  seen: number | null;
  moves: (Move & { name: string })[];
  empty: boolean;
  carried: number | null;
  /** A stack left the station here, and may have gone into this box. */
  loaded: number | null;
  /** The ship the player was in when they looked into it after that. */
  aboard: { at: number; ship: string } | null;
  /** Stacks that went in at a freight elevator, without a name. */
  put: number;
  /** SCU inside when something was last held over it. */
  used: { at: number; n: number } | null;
  just: boolean;
  /** Entered by hand, as the log never lists what is inside. */
  materials: {
    name: string;
    quality: number | null;
    amount: number;
    at: number;
  }[];
  changed: boolean;
  /** Boxes of materials in it, from the scan or from moves by hand. */
  held: {
    name: string;
    quality: number | null;
    amount: number;
    n: number;
    doubt: boolean;
  }[];
};
type Used = { bought: number; used: number; cost: number };
type Supply = {
  item: string;
  name: string;
  kind: "food" | "medical" | "ammo";
  rate: number | null;
  all: Used;
  by: Record<string, Used>;
};
type Stock = {
  mark: string;
  control: boolean;
  left: number;
  since: number;
  items: Item[];
  places: Record<string, string>;
  boxes: Box[];
  /** What the moves left in the storage of each ship. */
  ships: {
    id: string;
    name: string;
    seen: number;
    near: string | null;
    items: { name: string; n: number; at: number }[];
    /** Another ship of this kind, with its own numbers, was used since. */
    newer: boolean;
    /** What happened to a ship that could be this one. */
    doubt?: { at: number; why: string } | null;
    lost?: { at: number; why: string } | null;
    /** On its cargo grid, as the player wrote down. */
    cargo?: boolean;
  }[];
  /** The same for ships that the log says are no more. */
  gone?: Stock["ships"];
  dock: {
    /** When and where a freight elevator brought something up, until answered. */
    raised: {
      at: number;
      place: string;
      /** What the player searched for at the elevator, and what that fits. */
      sought: string;
      found: string[];
    } | null;
    /** The same for one that went down, with cargo still noted on a ship. */
    lowered: { at: number; place: string; named: string[] } | null;
    here: string;
    /** The station the player is at now. */
    at: string | null;
    ship: string | null;
    /** What the scan counted in boxes at each station. */
    cases: { place: string; name: string; n: number }[];
    places: Record<string, string>;
  };
  patch: unknown;
  supplies: {
    items: Supply[];
    patches: { version: string; from: number; to: number; hours: number }[];
  };
};
export type Lot = {
  name: string;
  quality: number | null;
  amount: number;
  loose: boolean;
  /** The Stor-All it is in, by name, and whether that may have changed. */
  box: string | null;
  doubt: boolean;
  boxes: number;
  place: string;
  at: number;
  /** The number of that Stor-All. */
  id: string | null;
  /** The player entered the quality, and whether there is less now. */
  hand: boolean;
  fell: boolean;
};
type Bench = {
  mark: string;
  stock: Lot[];
  scanned: number | null;
  control: boolean;
};

declare global {
  interface Window {
    /** public/inventory.js, shared with the iPad. */
    DoglegInventory: {
      scanner: (root: HTMLElement) => () => void;
      ask: (
        root: HTMLElement,
        patch: unknown,
        done: (code: number, value: Stock) => void
      ) => void;
      when: (at: number) => string;
      did: (move: Move) => string;
      there: (count: Item["count"]) => string;
      money: (n: number) => string;
    };
  }
}
const UNSURE = "Not saved. Check the connection.";
const key = (i: Item) => i.place + "|" + i.item;
const section = (i: Item) => i.section || "Not in the scan";
const many = (i: Item) => (i.count ? i.count.now : i.in - i.out);
/** Counted and still there. The rest is what the log saw pass by. */
const owned = (i: Item) => !!i.count && (i.count.now > 0 || i.count.unread > 0);
const touched = (i: Item) => Math.max(i.moves[0]?.at || 0, i.count?.at || 0);
const from = {
  scan: "Scanned",
  patch: "Carried over",
  you: "Counted",
  empty: "Emptied",
};
export const scu = (n: number) =>
  n.toLocaleString("en-US", { maximumFractionDigits: 3 }) + " SCU";
export const amount = (l: { loose: boolean }, n: number) =>
  l.loose ? n.toLocaleString("en-US") + "×" : scu(n);
const DAY = 86400000;
const fresh: Record<string, [string, number]> = {
  day: ["In the last day", DAY],
  week: ["In the last week", 7 * DAY],
};

/** Everything owned, on a page of its own. */
export function Items({ mock, back }: { mock: boolean; back: () => void }) {
  const { state, failed, take, send } = useStore<Stock>("/api/inventory"),
    { state: bench, send: grade } = useStore<Bench>("/api/crafting", 8000),
    // A scan is started on purpose, so the page never comes back on it.
    [tab, turn] = useKept<string>("items", "items", [
      "items",
      "materials",
      "supplies",
      "boxes",
      "ships",
    ]),
    [search, find] = useState(""),
    book = useBook(),
    [kind, sort] = useState(""),
    [size, fit] = useState(""),
    [parts, choose] = useState(anyPart),
    [place, stand] = useState(""),
    [recent, since] = useState(""),
    [show, widen] = useState("now"),
    [picked, pick] = useState(""),
    [problem, warn] = useState("");
  function open(id: string) {
    turn(id);
    for (const clear of [find, sort, fit, stand, since, pick, warn]) clear("");
    choose(anyPart);
  }
  const tabs: Tab[] = [
    { id: "items", name: "Items", count: state?.items.filter(owned).length },
    { id: "materials", name: "Materials", count: bench?.stock.length },
    { id: "supplies", name: "Supplies" },
  ];
  if (state?.boxes.length)
    tabs.push({ id: "boxes", name: "Stor-Alls", count: state.boxes.length });
  if (state?.ships.length || state?.control)
    tabs.push({ id: "ships", name: "In ships", count: state.ships.length });
  if (state?.control && offers("scan")) tabs.push({ id: "scan", name: "Scan" });
  // A tab that was kept can be gone since: the last Stor-All emptied, say.
  const gone = !!state && !tabs.some((t) => t.id === tab);
  useEffect(() => {
    if (gone) turn("items");
  }, [gone]);
  const shell = { title: "Items", mock, back, tabs, tab, open };
  if (!state)
    return (
      <Desk {...shell}>
        <p className="desk-empty" role="status">
          {failed ? "The list did not load. Trying again." : "Loading"}
        </p>
      </Desk>
    );
  if (tab === "scan")
    return (
      <Desk {...shell}>
        <Scan />
      </Desk>
    );
  const alert = <p role="alert">{problem}</p>;
  if (tab === "boxes")
    return (
      <Desk {...shell}>
        {alert}
        <Boxes
          state={state}
          names={[
            ...new Set(bench?.stock.filter((l) => !l.loose).map((l) => l.name)),
          ].sort()}
          change={async (body) => {
            const ok = await send(body, "/api/inventory/box");
            warn(
              ok
                ? ""
                : "add" in body
                  ? "Not saved. Check the material's name, the quality and the amount."
                  : UNSURE
            );
            return ok;
          }}
        />
      </Desk>
    );
  if (tab === "ships")
    return (
      <Desk {...shell}>
        {alert}
        <Ships
          state={state}
          change={async (body) =>
            warn((await send(body, "/api/inventory/box")) ? "" : UNSURE)
          }
          load={async (body) => {
            const ok = await send(body, "/api/inventory/cargo");
            warn(
              ok
                ? ""
                : "add" in body
                  ? "Not saved. Use the game's name for the cargo. Materials by the SCU can't be added here."
                  : "off" in body
                    ? "Not saved. Check how many are on the ship."
                    : UNSURE
            );
            return ok;
          }}
        />
      </Desk>
    );
  if (tab === "supplies")
    return (
      <Supplies
        shell={shell}
        data={state.supplies}
        search={search}
        find={find}
        kind={kind}
        sort={sort}
        picked={picked}
        pick={pick}
      />
    );
  if (tab === "materials")
    return (
      <Materials
        shell={shell}
        bench={bench}
        search={search}
        find={find}
        place={place}
        stand={stand}
        kind={kind}
        sort={sort}
        picked={picked}
        pick={pick}
        send={grade}
      />
    );
  const now = Date.now();
  const sheet = (i: Item) => book?.of({ name: i.name }),
    part = (i: Item) => window.DoglegParts.describe(sheet(i)),
    sized = (i: Item) => sheet(i)?.size || "";
  const text = (i: Item) =>
    [
      i.name,
      window.DoglegParts.brief(part(i)) || sheet(i)?.is,
      state.places[i.place],
      section(i),
    ].join(" ");
  // Each filter counts what the others leave.
  const fits = (i: Item, but = "") =>
    matches(text(i), search) &&
    (but === "show" || !show || owned(i)) &&
    (but === "kind" || !kind || section(i) === kind) &&
    fitsPart(part(i), parts, but) &&
    (but === "size" || !size || sized(i) === size) &&
    (but === "place" || !place || i.place === place) &&
    (but === "recent" || !recent || touched(i) > now - fresh[recent][1]);
  const rows = state.items.filter((i) => fits(i)),
    sorts = rows.some(sized),
    // Only where most of the list are weapons.
    columns = partColumns(rows, part, !!picked),
    armed =
      !columns.length &&
      rows.filter((i) => sheet(i)?.dps).length * 2 > rows.length,
    pieces = rows.reduce((sum, i) => sum + Math.max(0, many(i)), 0),
    one = state.items.find((i) => key(i) === picked);
  return (
    <Desk
      {...shell}
      rail={
        <>
          <Search
            label="Search items"
            hint="Item, type or place"
            value={search}
            set={find}
          />
          <div className="desk-filter" role="group" aria-label="Show">
            <h3>Show</h3>
            {[
              ["now", "Owned now"],
              ["", "All the log ever saw"],
            ].map(([id, name]) => (
              <button
                key={id}
                aria-pressed={show === id}
                onClick={() => widen(id)}
              >
                <span>{name}</span>
                <i>
                  {
                    state.items.filter(
                      (i) => fits(i, "show") && (!id || owned(i))
                    ).length
                  }
                </i>
              </button>
            ))}
          </div>
          <Filter
            name="Kind"
            all="Everything"
            value={kind}
            set={sort}
            options={tally(
              state.items.filter((i) => fits(i, "kind")),
              section
            )}
          />
          <PartFilters
            rows={(but) => state.items.filter((i) => fits(i, but))}
            get={part}
            value={parts}
            set={choose}
          />
          {(size || state.items.some(sized)) && (
            <Filter
              name="Size"
              all="Every size"
              value={size}
              set={fit}
              options={tally(
                state.items.filter((i) => fits(i, "size") && sized(i)),
                sized
              ).sort((a, b) => bySize(a.id) - bySize(b.id))}
            />
          )}
          <Filter
            name="Place"
            all="Every place"
            value={place}
            set={stand}
            options={tally(
              state.items.filter((i) => fits(i, "place")),
              (i) => i.place,
              (id) => state.places[id]
            )}
          />
          <Filter
            name="Changed"
            all="Any time"
            total={state.items.filter((i) => fits(i, "recent")).length}
            value={recent}
            set={since}
            options={Object.entries(fresh).map(([id, [name, span]]) => ({
              id,
              name,
              n: state.items.filter(
                (i) => fits(i, "recent") && touched(i) > now - span
              ).length,
            }))}
          />
        </>
      }
      side={
        one && (
          <Detail
            key={picked}
            item={one}
            book={book}
            state={state}
            problem={alert}
            pick={pick}
            save={async (count) => {
              const saved = await send({
                place: one.place,
                item: one.item,
                count,
              });
              warn(saved ? "" : UNSURE);
            }}
          />
        )
      }
    >
      {!one && alert}
      <Patch
        state={state}
        done={(code, value) => {
          warn(code === 200 ? "" : UNSURE);
          if (code === 200) take(value);
        }}
      />
      <p role="status">
        {state.left
          ? "Reading your old game logs, " + state.left + " to go."
          : `${rows.length.toLocaleString("en-US")} ${rows.length === 1 ? "item" : "items"}, ${pieces.toLocaleString("en-US")} pieces. Counts start from ${offers("scan") ? "the scan or " : ""}your own count and follow the moves logged since.`}
      </p>
      <Table
        label="Items"
        rows={rows}
        id={key}
        picked={picked}
        pick={(id) => {
          pick(id);
          warn("");
        }}
        first={["Last change", true]}
        empty={
          show
            ? "Nothing counted fits these filters. " +
              (offers("scan")
                ? "Open Scan to read a storage terminal, or show"
                : "Show") +
              " all the log ever saw."
            : "Nothing fits these filters."
        }
        columns={[
          {
            name: "Item",
            wide: true,
            by: (i) => i.name,
            cell: (i) => (
              <>
                {i.name}
                {sheet(i)?.is && (
                  <small>
                    {(!columns.length && window.DoglegParts.brief(part(i))) ||
                      sheet(i)!.is}
                  </small>
                )}
              </>
            ),
          },
          ...(sorts
            ? [
                {
                  name: "Size",
                  by: (i: Item) => bySize(sized(i)),
                  cell: (i: Item) => sized(i),
                },
              ]
            : []),
          ...columns,
          ...(armed
            ? [
                {
                  name: "DPS",
                  number: true,
                  by: (i: Item) => sheet(i)?.dps ?? -1,
                  cell: (i: Item) =>
                    sheet(i)?.dps?.toLocaleString("en-US", {
                      maximumFractionDigits: 0,
                    }) ?? "",
                },
                {
                  name: "Range",
                  number: true,
                  by: (i: Item) => far(sheet(i)) || -1,
                  cell: (i: Item) => metres(far(sheet(i))),
                },
              ]
            : []),
          {
            name: "There",
            number: true,
            by: many,
            cell: (i) =>
              i.count ? (
                <span className="mint">
                  {i.count.unread
                    ? i.count.now
                      ? i.count.now + "+"
                      : "?"
                    : i.count.now.toLocaleString("en-US")}
                </span>
              ) : (
                <span className="amber" title="Moves only, never counted">
                  {[i.in && "+" + i.in, i.out && "−" + i.out]
                    .filter(Boolean)
                    .join(" ")}
                </span>
              ),
          },
          // With one kind picked it would say the same in every row.
          ...(kind || columns.length
            ? []
            : [
                {
                  name: "Kind",
                  by: section,
                  cell: (i: Item) => (
                    <span className="desk-dim">{section(i)}</span>
                  ),
                },
              ]),
          {
            name: "Place",
            by: (i) => state.places[i.place],
            cell: (i) => state.places[i.place],
          },
          {
            name: "Last change",
            by: touched,
            cell: (i) => (
              <span className="desk-dim line">
                {i.moves[0] && i.moves[0].at >= (i.count?.at || 0)
                  ? window.DoglegInventory.did(i.moves[0])
                  : from[i.count!.from]}
                {", " + window.DoglegInventory.when(touched(i))}
              </span>
            ),
          },
        ]}
      />
    </Desk>
  );
}

type Shell = Omit<React.ComponentProps<typeof Desk>, "children">;

function Detail({
  item,
  book,
  state,
  problem,
  pick,
  save,
}: {
  item: Item;
  book: React.ComponentProps<typeof Facts>["book"];
  state: Stock;
  problem: React.ReactNode;
  pick: (id: string) => void;
  save: (count: number | null) => Promise<void>;
}) {
  const [typed, type] = useState(""),
    [bad, mark] = useState(false),
    [saving, wait] = useState(false),
    { when, did } = window.DoglegInventory,
    count = item.count,
    others = state.items.filter(
      (i) => i.name === item.name && i.place !== item.place
    );
  async function set(n: number | null) {
    wait(true);
    await save(n);
    wait(false);
    type("");
  }
  return (
    <>
      <h2>{item.name}</h2>
      <p>
        {section(item)} · {state.places[item.place]}
      </p>
      {problem}
      <div className="desk-big">
        {count ? (
          <>
            {count.unread && !count.now
              ? "?"
              : count.now.toLocaleString("en-US")}
            {count.unread && count.now ? "+" : ""}
            <small>there now</small>
          </>
        ) : (
          <small>Not counted. The log shows only what moved.</small>
        )}
      </div>
      {count && (
        <p style={{ marginTop: 10 }}>
          {count.from === "scan"
            ? "The scan read "
            : count.from === "you"
              ? "You counted "
              : count.from === "patch"
                ? "Carried over the patch: "
                : "Started from "}
          {count.set} {when(count.at)}. Moves since then are added and taken
          off.
          {!!count.unread &&
            " One or more stacks had a number that did not read, so there are more."}
          {count.short && " More came out than that, so the count was too low."}
        </p>
      )}
      {state.control && (
        <>
          <h3>How many are there now?</h3>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const ok = /^\d{1,6}$/.test(typed.trim());
              mark(!ok);
              if (ok) set(Number(typed));
            }}
          >
            <input
              inputMode="numeric"
              aria-label={"Count of " + item.name}
              value={typed}
              onChange={(e) => type(e.target.value)}
            />
            <button disabled={saving}>Set count</button>
            {count?.from === "you" && (
              <button type="button" disabled={saving} onClick={() => set(null)}>
                Remove count
              </button>
            )}
          </form>
          {bad && <p role="alert">Type a whole number, such as 12.</p>}
        </>
      )}
      <Facts book={book} item={{ name: item.name }} />
      {!!others.length && (
        <>
          <h3>Also at</h3>
          <ul className="desk-lines">
            {others.map((i) => (
              <li key={key(i)}>
                <button className="desk-link" onClick={() => pick(key(i))}>
                  {state.places[i.place]}
                </button>
                <span>{i.count ? i.count.now : "not counted"}</span>
              </li>
            ))}
          </ul>
        </>
      )}
      {!!item.moves.length && (
        <>
          <h3>Latest moves</h3>
          <ul className="desk-lines">
            {item.moves.map((m, n) => (
              <li key={n}>
                <span className={m.n > 0 ? "mint" : "amber"}>{did(m)}</span>
                <span className="desk-dim">{when(m.at)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </>
  );
}

/** What was read without a quality, with what the player entered for it. */
const lump = (l: Lot) => [l.name, l.place, l.id].join("|");
const open = (l: Lot) => l.hand || l.quality == null;

/** The form of public/crafting.js, as the iPad has it. */
function Grades({
  lots,
  send,
}: {
  lots: Lot[];
  send: (body: object) => Promise<boolean>;
}) {
  const root = useRef<HTMLDivElement>(null);
  // Drawn again when the lots change, but not over what is being typed.
  const drawn = JSON.stringify(lots);
  useEffect(() => {
    const box = root.current!;
    const at = document.activeElement;
    if (at?.tagName === "INPUT" && box.contains(at)) return;
    window.DoglegCrafting.grades(box, lots, (body, done) => send(body).then(done));
  }, [drawn]);
  return <div className="blueprints" ref={root} />;
}

function Materials({
  shell,
  bench,
  search,
  find,
  place,
  stand,
  kind,
  sort,
  picked,
  pick,
  send,
}: {
  shell: Shell;
  bench: Bench | null;
  search: string;
  find: (s: string) => void;
  place: string;
  stand: (s: string) => void;
  kind: string;
  sort: (s: string) => void;
  picked: string;
  pick: (id: string) => void;
  send: (body: object) => Promise<boolean>;
}) {
  const id = (l: Lot) =>
      [l.name, l.quality, l.place, l.id, l.at, l.hand].join("|"),
    all = bench?.stock || [],
    mine = all.filter((l) => open(l) && lump(l) === picked),
    grade = (l: Lot) =>
      l.quality == null
        ? "Not shown"
        : l.quality > 500
          ? "Better than stock"
          : l.quality < 500
            ? "Below stock"
            : "Stock, 500",
    fits = (l: Lot, but = "") =>
      matches(l.name + " " + l.place + " " + (l.box || ""), search) &&
      (but === "place" || !place || l.place === place) &&
      (but === "kind" || !kind || grade(l) === kind),
    rows = all.filter((l) => fits(l)),
    total = rows.reduce((sum, l) => sum + (l.loose ? 0 : l.amount), 0);
  return (
    <Desk
      {...shell}
      side={
        bench?.control && mine.length ? (
          <>
            <h2>{mine[0].name}</h2>
            <p>
              {mine[0].place}
              {mine[0].box && ", in " + mine[0].box}
            </p>
            <Grades key={picked} lots={mine} send={send} />
          </>
        ) : undefined
      }
      rail={
        <>
          <Search
            label="Search materials"
            hint="Material or place"
            value={search}
            set={find}
          />
          <Filter
            name="Quality"
            all="Any quality"
            value={kind}
            set={sort}
            options={tally(
              all.filter((l) => fits(l, "kind")),
              grade
            )}
          />
          <Filter
            name="Place"
            all="Every place"
            value={place}
            set={stand}
            options={tally(
              all.filter((l) => fits(l, "place")),
              (l) => l.place
            )}
          />
        </>
      }
    >
      <p role="status">
        {bench
          ? !offers("scan")
            ? `About ${scu(total)}, from what you entered for Stor-Alls.`
            : `About ${scu(total)}, from the last scan of Cargo and what you entered for Stor-Alls. The game log does not say what the freight elevator takes or brings, so scan again when it changed. Gems without a quality get it when you scan the Other section again, or pick one to enter it.`
          : "Loading"}
      </p>
      <Table
        label="Materials"
        rows={rows}
        id={id}
        picked={mine.length ? id(mine[0]) : ""}
        pick={(to) => {
          const lot = rows.find((l) => id(l) === to);
          pick(lot && open(lot) ? lump(lot) : "");
        }}
        first={["Material", false]}
        empty={
          offers("scan")
            ? "No materials scanned. Open Scan, and read the Cargo section at a storage terminal."
            : "No materials entered. Open a Stor-All here and say what is in it."
        }
        columns={[
          {
            name: "Material",
            wide: true,
            by: (l) => l.name + " " + (1000 - (l.quality || 0) + 1000),
            cell: (l) => <b>{l.name}</b>,
          },
          {
            name: "Quality",
            by: (l) => l.quality ?? -1,
            cell: (l) => (
              <>
                <Quality value={l.quality} />
                {l.hand && (
                  <small className={l.fell ? "amber" : "desk-dim"}>
                    {l.fell ? " by you, fewer now" : " by you"}
                  </small>
                )}
              </>
            ),
          },
          {
            name: "Amount",
            number: true,
            by: (l) => l.amount,
            cell: (l) => amount(l, l.amount),
          },
          {
            name: "Boxes",
            number: true,
            by: (l) => l.boxes,
            cell: (l) => l.boxes || "",
          },
          {
            name: "Place",
            by: (l) => l.place,
            cell: (l) => (
              <>
                {l.place}
                {l.box && (
                  <small className={l.doubt ? "amber" : ""}>
                    {" "}
                    in {l.box}
                    {l.doubt ? ", may have changed" : ""}
                  </small>
                )}
              </>
            ),
          },
          {
            name: "Read",
            by: (l) => l.at,
            cell: (l) => (
              <span className="desk-dim">{window.DoglegInventory.when(l.at)}</span>
            ),
          },
        ]}
      />
    </Desk>
  );
}

const kinds = { food: "Food and drink", medical: "Medical", ammo: "Ammo" };
const spare = (u?: Used) => (u ? Math.max(0, u.bought - u.used) : 0);
function Supplies({
  shell,
  data,
  search,
  find,
  kind,
  sort,
  picked,
  pick,
}: {
  shell: Shell;
  data: Stock["supplies"];
  search: string;
  find: (s: string) => void;
  kind: string;
  sort: (s: string) => void;
  picked: string;
  pick: (id: string) => void;
}) {
  const { money } = window.DoglegInventory,
    found = data.items.filter((i) => matches(i.name, search)),
    rows = found.filter((i) => !kind || i.kind === kind),
    one = data.items.find((i) => i.item === picked),
    cost = (u?: Used) => (u?.bought ? (u.cost / u.bought) * spare(u) : 0);
  return (
    <Desk
      {...shell}
      rail={
        <>
          <Search
            label="Search supplies"
            hint="Item"
            value={search}
            set={find}
          />
          <Filter
            name="Kind"
            all="All supplies"
            value={kind}
            set={sort}
            options={tally(
              found,
              (i) => i.kind,
              (id) => kinds[id as Supply["kind"]]
            )}
          />
        </>
      }
      side={
        <>
          {one && (
            <>
              <h2>{one.name}</h2>
              <p>
                {one.rate == null
                  ? "Too little use to suggest how many to buy."
                  : `Bring about ${Math.ceil(one.rate)} for 10 hours of play.`}
              </p>
              <h3>By patch</h3>
              <ul className="desk-lines">
                {data.patches
                  .filter((p) => one.by[p.version])
                  .map((p) => {
                    const u = one.by[p.version];
                    return (
                      <li key={p.version}>
                        <span>{p.version}</span>
                        <span>
                          bought {u.bought}
                          {u.bought ? " for " + money(u.cost) : ""}, used about{" "}
                          {u.used}
                        </span>
                      </li>
                    );
                  })}
              </ul>
            </>
          )}
          <h3>Bought but not seen used, by patch</h3>
          <ul className="desk-lines">
            {data.patches.map((p, n) => (
              <li key={p.version}>
                <span>
                  {p.version}
                  {n ? "" : ", now"}
                  <small className="desk-dim"> · {p.hours} hours</small>
                </span>
                <span>
                  {data.items.reduce((s, i) => s + spare(i.by[p.version]), 0)},
                  about{" "}
                  {money(
                    data.items.reduce((s, i) => s + cost(i.by[p.version]), 0)
                  )}
                </span>
              </li>
            ))}
          </ul>
        </>
      }
    >
      <p>
        Bought comes from the game log. Used is an estimate: what you took in
        hand or fitted, less what you put back within ten minutes. Food you eat
        where you find it and loose rounds are missed.
      </p>
      <Table
        label="Supplies"
        rows={rows}
        id={(i) => i.item}
        picked={picked}
        pick={pick}
        first={["For 10 hours", true]}
        empty="Nothing bought or used yet in this PC's game logs."
        columns={[
          { name: "Item", wide: true, by: (i) => i.name, cell: (i) => i.name },
          {
            name: "Kind",
            by: (i) => kinds[i.kind],
            cell: (i) => <span className="desk-dim">{kinds[i.kind]}</span>,
          },
          {
            name: "For 10 hours",
            number: true,
            by: (i) => i.rate ?? -1,
            cell: (i) =>
              i.rate == null ? (
                <small className="desk-dim">too little use</small>
              ) : (
                "≈" + Math.ceil(i.rate)
              ),
          },
          {
            name: "Bought",
            number: true,
            by: (i) => i.all.bought,
            cell: (i) => i.all.bought,
          },
          {
            name: "Used about",
            number: true,
            by: (i) => i.all.used,
            cell: (i) => i.all.used,
          },
          {
            name: "Spent",
            number: true,
            by: (i) => i.all.cost,
            cell: (i) => money(i.all.cost),
          },
        ]}
      />
    </Desk>
  );
}

function Load({
  dock,
  ships,
  load,
}: {
  dock: Stock["dock"];
  ships: Stock["ships"];
  load: (body: object) => Promise<boolean>;
}) {
  const { raised, cases, places } = dock,
    [from, leave] = useState(
      raised?.place || (places[dock.here] ? dock.here : cases[0]?.place || "")
    );
  return (
    <div
      role="region"
      className={"desk-card full" + (raised ? " warn" : "")}
      aria-label="Add cargo"
    >
      <h2>Add cargo</h2>
      <p className={raised ? "amber" : ""}>
        {raised
          ? "The freight elevator at " +
            places[raised.place] +
            " brought something up, " +
            window.DoglegInventory.when(raised.at) +
            ". " +
            (raised.sought
              ? "You had searched for \u201c" + raised.sought + "\u201d there. "
              : "The log does not say what. ") +
            "If it went on a ship, add it here."
          : "The log does not say what a freight elevator brings up, so add what you put on a ship here."}
      </p>
      <form
        className="desk-fill"
        onSubmit={async (e) => {
          e.preventDefault();
          const form = e.currentTarget,
            data = new FormData(form),
            add = {
              ship: data.get("ship"),
              name: data.get("name"),
              n: Number(data.get("n")),
              place: from,
            };
          if (await load({ add })) form.reset();
        }}
      >
        <Pick
          name="name"
          required
          lists={["items", "goods"]}
          pieces
          first={() =>
            cases
              .filter((c) => c.place === from)
              .map((c) => ({ name: c.name, note: c.n + " there" }))
          }
          none="Nothing has that name. Materials counted by the SCU cannot be added to a ship."
          placeholder="Cargo"
          aria-label="Cargo"
          defaultValue={raised?.found.length === 1 ? raised.found[0] : ""}
        />
        <Pick
          name="ship"
          required
          lists={["ships"]}
          first={() =>
            [...new Set([dock.ship, ...ships.map((s) => s.name)])]
              .filter((name) => !!name)
              .map((name) => ({ name: name! }))
          }
          placeholder="Ship"
          aria-label="Ship"
          defaultValue={dock.ship || ""}
        />
        <input
          name="n"
          required
          type="number"
          min={1}
          max={9999}
          placeholder="How many"
          aria-label="How many"
        />
        <select
          value={from}
          onChange={(e) => leave(e.target.value)}
          aria-label="Loaded at"
        >
          {Object.entries(places)
            .sort((a, b) => a[1].localeCompare(b[1]))
            .map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
        </select>
        <button>Add</button>
      </form>
      {raised && (
        <div className="desk-actions">
          <button onClick={() => load({ skip: raised.at })}>
            Nothing more to add
          </button>
        </div>
      )}
    </div>
  );
}

/** Cargo that goes from a ship into a station. */
function Unload({
  dock,
  ships,
  load,
}: {
  dock: Stock["dock"];
  ships: Stock["ships"];
  load: (body: object) => Promise<boolean>;
}) {
  const { lowered, places } = dock,
    rows = ships.flatMap((s) => s.items.map((i) => ({ ship: s.name, ...i }))),
    [to, land] = useState(
      lowered?.place || (dock.at && places[dock.at] ? dock.at : dock.here)
    ),
    named = lowered?.named || [];
  return (
    <div
      role="region"
      className={"desk-card full" + (lowered ? " warn" : "")}
      aria-label="Unload cargo"
    >
      <h2>Unload cargo</h2>
      <p className={lowered ? "amber" : ""}>
        {lowered
          ? "You sent the freight elevator at " +
            places[lowered.place] +
            " down, " +
            window.DoglegInventory.when(lowered.at) +
            ". " +
            (named.length
              ? "Did you unload " + named.join(", ") + "? Check how many."
              : "If cargo from a ship was on it, say how many.")
          : "Say how many went from a ship into a station, and they count there."}
      </p>
      <form
        className="desk-fill"
        onSubmit={async (e) => {
          e.preventDefault();
          const data = new FormData(e.currentTarget);
          for (const [k, r] of rows.entries()) {
            const n = Number(data.get("n" + k));
            if (
              n &&
              !(await load({
                off: {
                  ship: r.ship,
                  name: r.name,
                  n,
                  place: to,
                  at: lowered && lowered.at,
                },
              }))
            )
              return;
          }
          if (lowered) await load({ kept: lowered.at });
        }}
      >
        {rows.map((r, k) => (
          <label key={r.ship + r.name + r.n}>
            <input
              name={"n" + k}
              type="number"
              min={0}
              max={r.n}
              placeholder="0"
              defaultValue={named.includes(r.name) ? r.n : ""}
              aria-label={r.name + " from " + r.ship}
            />
            of {r.n} {r.name}, {r.ship}
          </label>
        ))}
        <select
          value={to}
          onChange={(e) => land(e.target.value)}
          aria-label="Unloaded at"
        >
          {Object.entries(places)
            .sort((a, b) => a[1].localeCompare(b[1]))
            .map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
        </select>
        <button>Unload</button>
      </form>
      {lowered && (
        <div className="desk-actions">
          <button onClick={() => load({ kept: lowered.at })}>
            Nothing unloaded
          </button>
        </div>
      )}
    </div>
  );
}

function Ships({
  state,
  change,
  load,
}: {
  state: Stock;
  change: (body: object) => void;
  load: (body: object) => Promise<boolean>;
}) {
  const { when } = window.DoglegInventory;
  return (
    <>
      <p>
        What you put in a ship&apos;s storage and did not take out again, from
        the game log, and the cargo you add here. What is inside a bag is not
        listed. Cargo comes off by itself when a contract you deliver it for is
        complete. A ship the log says was destroyed or claimed is cleared by
        itself. Where it could be another one of the same kind, the card says so
        and you decide. A reminder pops up when you get into a ship of the same
        kind, or leave the one with your gear away from a station.
        {state.control && (
          <button
            onClick={() =>
              fetch("/api/incidents", {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ op: "gear" }),
              }).catch(() => {})
            }
          >
            Show an example
          </button>
        )}
      </p>
      {!state.ships.length && (
        <p className="desk-empty">Nothing is left in a ship.</p>
      )}
      <div className="desk-cards">
        {state.control && (
          <Load
            key={state.dock.raised?.at}
            dock={state.dock}
            ships={state.ships}
            load={load}
          />
        )}
        {state.control && state.ships.some((s) => s.cargo) && (
          <Unload
            key={"off" + state.dock.lowered?.at}
            dock={state.dock}
            ships={state.ships.filter((s) => s.cargo)}
            load={load}
          />
        )}
        {state.ships.map((s) => (
          <div
            role="region"
            key={s.id}
            className="desk-card full"
            aria-label={s.name + (s.cargo ? " cargo" : "")}
          >
            <h2>
              {s.name + (s.cargo ? " cargo" : "")}
              <em>
                {s.items.length} {s.items.length === 1 ? "kind" : "kinds"}
              </em>
            </h2>
            <p>
              {s.cargo ? "loaded" : "last opened"} {when(s.seen)}
              {s.near && (s.cargo ? " at " : " near ") + s.near}
            </p>
            {s.newer && (
              <p className="amber">
                In another ship than the {s.name.split(" ")[0]} you used last.
                It is there until that ship is claimed, destroyed or disappears.
              </p>
            )}
            {s.doubt && (
              <p className="amber">
                A {s.name.split(" ")[0]} of yours {s.doubt.why}{" "}
                {when(s.doubt.at)}. The log does not say if it was this one.
              </p>
            )}
            <ul className="desk-lines">
              {s.items.map((i) => (
                <li key={i.name}>
                  <span>{i.name}</span>
                  <span className="mint">{i.n}</span>
                </li>
              ))}
            </ul>
            {state.control && s.cargo && (
              <button onClick={() => load({ back: s.name })}>
                Put back at {s.near || "the station"}
              </button>
            )}
            {state.control && (
              <button
                onClick={() => {
                  if (window.confirm("Clear what is left in " + s.name + "?"))
                    change({ id: s.id, empty: true });
                }}
              >
                Clear, it&apos;s gone
              </button>
            )}
          </div>
        ))}
      </div>
      {!!state.gone?.length && (
        <details>
          <summary>Gone with the ship · {state.gone.length}</summary>
          <ul className="desk-lines">
            {state.gone.map((s) => (
              <li key={s.id}>
                <span>
                  {s.name}, {s.lost?.why} {s.lost && when(s.lost.at)}
                </span>
                <span>{s.items.map((i) => i.n + " " + i.name).join(", ")}</span>
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

function Boxes({
  state,
  names,
  change,
}: {
  state: Stock;
  /** Materials to pick from. */
  names: string[];
  change: (body: object) => Promise<boolean>;
}) {
  const { when, did } = window.DoglegInventory;
  return (
    <>
      <p>
        What you put into and took out of each Stor-All, from the game log. A
        box starts from the last time the game showed it empty.
      </p>
      <div className="desk-cards">
        {state.boxes.map((b) => {
          const inside = state.items.filter(
              (i) => i.place === b.place && (!i.count || i.count.now)
            ),
            kinds = inside.length + b.materials.length + b.held.length,
            unsure =
              !!b.carried ||
              !!b.loaded ||
              !!b.put ||
              !!b.used ||
              b.changed ||
              (!b.empty && !!inside.length);
          return (
            <div
              role="region"
              key={b.id}
              className={
                "desk-card" + (kinds ? " full" : "") + (b.just ? " just" : "")
              }
              aria-label={b.name}
            >
              <h2>
                {b.name}
                <em>
                  {kinds
                    ? kinds +
                      (kinds === 1 ? " kind" : " kinds") +
                      (unsure ? "?" : "")
                    : b.empty && !unsure
                      ? "Empty"
                      : "Unknown"}
                </em>
              </h2>
              {b.just && <p className="mint">Opened just now</p>}
              <p>
                {b.named && b.size + " · "}
                {b.seen
                  ? "last opened " +
                    when(b.seen) +
                    (b.station ? " at " + b.station : "")
                  : "not opened yet"}
              </p>
              {b.aboard && (
                <p>
                  You last looked into it {when(b.aboard.at)} while in your{" "}
                  {b.aboard.ship}. What is in it does not count for crafting
                  until a station lists it again.
                </p>
              )}
              {!!b.put && (
                <p className="amber">
                  {b.put} {b.put === 1 ? "stack" : "stacks"} went in at a
                  freight elevator since it was last empty. The log does not say
                  what.
                </p>
              )}
              {b.carried ? (
                <p className="amber">
                  Something left this box at a freight elevator{" "}
                  {when(b.carried)}. The log does not say what, so this may show
                  too much until the game shows the box empty again.
                </p>
              ) : b.loaded && !b.put ? (
                <p className="amber">
                  A stack left the station by freight elevator {when(b.loaded)},
                  right after this box was listed there. The log does not say
                  whether it went in here.
                </p>
              ) : (
                !b.empty &&
                !!inside.length && (
                  <p>
                    The log never showed this box empty, so there may be more in
                    it.
                  </p>
                )
              )}
              {b.used && (
                <p>
                  {b.used.n.toLocaleString("en-US", {
                    maximumFractionDigits: 6,
                  })}{" "}
                  SCU in it when you last held something over it,{" "}
                  {when(b.used.at)}.
                </p>
              )}
              {b.changed && (
                <p className="amber">
                  Materials may have gone in or out since you entered these.
                </p>
              )}
              <ul className="desk-lines">
                {b.materials.map((m) => (
                  <li key={m.at}>
                    <span>
                      {m.name}
                      {m.quality != null && " " + m.quality}
                    </span>
                    <span className="mint">
                      {m.amount.toLocaleString("en-US", {
                        maximumFractionDigits: 6,
                      })}{" "}
                      SCU{" "}
                      {state.control && (
                        <button
                          className="desk-x"
                          aria-label={"Remove " + m.name}
                          onClick={() => change({ id: b.id, remove: m.at })}
                        >
                          ×
                        </button>
                      )}
                    </span>
                  </li>
                ))}
                {b.held.map((m) => (
                  <li key={m.name + m.quality}>
                    <span>
                      {m.name}
                      {m.quality != null && " " + m.quality}, {m.n}{" "}
                      {m.n === 1 ? "box" : "boxes"}
                      {m.doubt && "?"}
                    </span>
                    <span className="mint">
                      {m.amount.toLocaleString("en-US", {
                        maximumFractionDigits: 3,
                      })}{" "}
                      SCU
                    </span>
                  </li>
                ))}
                {inside.map((i) => (
                  <li key={key(i)}>
                    <span>{i.name}</span>
                    <span className="mint">
                      {i.count ? i.count.now : i.in - i.out}
                    </span>
                  </li>
                ))}
              </ul>
              {!!b.moves.length && (
                <>
                  <p>Latest moves</p>
                  <ul className="desk-lines">
                    {b.moves.slice(0, 4).map((m, n) => (
                      <li key={m.at + "-" + n}>
                        <span>{m.name}</span>
                        <span className={m.n > 0 ? "mint" : "desk-dim"}>
                          {did(m)}, {when(m.at)}
                        </span>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {state.control && (
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    const name = new FormData(e.currentTarget).get("name");
                    change({ id: b.id, name });
                  }}
                >
                  <input
                    name="name"
                    maxLength={40}
                    placeholder="Your name for it"
                    aria-label={"Name of " + b.name}
                    defaultValue={b.named ? b.name : ""}
                  />
                  <button>Save name</button>
                </form>
              )}
              {state.control && (
                <form
                  className="desk-fill"
                  onSubmit={async (e) => {
                    e.preventDefault();
                    const form = e.currentTarget,
                      data = new FormData(form),
                      quality = String(data.get("quality")).trim(),
                      add = {
                        name: data.get("material"),
                        quality: quality === "" ? null : Number(quality),
                        amount:
                          Number(data.get("amount")) * Number(data.get("unit")),
                      };
                    if (await change({ id: b.id, add })) form.reset();
                  }}
                >
                  <Pick
                    name="material"
                    required
                    lists={["goods"]}
                    first={() => names.map((name) => ({ name }))}
                    placeholder="Material inside"
                    aria-label={"Material in " + b.name}
                  />
                  <input
                    name="quality"
                    type="number"
                    min={0}
                    max={1000}
                    placeholder="Quality"
                    aria-label={"Quality in " + b.name}
                  />
                  <input
                    name="amount"
                    required
                    type="number"
                    min={0}
                    step="any"
                    placeholder="Amount"
                    aria-label={"Amount in " + b.name}
                  />
                  <select name="unit" aria-label={"Unit in " + b.name}>
                    <option value="1">SCU</option>
                    <option value="0.01">cSCU</option>
                    <option value="0.001">mSCU</option>
                    <option value="0.000001">µSCU</option>
                  </select>
                  <button>Add</button>
                </form>
              )}
              {state.control && (!!kinds || unsure) && (
                <div className="desk-actions">
                  <button
                    onClick={() =>
                      window.confirm("Start " + b.name + " from empty?") &&
                      change({ id: b.id, empty: true })
                    }
                  >
                    It's empty now
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
    </>
  );
}

function Scan() {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => window.DoglegInventory.scanner(root.current!), []);
  return (
    <div className="blueprints">
      <div ref={root} className="bp-scanner" />
    </div>
  );
}
/** After a patch: did everything move to one station, or was it wiped? */
function Patch({
  state,
  done,
}: {
  state: Stock;
  done: (code: number, value: Stock) => void;
}) {
  const root = useRef<HTMLDivElement>(null),
    latest = useRef(done),
    asked = JSON.stringify((state.control && state.patch) || null);
  latest.current = done;
  // Drawn once, so a new move does not undo what was picked.
  useEffect(() => {
    root.current!.textContent = "";
    if (asked !== "null")
      window.DoglegInventory.ask(root.current!, JSON.parse(asked), (code, value) =>
        latest.current(code, value)
      );
  }, [asked]);
  return (
    <div className="blueprints">
      <div ref={root} className={asked === "null" ? "" : "desk-ask"} />
    </div>
  );
}

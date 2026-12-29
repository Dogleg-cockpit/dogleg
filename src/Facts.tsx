import React, { useEffect, useRef, useState } from "react";
import { Filter, tally, type Column } from "./Desk";

type Fact = {
  label: string;
  value: string;
  sub?: string;
  told?: 1;
  n?: number;
  unit?: string;
  by?: string[];
};
/** What the game files say about one item. */
export type Sheet = {
  /** Such as "Heavy core" or "Assault Rifle". */
  is: string;
  /** Light, Medium or Heavy for armor, S1 and up for what goes on a mount. */
  size?: string;
  dps?: number;
  /** The effective range the game's description gives, in metres. */
  range?: number;
  /** Where a ship weapon's shot or a beam ends, in metres. */
  reach?: number;
  facts: Fact[];
};
/** A ship part in one line of a table, from public/parts.js. */
export type Part = {
  /** Such as "Laser Cannon", and the group it is in, such as "Ship weapon". */
  kind: string;
  sort: string;
  size: string;
  /** Military, Civilian, Industrial, Stealth or Competition. */
  type: string;
  grade: string;
};
type Table = {
  version: string;
  sheets: Sheet[];
  crafted: Record<string, number>;
  names: Record<string, number>;
  several: string[];
};
type Stat = {
  name: string;
  adds: boolean;
  value: number;
  low: number;
  high: number;
  best: number;
  gain: number;
  known: boolean;
};
declare global {
  interface Window {
    /** public/parts.js, shared with the iPad. */
    DoglegParts: {
      describe: (sheet?: Sheet) => Part | null;
      brief: (part: Part | null) => string;
      columns: <T>(
        rows: T[],
        get: (row: T) => Part | null,
        o: { most: number; size?: boolean; narrow?: number }
      ) => {
        name: string;
        number?: boolean;
        text: (row: T) => string;
        by: (row: T) => string | number | null;
      }[];
    };
    /** public/details.js, shared with the iPad. */
    DoglegDetails: {
      picture: (
        parent: HTMLElement,
        item: { id?: string; name: string }
      ) => () => void;
      lines: (sheet: Sheet, stats?: Stat[]) => Line[];
      few: (rows: Line[], all: boolean) => Line[];
    };
  }
}
type Line = {
  label: string;
  value: string;
  sub: string;
  told: boolean;
  changes: boolean;
  crafted: string;
  better: boolean;
  best: string;
};
/** The same as plain() in src/details.rs. */
const plain = (s: string) =>
  s
    .replace(/\[[^\]]*\]/g, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]/gu, "");
export type Book = {
  version: string;
  of: (item: { id?: string; name: string }) => Sheet | undefined;
  /** Whether only a name was known, and several items carry it. */
  several: (item: { id?: string; name: string }) => boolean;
};
let read: Promise<Book> | null = null;
async function open(): Promise<Book> {
  const r = await fetch("/api/details/table");
  if (!r.ok) throw Error();
  const table: Table = await r.json(),
    several = new Set(table.several),
    made = (id?: string) => (id == null ? undefined : table.crafted[id]);
  return {
    version: table.version,
    of: (i) => table.sheets[made(i.id) ?? table.names[plain(i.name)]],
    several: (i) => made(i.id) == null && several.has(plain(i.name)),
  };
}
/** The table comes with this build, so it is read once for all pages. */
export function useBook() {
  const [book, set] = useState<Book | null>(null);
  useEffect(() => {
    let gone = false,
      timer = 0;
    function load() {
      (read ??= open()).then(
        (b) => !gone && set(b),
        () => {
          read = null;
          if (!gone) timer = window.setTimeout(load, 3000);
        }
      );
    }
    load();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, []);
  return book;
}

/** The type, grade and main figures of ship parts, for a table that is mostly
    those. An open panel beside it leaves room for fewer. */
export function partColumns<T>(
  rows: T[],
  get: (row: T) => Part | null,
  open: boolean
): Column<T>[] {
  const room = window.innerWidth >= 1700 ? 5 : 3;
  return window.DoglegParts.columns(rows, get, {
    most: open ? room - 2 : room,
  }).map((c) => ({
    name: c.name,
    number: c.number,
    by: (r) => c.by(r) ?? "",
    cell: (r) => <span className={c.number ? "line" : ""}>{c.text(r)}</span>,
  }));
}
/** Lists on the left to pick the kind of part, its type and its grade. `rows`
    gives the rows that the other filters leave, without the one named. */
export function PartFilters<T>({
  rows,
  get,
  value,
  set,
}: {
  rows: (but: PartKey) => T[];
  get: (row: T) => Part | null;
  value: PartPick;
  set: (value: PartPick) => void;
}) {
  return (
    <>
      {(
        [
          ["sort", "Part", "Every part"],
          ["type", "Type", "Every type"],
          ["grade", "Grade", "Every grade"],
        ] as const
      ).map(([key, name, all]) => {
        const options = tally(
          rows(key).filter((r) => get(r)?.[key]),
          (r) => get(r)![key]
        );
        if (key === "grade") options.sort((a, b) => (a.id < b.id ? -1 : 1));
        return options.length || value[key] ? (
          <Filter
            key={key}
            name={name}
            all={all}
            value={value[key]}
            set={(v) => set({ ...value, [key]: v })}
            options={options}
          />
        ) : null;
      })}
    </>
  );
}
type PartKey = "sort" | "type" | "grade";
export type PartPick = Record<PartKey, string>;
export const anyPart: PartPick = { sort: "", type: "", grade: "" };
export const fitsPart = (part: Part | null, pick: PartPick, but = "") =>
  (["sort", "type", "grade"] as const).every(
    (k) => k === but || !pick[k] || part?.[k] === pick[k]
  );

export const metres = (m?: number) =>
  !m
    ? ""
    : m >= 10000
      ? Math.round(m / 100) / 10 + " km"
      : Math.round(m).toLocaleString("en-US") + " m";
const sizes = ["Light", "Medium", "Heavy"];
/** Light before heavy, and S2 before S10. */
export const bySize = (s?: string) =>
  !s ? 99 : s[0] === "S" ? 10 + Number(s.slice(1)) : sizes.indexOf(s);
/** How far a weapon is good for, by the best figure there is. */
export const far = (s?: Sheet) => s?.range || s?.reach || 0;

function Picture({ id, name }: { id?: string; name: string }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = root.current!,
      stop = window.DoglegDetails.picture(box, { id, name });
    return () => {
      stop();
      box.textContent = "";
    };
  }, [id, name]);
  return <div ref={root} />;
}

const Lines = ({ rows }: { rows: Line[] }) => (
  <ul className="desk-lines">
    {rows.map((r) => (
      <li key={r.label}>
        <span>
          {r.label}
          {r.told && " *"}
          {r.sub && <small>{r.sub}</small>}
        </span>
        <span>
          {r.value}
          {r.crafted && (
            <small
              className={
                r.better ? "mint" : / to |same/.test(r.crafted) ? "" : "amber"
              }
            >
              yours {r.crafted}
            </small>
          )}
          {r.best && <small>at best {r.best}</small>}
        </span>
      </li>
    ))}
  </ul>
);
let wide = false;
/** The figures of one item. With the stats of a craft, also what those make of
    them. */
export function Facts({
  book,
  item,
  stats,
  only,
}: {
  book: Book | null;
  item: { id?: string; name: string };
  stats?: Stat[];
  /** Just the figures that the material changes. */
  only?: boolean;
}) {
  const [all, show] = useState(wide);
  if (!book) return null;
  const sheet = book.of(item);
  if (only) {
    const rows = sheet
      ? window.DoglegDetails.lines(sheet, stats).filter((r) => r.changes)
      : [];
    return rows.length ? <Lines rows={rows} /> : null;
  }
  if (!sheet)
    return <p className="desk-dim">The game files give no figures for it.</p>;
  const rows = window.DoglegDetails.lines(sheet, stats),
    { few } = window.DoglegDetails,
    shown = few(rows, all);
  return (
    <div role="group" aria-label="Figures">
      <Picture id={item.id} name={item.name} />
      <h3>{sheet.is || "What it is"}</h3>
      <Lines rows={shown} />
      {book.several(item) && (
        <p>Several items have this name. This is the usual one.</p>
      )}
      {shown.some((r) => r.told) && (
        <p>* From the game's description, not its data.</p>
      )}
      {few(rows, false).length < rows.length && (
        <button
          type="button"
          className="desk-link"
          onClick={() => show((wide = !all))}
        >
          {all ? "Fewer figures" : "All " + rows.length + " figures"}
        </button>
      )}
    </div>
  );
}

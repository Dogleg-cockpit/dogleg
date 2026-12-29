import React, { useEffect, useRef, useState, type ReactNode } from "react";
import { PageHeader, useBack } from "./Page";
import { coarse } from "./touch";
import "./desk.css";

export type Tab = { id: string; name: string; count?: number | string };
/** A full page for the laptop: tabs on top, filters on the left, a wide table
    in the middle and what is picked on the right. */
export function Desk({
  title,
  mock,
  back,
  tabs,
  tab,
  open,
  rail,
  side,
  children,
}: {
  title: string;
  mock: boolean;
  back: () => void;
  tabs: Tab[];
  tab: string;
  open: (id: string) => void;
  rail?: ReactNode;
  side?: ReactNode;
  children: ReactNode;
}) {
  return (
    <main className="desk" aria-label={title}>
      <PageHeader title={title} mock={mock} back={back}>
        <nav className="desk-tabs" aria-label={title + " views"}>
          {tabs.map((t) => (
            <button
              key={t.id}
              aria-pressed={t.id === tab}
              onClick={() => open(t.id)}
            >
              {t.name}
              {t.count != null && <i>{t.count}</i>}
            </button>
          ))}
        </nav>
      </PageHeader>
      <div
        className={
          "desk-body" + (rail ? " railed" : "") + (side ? " sided" : "")
        }
      >
        {rail && <div className="desk-rail">{rail}</div>}
        <div className="desk-main">{children}</div>
        {side && (
          <div className="desk-side" role="region" aria-label="Details">
            {side}
          </div>
        )}
      </div>
    </main>
  );
}

/** One filter on the left: a list where one line is picked. */
export function Filter({
  name,
  all,
  value,
  set,
  options,
  total = options.reduce((sum, o) => sum + o.n, 0),
}: {
  name: string;
  /** What the first line says, which filters nothing. */
  all: string;
  value: string;
  set: (id: string) => void;
  options: { id: string; name: string; n: number }[];
  /** For options that overlap. */
  total?: number;
}) {
  return (
    <div className="desk-filter" role="group" aria-label={name}>
      <h3>{name}</h3>
      {[{ id: "", name: all, n: total }, ...options].map((o) => (
        <button
          key={o.id}
          aria-pressed={value === o.id}
          onClick={() => set(value === o.id ? "" : o.id)}
        >
          <span>{o.name}</span>
          <i>{o.n}</i>
        </button>
      ))}
    </div>
  );
}
/** How many of the rows there are of each kind, the most first. */
export function tally<T>(
  rows: T[],
  id: (row: T) => string,
  name: (id: string) => string = (id) => id
) {
  const many = new Map<string, number>();
  for (const row of rows) many.set(id(row), (many.get(id(row)) || 0) + 1);
  return [...many]
    .map(([id, n]) => ({ id, name: name(id), n }))
    .sort((a, b) => b.n - a.n || (a.name < b.name ? -1 : 1));
}

export function Search({
  label,
  hint,
  value,
  set,
}: {
  label: string;
  hint: string;
  value: string;
  set: (text: string) => void;
}) {
  return (
    <input
      className="desk-search"
      type="search"
      aria-label={label}
      placeholder={hint}
      autoComplete="off"
      // On a touch screen this would bring up the keyboard over the table.
      autoFocus={!coarse}
      value={value}
      onChange={(e) => set(e.target.value)}
    />
  );
}
const plain = (s: string) => s.toLowerCase().replace(/[^a-z0-9 ]/g, "");
/** Whether every word typed is somewhere in the text. */
export function matches(text: string, search: string) {
  const within = plain(text);
  return plain(search)
    .split(" ")
    .every((w) => within.includes(w));
}

export type Column<T> = {
  name: string;
  cell: (row: T) => ReactNode;
  /** What to sort by. A column without one does not sort. */
  by?: (row: T) => string | number;
  /** Numbers go to the right, and sort from the most first. */
  number?: boolean;
  wide?: boolean;
};
const STEP = 120;
/** Rows to sort and pick. The arrow keys walk through them. */
export function Table<T>({
  label,
  rows,
  columns,
  id,
  picked,
  pick,
  first,
  sorted: tell,
  empty,
}: {
  label: string;
  rows: T[];
  columns: Column<T>[];
  id: (row: T) => string;
  picked?: string;
  pick?: (id: string) => void;
  /** The column to sort by at first, and whether from the top down. */
  first: [string, boolean];
  /** Told what it is sorted by, for a page that opens again the same way. */
  sorted?: (by: [string, boolean]) => void;
  empty: string;
}) {
  const [[key, down], sort] = useState(first),
    [limit, more] = useState(STEP),
    body = useRef<HTMLTableSectionElement>(null);
  // Back closes the picked row's details before it leaves the page.
  useBack(!!picked && !!pick, () => pick?.(""));
  const by = columns.find((c) => c.name === key)?.by;
  const sorted = by
    ? [...rows].sort((a, b) => {
        const x = by(a),
          y = by(b);
        // Blank goes last, whichever way the column runs.
        if (x === "" || y === "") return x === y ? 0 : x === "" ? 1 : -1;
        const way =
          typeof x === "string" ? x.localeCompare(String(y)) : x - Number(y);
        return down ? -way : way;
      })
    : rows;
  const shown = sorted.slice(0, limit);
  function walk(e: React.KeyboardEvent, at: number) {
    const to =
      e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : -1;
    if (!shown[to]) return;
    e.preventDefault();
    pick?.(id(shown[to]));
    body.current
      ?.querySelectorAll<HTMLButtonElement>("button.desk-pick")
      [to]?.focus();
  }
  return (
    <>
      <table className="desk-table" aria-label={label}>
        <thead>
          <tr>
            {columns.map((c) => (
              <th
                key={c.name}
                className={(c.number ? "number" : "") + (c.wide ? " wide" : "")}
                aria-sort={
                  c.name === key ? (down ? "descending" : "ascending") : "none"
                }
              >
                {c.by ? (
                  <button
                    onClick={() => {
                      const by: [string, boolean] = [
                        c.name,
                        c.name === key ? !down : !!c.number,
                      ];
                      sort(by);
                      tell?.(by);
                    }}
                  >
                    {c.name}
                    <i>{c.name === key ? (down ? "▼" : "▲") : ""}</i>
                  </button>
                ) : (
                  c.name
                )}
              </th>
            ))}
          </tr>
        </thead>
        <tbody ref={body}>
          {shown.map((row, at) => {
            const own = id(row);
            return (
              <tr
                key={own}
                className={own === picked ? "picked" : ""}
                onClick={pick && (() => pick(own))}
              >
                {columns.map((c, n) => (
                  <td key={c.name} className={c.number ? "number" : ""}>
                    {pick && !n ? (
                      <button
                        className="desk-pick"
                        aria-pressed={own === picked}
                        onKeyDown={(e) => walk(e, at)}
                      >
                        {c.cell(row)}
                      </button>
                    ) : (
                      c.cell(row)
                    )}
                  </td>
                ))}
              </tr>
            );
          })}
        </tbody>
      </table>
      {!rows.length && <p className="desk-empty">{empty}</p>}
      {rows.length > limit && (
        <button className="desk-more" onClick={() => more(limit + STEP * 2)}>
          Show more, {rows.length - limit} left
        </button>
      )}
    </>
  );
}

/** A 0 to 1000 quality, with the line at 500 where an item is as it is sold. */
export function Quality({ value }: { value: number | null }) {
  if (value == null) return <small className="desk-dim">not shown</small>;
  return (
    <span
      className={
        "desk-quality" + (value > 500 ? " good" : value < 500 ? " poor" : "")
      }
    >
      <b>{value}</b>
      <i>
        <u style={{ width: value / 10 + "%" }} />
      </i>
    </span>
  );
}

/** An answer of the server that is asked for again and again. It sends the
    whole of it only when its mark changed. */
export function useStore<T extends { mark: string }>(
  path: string,
  every = 4000
) {
  const [state, set] = useState<T | null>(null),
    [failed, fail] = useState(false),
    [turn, step] = useState(0),
    mark = useRef("");
  function take(value: T) {
    mark.current = value.mark;
    set(value);
  }
  useEffect(() => {
    let gone = false;
    async function poll() {
      if (document.hidden && mark.current) return;
      try {
        const r = await fetch(
          path + (path.includes("?") ? "&" : "?") + "seen=" + mark.current,
          {
            cache: "no-store",
          }
        );
        if (gone) return;
        if (r.status === 200) take(await r.json());
        fail(!r.ok);
      } catch {
        if (!gone) fail(true);
      }
    }
    poll();
    const timer = window.setInterval(poll, every);
    return () => {
      gone = true;
      clearInterval(timer);
    };
  }, [path, every, turn]);
  /** Sends a change and takes what comes back. False when it was not saved. */
  async function send(body: unknown, to = path) {
    try {
      const r = await fetch(to, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!r.ok) return false;
      take(await r.json());
      return true;
    } catch {
      return false;
    }
  }
  // `again` asks at once, for a change made somewhere else.
  const again = () => step((n) => n + 1);
  return { state, failed, take, send, again };
}

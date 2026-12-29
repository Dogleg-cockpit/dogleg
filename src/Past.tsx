import React, { useState } from "react";
import { Table, useStore, type Column } from "./Desk";

type Sale = {
  at: number;
  name: string;
  kind: string;
  scu: number;
  paid: number;
  place: string;
};
type Pay = { at: number; paid: number; title: string | null };
type Answer = {
  mark: string;
  /** Old logs still to read. */
  left: number;
  since: number | null;
  sales: Sale[];
  pays: Pay[];
};
type Sum = {
  name: string;
  n: number;
  scu: number;
  paid: number;
  last: number;
};
const views = [
  ["months", "Months"],
  ["goods", "Goods"],
  ["places", "Places"],
  ["sales", "Every sale"],
  ["pays", "Contract pay"],
] as const;
type View = (typeof views)[number][0];

const whole = (n: number) => Math.round(n).toLocaleString("en-US");
const day = (at: number) =>
  new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "short" });
const time = (at: number) =>
  new Date(at).toLocaleTimeString("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
  });
const month = (at: number) =>
  new Date(at).toLocaleDateString("en-GB", { month: "long", year: "numeric" });

function sums(sales: Sale[], key: (s: Sale) => string) {
  const all = new Map<string, Sum>();
  for (const s of sales) {
    const name = key(s),
      sum = all.get(name) || { name, n: 0, scu: 0, paid: 0, last: 0 };
    sum.n++;
    sum.scu += s.scu;
    sum.paid += s.paid;
    sum.last = Math.max(sum.last, s.at);
    all.set(name, sum);
  }
  return [...all.values()];
}
const each = (r: { paid: number; scu: number }) => (r.scu ? r.paid / r.scu : 0);

function Sums({
  label,
  name,
  rows,
}: {
  label: string;
  name: string;
  rows: Sum[];
}) {
  return (
    <Table<Sum>
      key={label}
      label={label}
      rows={rows}
      id={(r) => r.name}
      first={["aUEC", true]}
      empty="No sale in the logs."
      columns={[
        { name, cell: (r) => <b>{r.name}</b>, by: (r) => r.name },
        { name: "Sales", number: true, cell: (r) => r.n, by: (r) => r.n },
        {
          name: "SCU",
          number: true,
          cell: (r) => whole(r.scu),
          by: (r) => r.scu,
        },
        {
          name: "Per SCU",
          number: true,
          cell: (r) => whole(each(r)),
          by: each,
        },
        {
          name: "aUEC",
          number: true,
          cell: (r) => whole(r.paid),
          by: (r) => r.paid,
        },
        {
          name: "Last",
          number: true,
          cell: (r) => day(r.last),
          by: (r) => r.last,
        },
      ]}
    />
  );
}

/** What the game's logs since summer say was earned. Income only: costs are
    not in them. */
export function Past() {
  const { state, failed } = useStore<Answer>("/api/past", 20000),
    [view, show] = useState<View>("months");
  if (!state)
    return (
      <p role={failed ? "alert" : "status"}>
        {failed
          ? "Past income is unavailable. This display needs a CONTROL pairing."
          : "Reading the game logs."}
      </p>
    );
  const { sales, pays } = state,
    total = (list: { paid: number }[]) => list.reduce((n, r) => n + r.paid, 0),
    named = pays.filter((p) => p.title).length,
    last = pays.length ? pays[pays.length - 1].at : 0;
  type Month = {
    at: number;
    name: string;
    sales: number;
    pays: number | null;
    n: number;
    scu: number;
  };
  const months = new Map<string, Month>();
  const of = (at: number) => {
    const name = month(at);
    let m = months.get(name);
    if (!m)
      months.set(name, (m = { at, name, sales: 0, pays: null, n: 0, scu: 0 }));
    m.at = Math.min(m.at, at);
    return m;
  };
  for (const s of sales) {
    const m = of(s.at);
    m.sales += s.paid;
    m.n++;
    m.scu += s.scu;
  }
  for (const p of pays) {
    const m = of(p.at);
    m.pays = (m.pays ?? 0) + p.paid;
  }
  const byMonth: Column<Month>[] = [
    { name: "Month", cell: (m) => <b>{m.name}</b>, by: (m) => m.at },
    { name: "Sales", number: true, cell: (m) => m.n, by: (m) => m.n },
    {
      name: "SCU",
      number: true,
      cell: (m) => whole(m.scu),
      by: (m) => m.scu,
    },
    {
      name: "Goods sold",
      number: true,
      cell: (m) => whole(m.sales),
      by: (m) => m.sales,
    },
    {
      name: "Contract pay",
      number: true,
      cell: (m) =>
        m.pays == null ? (
          <small className="desk-dim">not in the log</small>
        ) : (
          whole(m.pays)
        ),
      by: (m) => m.pays ?? 0,
    },
  ];
  return (
    <div className="sheet-cols two past">
      <div>
        <div className="earn-tiles">
          {[
            ["Goods sold", whole(total(sales)) + " aUEC"],
            [
              "Contract pay, to " + (last ? day(last) : "—"),
              whole(total(pays)) + " aUEC",
            ],
            ["Sales", whole(sales.length)],
            ["SCU sold", whole(sales.reduce((n, s) => n + s.scu, 0))],
          ].map(([k, v]) => (
            <div key={k}>
              <small>{k}</small>
              <b>{v}</b>
            </div>
          ))}
        </div>
        {state.left > 0 && (
          <p role="status">
            Still reading {state.left} older logs. The numbers grow until then.
          </p>
        )}
        <h4>Income, not profit</h4>
        <p>
          This comes from the game's own logs, back to{" "}
          {state.since ? day(state.since) : "the first one"}. They hold no costs
          for that time: no fuel, repairs, refinery fees or claims.
        </p>
        <p>
          Every sale at a commodity terminal is exact, and refused ones are left
          out. Raw ore sold at a refinery has no price in the log.
        </p>
        <p>
          The game stopped logging contract pay
          {last ? " after " + day(last) : ""}. Since then Sessions has it, from
          your balance.{" "}
          {named < pays.length &&
            named +
              " of " +
              pays.length +
              " payouts belong to one contract without doubt. The others came several at a time, so no contract is named."}
        </p>
        <p>These sales do not change your jobs or their totals.</p>
      </div>
      <div>
        <nav className="desk-tabs past-views" aria-label="Past income views">
          {views.map(([id, name]) => (
            <button
              key={id}
              aria-pressed={view === id}
              onClick={() => show(id)}
            >
              {name}
            </button>
          ))}
        </nav>
        {view === "months" && (
          <Table<Month>
            label="Income by month"
            rows={[...months.values()]}
            id={(m) => m.name}
            first={["Month", true]}
            empty="Nothing in the logs."
            columns={byMonth}
          />
        )}
        {view === "goods" && (
          <Sums
            label="Income by goods"
            name="Goods"
            rows={sums(sales, (s) => s.name)}
          />
        )}
        {view === "places" && (
          <Sums
            label="Income by place"
            name="Place"
            rows={sums(sales, (s) => s.place)}
          />
        )}
        {view === "sales" && (
          <Table<Sale & { i: number }>
            label="Every past sale"
            rows={sales.map((s, i) => ({ ...s, i }))}
            id={(s) => "" + s.i}
            first={["Sold", true]}
            empty="No sale in the logs."
            columns={[
              {
                name: "Sold",
                cell: (s) => day(s.at) + " " + time(s.at),
                by: (s) => s.at,
                number: true,
              },
              {
                name: "Goods",
                cell: (s) => <b>{s.name}</b>,
                by: (s) => s.name,
              },
              { name: "Place", cell: (s) => s.place, by: (s) => s.place },
              {
                name: "SCU",
                number: true,
                cell: (s) => s.scu,
                by: (s) => s.scu,
              },
              {
                name: "Per SCU",
                number: true,
                cell: (s) => whole(each(s)),
                by: each,
              },
              {
                name: "aUEC",
                number: true,
                cell: (s) => whole(s.paid),
                by: (s) => s.paid,
              },
            ]}
          />
        )}
        {view === "pays" && (
          <Table<Pay & { i: number }>
            label="Past contract pay"
            rows={pays.map((p, i) => ({ ...p, i }))}
            id={(p) => "" + p.i}
            first={["Paid", true]}
            empty="No payout in the logs."
            columns={[
              {
                name: "Paid",
                cell: (p) => day(p.at) + " " + time(p.at),
                by: (p) => p.at,
                number: true,
              },
              {
                name: "Contract",
                cell: (p) =>
                  p.title ? (
                    <b>{p.title}</b>
                  ) : (
                    <small className="desk-dim">several ended at once</small>
                  ),
                by: (p) => p.title || "~",
              },
              {
                name: "aUEC",
                number: true,
                cell: (p) => whole(p.paid),
                by: (p) => p.paid,
              },
            ]}
          />
        )}
      </div>
    </div>
  );
}

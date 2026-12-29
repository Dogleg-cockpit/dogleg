import React, { useState } from "react";
import type { Data } from "./app";
import { logLoads } from "./Earnings";
import { target } from "./Live";
import { Pick } from "./Pick";
export const operations = ["Auto", "Mining", "Salvage", "Hauling"] as const;
export type Mode = (typeof operations)[number];
export function activity(mode: Mode, d: Data) {
  return mode !== "Auto"
    ? mode
    : d.operator === 7
      ? "Mining"
      : d.operator === 11
        ? "Salvage"
        : "Hauling";
}
function value(n: number | null | undefined, unit: string) {
  return n == null ? "—" : n.toFixed(1) + " " + unit;
}
function flag(b: boolean | null | undefined) {
  return b == null ? "—" : b ? "On" : "Off";
}
export function Operations({
  mode,
  choose,
  d,
}: {
  mode: Mode;
  choose: (m: Mode) => void;
  d: Data;
}) {
  const name = activity(mode, d);
  const rows =
    name === "Mining"
      ? [
          ["Terrain clearance", value(d.radar, "m")],
          ["Vertical", value(d.climb, "m/s")],
          ["Cooling", flag(d.cooling)],
          ["Coupled", flag(d.coupled)],
        ]
      : name === "Salvage"
        ? [
            ["Speed", value(d.speed, "m/s")],
            ["Coupled", flag(d.coupled)],
            ["Engines", flag(d.engines)],
            ["Doors", ["—", "Open", "Closed"][d.doors ?? 0] || "—"],
          ]
        : [
            ["Destination", target(d) || "—"],
            [
              "Quantum remaining",
              value(d.distance == null ? null : d.distance / 1000, "km"),
            ],
            ["Doors", ["—", "Open", "Closed"][d.doors ?? 0] || "—"],
            ["Locks", ["—", "Unlocked", "Locked"][d.locks ?? 0] || "—"],
          ];
  return (
    <div className="ops">
      <div className="ops-tabs">
        {operations.map((m) => (
          <button
            key={m}
            aria-pressed={mode === m}
            aria-label={m + " workspace"}
            onClick={() => choose(m)}
          >
            {m}
          </button>
        ))}
      </div>
      <p>
        {name} ·{" "}
        {mode !== "Auto"
          ? "Manual view"
          : d.operator === 7 || d.operator === 11
            ? "Detected mode"
            : "Default workspace"}
      </p>
      {rows.map(([k, v]) => (
        <div key={k} className="row">
          <span>{k}</span>
          <strong>{v}</strong>
        </div>
      ))}
    </div>
  );
}
type Load = { name: string; qty: number; price: number };
type Sheet = { capacity: string; items: Load[] };
export function Manifest({ mode, store }: { mode: Mode; store: string }) {
  const [sheet, set] = useState<Sheet>(() => {
    try {
      return (
        JSON.parse(localStorage.getItem(store) || "null") || {
          capacity: "",
          items: [],
        }
      );
    } catch {
      return { capacity: "", items: [] };
    }
  });
  const [error, fail] = useState(false);
  const [logged, note] = useState("");
  const total = sheet.items.reduce((t, v) => t + v.qty, 0),
    cost = sheet.items.reduce((t, v) => t + v.qty * v.price, 0),
    cap = Number(sheet.capacity);
  const save = (s: Sheet) => {
    set(s);
    note("");
    try {
      localStorage.setItem(store, JSON.stringify(s));
      fail(false);
    } catch {
      fail(true);
    }
  };
  const material =
    mode === "Mining" ? "Ore" : mode === "Salvage" ? "Material" : "Cargo";
  return (
    <div className="manifest">
      <div className="row">
        <span>{mode} · manual SCU</span>
        <strong>
          {+total.toFixed(3)} /{" "}
          <input
            type="number"
            aria-label="Capacity SCU"
            min="0"
            placeholder="Cap"
            value={sheet.capacity}
            onChange={(e) => save({ ...sheet, capacity: e.target.value })}
          />
        </strong>
      </div>
      {cap > 0 && (
        <>
          <div className="rail">
            <div
              style={{
                width: Math.min(100, (total / cap) * 100) + "%",
                background: total > cap ? "#ff8561" : undefined,
              }}
            />
          </div>
          <p>
            {+Math.abs(cap - total).toFixed(3)} SCU{" "}
            {total > cap ? "over capacity" : "free"}
          </p>
        </>
      )}
      <div className="line-items">
        {sheet.items.map((v, i) => (
          <div key={i}>
            <span>{v.name}</span>
            <strong>{v.qty} SCU</strong>
            <span>{(v.price * v.qty).toLocaleString()} aUEC</span>
            <button
              aria-label={"Remove " + v.name}
              onClick={() =>
                save({ ...sheet, items: sheet.items.filter((_, j) => j !== i) })
              }
            >
              ×
            </button>
          </div>
        ))}
      </div>
      <form
        className="add-load"
        onSubmit={(e) => {
          e.preventDefault();
          const data = new FormData(e.currentTarget),
            name = String(data.get("material")).trim(),
            qty = Number(data.get("qty")),
            price = Number(data.get("price"));
          if (
            !name ||
            !Number.isFinite(qty) ||
            !Number.isFinite(price) ||
            qty <= 0
          )
            return;
          save({ ...sheet, items: [...sheet.items, { name, qty, price }] });
          e.currentTarget.reset();
        }}
      >
        <Pick
          name="material"
          aria-label={material}
          lists={mode === "Auto" ? ["goods", "items"] : ["goods"]}
          first={() =>
            mode === "Salvage"
              ? ["Recycled Material Composite", "Construction Materials"].map(
                  (name) => ({ name })
                )
              : []
          }
          required
          maxLength={80}
          placeholder={material}
        />
        <input
          type="number"
          name="qty"
          required
          aria-label="Quantity SCU"
          placeholder="SCU"
          step="0.001"
          min="0.001"
          max="1000000"
        />
        <input
          type="number"
          name="price"
          aria-label="Price per SCU"
          min="0"
          max="100000000"
          step="any"
          placeholder="aUEC/SCU"
        />
        <button disabled={sheet.items.length >= 100}>Add</button>
      </form>
      <div className="row">
        <span>Entered value</span>
        <strong>{cost.toLocaleString()} aUEC</strong>
      </div>
      <button
        type="button"
        className="log-sheet"
        disabled={!sheet.items.length || logged === "Added to session"}
        title="Copy this sheet to the session earnings report"
        onClick={() =>
          logLoads(
            sheet.items.map((v) => ({
              work: mode === "Auto" ? "Hauling" : mode,
              name: v.name,
              scu: v.qty,
              value: v.qty * v.price,
            }))
          ).then(
            () => note("Added to session"),
            (e) => note((e as Error).message)
          )
        }
      >
        {logged || "Add to session earnings"}
      </button>
      <p>
        {error
          ? "Browser storage unavailable"
          : "Manual entries · saved on this browser per model"}
      </p>
    </div>
  );
}

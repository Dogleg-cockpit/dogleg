import React, { useEffect, useRef, useState } from "react";
import "./panels.css";
import { Icon, type IconName } from "./Icons";

type Size = { width?: number; height?: number };
export type Prefs = {
  order: number[];
  hidden: number[];
  sizes: Record<number, Size>;
};
type Props = {
  storage: string;
  initial?: Prefs;
  scoped: boolean;
  dirty: () => void;
  controls: (prefs: Prefs) => React.ReactNode;
  title: string;
  ids: number[];
  names: string[];
  icons: IconName[];
  widths: number[];
  editing: boolean;
  details: React.ReactNode;
  badge?: React.ReactNode;
  children: (id: number) => React.ReactNode;
};
type Gesture = {
  id: number;
  pointer: number;
  x: number;
  y: number;
  width: number;
  height: number;
  resize: boolean;
  step: number;
};
const clamp = (n: number, min: number, max: number) =>
  Math.max(min, Math.min(n, max));
function load(storage: string, ids: number[], initial?: Prefs): Prefs {
  const prefs: Prefs = { order: ids, hidden: [], sizes: {} };
  try {
    const saved =
      initial ||
      JSON.parse(localStorage.getItem("panels." + storage) || "null");
    // A saved order may name a panel that has since been retired. Drop it
    // and keep the rest of the arrangement.
    const order: number[] = (
      Array.isArray(saved?.order) ? (saved.order as number[]) : []
    ).filter((id) => ids.includes(id));
    const hidden =
      saved?.hidden ||
      JSON.parse(localStorage.getItem("hide" + storage) || "[]");
    if (order.length && new Set(order).size === order.length) {
      // A panel added since the arrangement was saved goes where the default
      // order has it: right after the panel it follows there.
      for (const id of ids) {
        if (order.includes(id)) continue;
        const before = ids.slice(0, ids.indexOf(id)).reverse(),
          anchor = before.find((x) => order.includes(x));
        order.splice(anchor == null ? 0 : order.indexOf(anchor) + 1, 0, id);
      }
      prefs.order = order;
    }
    if (Array.isArray(hidden) && ids.some((id) => !hidden.includes(id)))
      prefs.hidden = ids.filter((id) => hidden.includes(id));
    for (const id of ids) {
      const size = saved?.sizes?.[id];
      if (!size) continue;
      const clean: Size = {};
      if (Number.isInteger(size.width)) clean.width = clamp(size.width, 3, 12);
      if (Number.isInteger(size.height))
        clean.height = clamp(size.height, 156, 960);
      prefs.sizes[id] = clean;
    }
  } catch {}
  return prefs;
}
// Preserve explicit widths and reading order. Automatic panels share unused space.
function fit(
  ids: number[],
  defaults: number[],
  sizes: Record<number, Size>,
  minimum: number
) {
  const columns: Record<number, number> = {};
  let remaining = 12,
    flexible: number[] = [];
  function finishRow() {
    for (let i = 0; i < remaining && flexible.length; i++)
      columns[flexible[i % flexible.length]]++;
    flexible = [];
    remaining = 12;
  }
  for (const id of ids) {
    const fixed = sizes[id]?.width;
    let width = Math.max(minimum, fixed ?? defaults[id]);
    if (width > remaining) {
      if (!fixed && remaining >= minimum && defaults[id] !== 12)
        width = remaining;
      else finishRow();
    }
    columns[id] = width;
    if (!fixed) flexible.push(id);
    remaining -= width;
  }
  finishRow();
  return columns;
}
export function PanelBoard({
  storage,
  initial,
  scoped,
  dirty,
  controls,
  title,
  ids,
  names,
  icons,
  widths,
  editing,
  details,
  badge,
  children,
}: Props) {
  const [prefs, setPrefs] = useState(() => load(storage, ids, initial));
  const [error, setError] = useState(false);
  const grid = useRef<HTMLDivElement>(null);
  const gesture = useRef<Gesture | null>(null);
  const [preview, setPreview] = useState<{ id: number; size: Size } | null>(
    null
  );
  const [drag, setDrag] = useState<{
    id: number;
    over?: number;
    x: number;
    y: number;
  } | null>(null);
  const visible = prefs.order.filter((id) => !prefs.hidden.includes(id));
  const sizes = preview
    ? { ...prefs.sizes, [preview.id]: preview.size }
    : prefs.sizes;
  const wide = fit(visible, widths, sizes, 3),
    medium = fit(visible, widths, sizes, 6);
  const [screen, setScreen] = useState(innerWidth);
  useEffect(() => {
    const update = () => {
      cancel();
      setScreen(innerWidth);
    };
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, []);
  const span = (id: number) =>
    screen <= 680 ? 12 : screen <= 1120 ? medium[id] : wide[id];
  function swap() {
    const alternate = storage + ".alternate";
    const other = load(alternate, ids);
    try {
      localStorage.setItem("panels." + alternate, JSON.stringify(prefs));
      save(other);
    } catch {
      setError(true);
    }
  }
  function save(next: Prefs) {
    setPrefs(next);
    if (scoped) {
      dirty();
      return;
    }
    try {
      localStorage.setItem("panels." + storage, JSON.stringify(next));
      setError(false);
    } catch {
      setError(true);
    }
  }
  function cancel() {
    gesture.current = null;
    setDrag(null);
    setPreview(null);
  }
  useEffect(() => {
    cancel();
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") cancel();
    };
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", escape);
    return () => {
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", escape);
    };
  }, [editing]);
  function reorder(id: number, target?: number) {
    if (target == null || target === id) return;
    const order = [...prefs.order],
      to = order.indexOf(target);
    order.splice(order.indexOf(id), 1);
    order.splice(to, 0, id);
    save({ ...prefs, order });
  }
  function resize(id: number, size: Size) {
    save({ ...prefs, sizes: { ...prefs.sizes, [id]: size } });
  }
  function start(e: React.PointerEvent, id: number, resizing: boolean) {
    if (!editing || !e.isPrimary || e.button !== 0 || !grid.current) return;
    e.preventDefault();
    const panel = e.currentTarget.closest("section")!.getBoundingClientRect();
    const gap = parseFloat(getComputedStyle(grid.current).columnGap);
    const step = (grid.current.clientWidth + gap) / 12;
    gesture.current = {
      id,
      pointer: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      width: Math.round((panel.width + gap) / step),
      height: panel.height,
      step,
      resize: resizing,
    };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function move(e: React.PointerEvent) {
    const g = gesture.current;
    if (!g || g.pointer !== e.pointerId) return;
    const dx = e.clientX - g.x,
      dy = e.clientY - g.y;
    if (g.resize) {
      const size = { ...prefs.sizes[g.id] };
      if (Math.abs(dx) >= g.step / 2 && innerWidth > 680)
        size.width = clamp(
          g.width + Math.round(dx / g.step),
          innerWidth <= 1120 ? 6 : 3,
          12
        );
      if (Math.abs(dy) > 5)
        size.height = clamp(Math.round((g.height + dy) / 8) * 8, 156, 960);
      setPreview({ id: g.id, size });
    } else if (drag || Math.hypot(dx, dy) > 5) {
      const target = document
        .elementFromPoint(e.clientX, e.clientY)
        ?.closest<HTMLElement>("[data-panel]");
      setDrag({
        id: g.id,
        over: target ? Number(target.dataset.panel) : undefined,
        x: e.clientX,
        y: e.clientY,
      });
    }
  }
  function end(e: React.PointerEvent) {
    const g = gesture.current;
    if (!g || g.pointer !== e.pointerId) return;
    if (g.resize && preview) resize(g.id, preview.size);
    else if (drag) reorder(g.id, drag.over);
    cancel();
  }
  function keyboard(e: React.KeyboardEvent, id: number, sizing: boolean) {
    if (!e.key.startsWith("Arrow")) return;
    e.preventDefault();
    const delta = e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 1;
    if (!sizing) return reorder(id, visible[visible.indexOf(id) + delta]);
    const size = { ...prefs.sizes[id] };
    if (e.key === "ArrowLeft" || e.key === "ArrowRight")
      size.width = clamp(span(id) + delta, innerWidth <= 1120 ? 6 : 3, 12);
    else
      size.height = clamp(
        (size.height ?? e.currentTarget.closest("section")!.clientHeight) +
          delta * 24,
        156,
        960
      );
    resize(id, size);
  }
  return (
    <>
      {editing && (
        <section className="options panel-options">
          {controls(prefs)}
          <div className="panel-intro">
            <strong>{title} panels</strong>
            <span>
              Drag a title to reorder. Drag the bottom-right corner to resize.
              Double-click the corner for automatic sizing.
            </span>
            <button
              onClick={() => {
                if (
                  confirm(
                    "Restore default order, sizes and visibility for " +
                      title +
                      "?"
                  )
                )
                  save({ order: ids, hidden: [], sizes: {} });
              }}
            >
              Reset layout
            </button>
          </div>
          <div className="panel-picks">
            {!scoped && storage.startsWith("Flight") && (
              <button
                onClick={swap}
                title="Switch between two saved panel arrangements. The second starts with the new defaults."
              >
                Swap layout
              </button>
            )}
            {prefs.order.map((id) => (
              <button
                key={id}
                aria-pressed={visible.includes(id)}
                disabled={visible.length === 1 && visible[0] === id}
                onClick={() =>
                  save({
                    ...prefs,
                    hidden: visible.includes(id)
                      ? prefs.hidden.concat(id)
                      : prefs.hidden.filter((n) => n !== id),
                  })
                }
              >
                {names[id]}
              </button>
            ))}
          </div>
          {error && (
            <p role="alert">
              Browser storage unavailable. Changes last until reload.
            </p>
          )}
          {details}
        </section>
      )}
      <div
        ref={grid}
        className={"grid panel-board" + (editing ? " arranging" : "")}
        onPointerMove={move}
        onPointerUp={end}
        onPointerCancel={cancel}
        onLostPointerCapture={cancel}
      >
        {visible.map((id) => {
          const size = sizes[id] || {};
          const cols = span(id);
          const style = {
            gridColumn: "span " + cols,
            height: size.height,
          } as React.CSSProperties;
          return (
            <section
              data-panel={id}
              key={id}
              style={style}
              className={
                "panel p" +
                id +
                (size.height ? " sized" : "") +
                (drag?.id === id
                  ? " lifting"
                  : drag?.over === id
                    ? " receiving"
                    : "") +
                (preview?.id === id ? " sizing" : "")
              }
            >
              {(editing || id !== 9) && (
                <h2>
                  {editing ? (
                    <button
                      className="panel-grip"
                      aria-label={"Move " + names[id]}
                      title="Drag or use arrow keys to move"
                      onPointerDown={(e) => start(e, id, false)}
                      onKeyDown={(e) => keyboard(e, id, false)}
                    >
                      <span aria-hidden="true">⠿</span> {names[id]}
                    </button>
                  ) : (
                    <>
                      <Icon name={icons[id]} />
                      {names[id]}
                    </>
                  )}
                  {editing ? (
                    <span className="dimensions">
                      {cols}/12 · {size.height ? size.height + "px" : "auto"}
                    </span>
                  ) : id === 1 ? (
                    badge
                  ) : null}
                </h2>
              )}
              <div className="panel-body">
                {editing && id === 9 ? (
                  <div className="deck-placeholder">
                    Controls paused while arranging panels
                  </div>
                ) : (
                  children(id)
                )}
              </div>
              {editing && (
                <button
                  className="panel-resize"
                  aria-label={"Resize " + names[id]}
                  title="Drag or use arrows to resize. Double-click to reset."
                  onDoubleClick={() => resize(id, {})}
                  onPointerDown={(e) => start(e, id, true)}
                  onKeyDown={(e) => keyboard(e, id, true)}
                >
                  ◢
                </button>
              )}
            </section>
          );
        })}
      </div>
      {drag && (
        <div
          className="panel-ghost"
          style={{
            left: Math.min(drag.x + 14, innerWidth - 190),
            top: drag.y + 14,
          }}
        >
          {names[drag.id]}
        </div>
      )}
    </>
  );
}

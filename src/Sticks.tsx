import React, { useMemo, useState } from "react";

export type Use = {
  map: string;
  group: string;
  id: string;
  label: string;
  press: string;
  /** Keys held with the control, as the game spells them: "lshift". */
  mods: string;
  with: string;
  from: "you" | "game";
};
type Spot = {
  key: string;
  name: string;
  input: string;
  text: string;
  uses: Use[];
  /** What the stick itself or the camera helper does with it. */
  notes: Record<string, string>;
};
type Cluster = {
  id: string;
  name: string;
  title: string;
  kind: "hat" | "buttons";
  controls: Spot[];
};
export type Stick = {
  id: string;
  name: string;
  hid: string | null;
  title: string;
  grip: string | null;
  hand: "left" | "right" | null;
  drawn: boolean;
  clusters: Cluster[];
  other: { input: string; text: string; uses: Use[] }[];
  count: number;
};
type Mode = {
  id: string;
  label: string;
  maps: string[];
  under: string[];
  notes: string | null;
};
export type Reference = { modes: Mode[]; sticks: Stick[] };
type Layer = "both" | "plain" | "shift";

const SHIFT = "lshift";
/** The actions one control has in a mode, for one set of held keys. */
function pick(uses: Use[], mode: Mode | undefined, mods: string) {
  const layer = uses.filter((u) => u.mods === mods);
  if (!mode) return layer;
  const own = layer.filter((u) => mode.maps.includes(u.map));
  return own.length ? own : layer.filter((u) => mode.under.includes(u.map));
}
const others = (uses: Use[]) =>
  Array.from(new Set(uses.map((u) => u.mods))).filter((m) => m && m !== SHIFT);

/** Where each control group sits on the drawing, for a right-hand grip. */
const spots: Record<string, [number, number]> = {
  a1: [66, 70],
  a2: [97, 54],
  a3: [92, 90],
  a4: [124, 72],
  b1: [58, 112],
  rapid: [146, 118],
  trigger: [141, 148],
  c1: [66, 158],
  d1: [134, 214],
  sw1: [38, 356],
  base: [100, 386],
  en1: [164, 356],
  axes: [100, 306],
};
/** A plain drawing of a grip on its base. It only shows where a group is. */
function Grip({
  stick,
  hot,
  held,
  point,
}: {
  stick: Stick;
  hot: string;
  held: Set<string>;
  point: (id: string) => void;
}) {
  const flip = stick.hand === "left";
  const x = (v: number) => (flip ? 200 - v : v);
  return (
    <svg
      className="grip"
      viewBox="0 0 200 420"
      role="img"
      aria-label={stick.title + ", where each control group sits"}
    >
      <g transform={flip ? "translate(200 0) scale(-1 1)" : undefined}>
        <path
          className="grip-base"
          d="M22 340h156l8 14v46a8 8 0 0 1-8 8H22a8 8 0 0 1-8-8v-46z"
        />
        <path className="grip-boot" d="M62 340l14-44h48l14 44z" />
        <path
          className="grip-body"
          d="M78 298c-4-40-8-78-10-104-16-8-28-28-30-54-3-40 14-78 46-92 28-12 62-4 76 22 8 15 8 34 2 50l-10 14c8 10 6 26-6 34 6 30 4 62-2 94l-4 36z"
        />
        <path className="grip-trigger" d="M146 132c12 6 16 22 8 34l-12-4z" />
        <path className="grip-line" d="M70 196c22 10 50 8 70-6" />
      </g>
      {stick.clusters.map((c) => {
        const at = spots[c.id];
        if (!at) return null;
        const on = c.controls.some((k) => held.has(k.input));
        return (
          <g
            key={c.id}
            className={
              "grip-spot" + (hot === c.id ? " hot" : "") + (on ? " down" : "")
            }
            onMouseEnter={() => point(c.id)}
            onMouseLeave={() => point("")}
            onClick={() => point(c.id)}
          >
            <circle cx={x(at[0])} cy={at[1]} r="13" />
            <text x={x(at[0])} y={at[1] + 4}>
              {c.name}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
/** A hat's five positions, with the one this row is about lit. */
function Way({ kind, at }: { kind: Cluster["kind"]; at: string }) {
  if (kind !== "hat") return <i className="way dot" aria-hidden />;
  return (
    <i className={"way hat " + at} aria-hidden>
      <b />
      <b />
      <b />
      <b />
      <b />
    </i>
  );
}
function Line({
  uses,
  all,
  tone,
  lead,
}: {
  uses: Use[];
  all: boolean;
  tone: string;
  lead?: string;
}) {
  if (!uses.length) return null;
  const shown = all ? uses : uses.slice(0, 2);
  return (
    <span
      className={"stick-line " + tone}
      title={uses.map((u) => u.group + ": " + u.label).join("\n")}
    >
      {lead && <b>{lead}</b>}
      {shown.map((u, i) => (
        <span key={u.map + u.id}>
          {i > 0 && <i> · </i>}
          {u.label}
          {all && <small>{u.group}</small>}
          {u.from === "game" && <small>game default</small>}
        </span>
      ))}
      {uses.length > shown.length && <em>+{uses.length - shown.length}</em>}
    </span>
  );
}

export default function Sticks({
  reference,
  whole,
  down,
  present,
  pick: jump,
}: {
  reference: Reference;
  /** Whether the game's own bindings are known, beside the player's. */
  whole: boolean;
  /** Inputs held right now, by stick. Empty away from the gaming PC. */
  down: Record<string, string[]>;
  present: (hid: string | null) => boolean | undefined;
  /** Open the full list on one input. */
  pick: (stick: Stick, input: string) => void;
}) {
  // Until a mode is chosen, the first one. "" is every mode at once.
  const [chosen, setMode] = useState<string>(),
    [layer, setLayer] = useState<Layer>("both"),
    // Only the controls that do something in this mode and layer.
    [lean, trim] = useState(false),
    [hot, point] = useState("");
  const modeId = chosen ?? reference.modes[0]?.id ?? "";
  const mode = reference.modes.find((m) => m.id === modeId);
  const noteKind = mode?.notes || "";
  const shifted = useMemo(
    () =>
      reference.sticks.some((s) =>
        s.clusters.some((c) =>
          c.controls.some((k) => k.uses.some((u) => u.mods === SHIFT)),
        ),
      ),
    [reference],
  );
  const row = (
    stick: Stick,
    kind: Cluster["kind"],
    k: Spot | Stick["other"][0],
  ) => {
    const spot = k as Spot;
    const notes = spot.notes || {};
    const helper = noteKind ? notes[noteKind] : "";
    // A device with no drawing has too little on it to split by mode.
    const m = stick.drawn ? mode : undefined;
    const plain = helper ? [] : pick(k.uses, m, "");
    const shift = pick(k.uses, m, SHIFT);
    const extra = others(k.uses).map((held) => pick(k.uses, m, held));
    const showPlain = layer !== "shift",
      showShift = layer !== "plain";
    const any =
      (showPlain && (plain.length || helper || notes.fixed)) ||
      (showShift && shift.length) ||
      extra.some((e) => e.length);
    const free = !k.uses.length && !Object.keys(notes).length;
    const held = !!stick.hid && (down[stick.hid] || []).indexOf(k.input) >= 0;
    if (lean && !any) return null;
    return (
      <button
        key={k.input}
        className={"stick-row" + (held ? " down" : "") + (any ? "" : " empty")}
        data-input={k.input}
        disabled={!stick.hid || !k.uses.length}
        title={k.text + (k.uses.length ? " · open in the full list" : "")}
        onClick={() => jump(stick, k.input)}
      >
        <Way kind={kind} at={spot.key || ""} />
        <span className="stick-name">{spot.name || k.text}</span>
        <span className="stick-lines">
          {showPlain && helper && (
            <span className="stick-line helper">{helper}</span>
          )}
          {showPlain && <Line uses={plain} all={!m} tone="plain" />}
          {showShift && (
            <Line uses={shift} all={!m} tone="shift" lead="Shift" />
          )}
          {extra.map(
            (e) =>
              e.length > 0 && (
                <Line
                  key={e[0].mods}
                  uses={e}
                  all={!m}
                  tone="shift"
                  lead={e[0].with}
                />
              ),
          )}
          {showPlain && notes.fixed && (
            <span className="stick-line fixed">{notes.fixed}</span>
          )}
          {!any && (
            <span className="stick-line none">
              {free
                ? whole
                  ? "Free"
                  : "Not changed"
                : k.uses.length
                  ? "Not in this mode"
                  : "Camera helper only"}
            </span>
          )}
        </span>
      </button>
    );
  };
  const half = (stick: Stick, side: number) => {
    // The groups a thumb reaches go to one side, trigger and base to the other.
    const order = [
      ["a1", "a2", "a3", "c1"],
      ["a4", "b1", "rapid", "trigger", "d1", "base", "en1", "sw1", "axes"],
    ][side];
    return order
      .map((id) => stick.clusters.find((c) => c.id === id))
      .concat(
        side
          ? stick.clusters.filter(
              (c) =>
                !/^(a[1-4]|b1|c1|d1|rapid|trigger|base|sw1|en1|axes)$/.test(
                  c.id,
                ),
            )
          : [],
      )
      .filter((c): c is Cluster => !!c);
  };
  const cluster = (stick: Stick, c: Cluster) => {
    const rows = c.controls.map((k) => row(stick, c.kind, k));
    if (lean && !rows.some(Boolean)) return null;
    return (
      <section
        key={c.id}
        className={"stick-group" + (hot === c.id ? " hot" : "")}
        data-group={c.id}
        onMouseEnter={() => point(c.id)}
        onMouseLeave={() => point("")}
        onClick={() => point(c.id)}
      >
        <h4>
          <b>{c.name}</b>
          {c.title}
        </h4>
        {rows}
      </section>
    );
  };
  // The left stick on the left, as on the desk.
  const sticks = reference.sticks
    .slice()
    .sort(
      (a, b) =>
        Number(!a.drawn) - Number(!b.drawn) ||
        Number(a.hand !== "left") - Number(b.hand !== "left"),
    );
  const fixed = sticks.some((s) =>
    s.clusters.some((c) => c.controls.some((k) => k.notes.fixed)),
  );
  if (!sticks.length)
    return (
      <p className="bind-note">
        No stick is in your saved bindings. One that you use in the game shows
        here after you change a binding on it.
      </p>
    );
  return (
    <div className="sticks">
      <div className="stick-tools">
        <div role="group" aria-label="Mode">
          {reference.modes.map((m) => (
            <button
              key={m.id}
              aria-pressed={modeId === m.id}
              onClick={() => setMode(m.id)}
            >
              {m.label}
            </button>
          ))}
          <button aria-pressed={!mode} onClick={() => setMode("")}>
            Every mode
          </button>
        </div>
        {shifted && (
          <div role="group" aria-label="Layer">
            {(
              [
                ["both", "Plain and Shift"],
                ["plain", "Plain only"],
                ["shift", "Shift only"],
              ] as [Layer, string][]
            ).map(([id, label]) => (
              <button
                key={id}
                aria-pressed={layer === id}
                onClick={() => setLayer(id)}
              >
                {label}
              </button>
            ))}
          </div>
        )}
        <div role="group" aria-label="Show">
          <button
            aria-pressed={lean}
            title="Hide the controls that do nothing in this mode and layer"
            onClick={() => trim(!lean)}
          >
            In use only
          </button>
        </div>
        <p className="stick-key">
          {shifted && (
            <span className="stick-line shift">
              <b>Shift</b>needs Left Shift held
            </span>
          )}
          {fixed && (
            <span className="stick-line fixed">done by the stick itself</span>
          )}
          {noteKind && (
            <span className="stick-line helper">done by the camera helper</span>
          )}
        </p>
      </div>
      {noteKind && (
        <p className="bind-note">
          The camera lines come from your stick setup notes, not from the game
          files. Everything else on this page is read live from the game.
        </p>
      )}
      {!whole && sticks.some((s) => s.drawn) && (
        <p className="bind-note">
          The drawings show a VKB Gladiator EVO with the SCG Premium grip. If
          yours has another grip or changed button numbers, go by{" "}
          <b>All actions</b>.
        </p>
      )}
      <div className="stick-plates">
        {sticks.map((s) => {
          const here = present(s.hid);
          const held = new Set((s.hid && down[s.hid]) || []);
          const loose = s.other.map((k) => row(s, "buttons", k));
          return (
            <article
              key={s.id}
              className={"stick-plate" + (s.drawn ? "" : " loose")}
              data-stick={s.id}
            >
              <header>
                <h3>
                  {s.title}
                  <small>
                    {s.id.toUpperCase()} · {s.name}
                    {s.grip ? " · " + s.grip : ""}
                  </small>
                </h3>
                {here !== undefined && s.hid && (
                  <em className={here ? "in" : "out"}>
                    {here ? "Connected" : "Not connected"}
                  </em>
                )}
                <span>
                  {s.count} {s.count === 1 ? "binding" : "bindings"}
                </span>
              </header>
              {s.drawn && (
                <div className="stick-face">
                  <div>{half(s, 0).map((c) => cluster(s, c))}</div>
                  <Grip stick={s} hot={hot} held={held} point={point} />
                  <div>{half(s, 1).map((c) => cluster(s, c))}</div>
                </div>
              )}
              {loose.some(Boolean) && (
                <section className="stick-group other">
                  <h4>
                    {s.drawn
                      ? "Bound, but not on the drawing"
                      : s.hid || !whole
                        ? "Bound inputs"
                        : "The game's stock stick bindings"}
                  </h4>
                  {loose}
                </section>
              )}
              {!s.drawn && !s.other.length && (
                <p className="bind-note">Nothing in the game is bound to it.</p>
              )}
            </article>
          );
        })}
      </div>
    </div>
  );
}

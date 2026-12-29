import React, { useEffect, useMemo, useState } from "react";
import { useFinder, type Found } from "./finder";
import Sticks, { type Reference } from "./Sticks";
import Safety from "./Safety";
import { offers, PageHeader, useKept } from "./Page";
import "./bindings.css";

type Input = { device?: string; input: string; text: string };
type Cell = { from: "you" | "game" | "cleared"; inputs?: Input[] };
type Kind = "kb" | "mo" | "js" | "gp";
type Action = {
  id: string;
  label: string;
  mode: string;
  unbound: boolean;
  /**
   * `via`: empty itself, and another row of the same control does its job.
   * `lost`: the player cleared it and nothing else does. `pad`: gamepad only.
   */
  status?: "bound" | "via" | "lost" | "pad" | "none";
  via?: { id: string; label: string; text: string }[];
} & Partial<Record<Kind, Cell>>;
type Group = { id: string; label: string; actions: Action[] };
type Device = { id: string; kind: Kind; name: string; hid?: string | null };
type Control = {
  id: string;
  label: string;
  group: string;
  map: string;
  press: string;
  on: boolean;
  ready?: boolean;
  keys?: string;
  reason?: string;
};
type Book = {
  profile: boolean;
  defaults: boolean;
  devices: Device[];
  groups: Group[];
  reference?: Reference;
  bridge: { mode: "off" | "simulated" | "live"; controls: Control[] };
};
type Filter =
  "all" | "sticks" | "unbound" | "lost" | "changed" | "clash" | "dash";
type Tab = "sticks" | "actions" | "dash" | "safety";
const tabs = (
  [
    ["sticks", "Sticks"],
    ["actions", "All actions"],
    ["dash", "Dash presses"],
    ["safety", "Safety net"],
  ] as [Tab, string][]
).filter(([id]) => id !== "dash" || offers("keys"));

const columns: [Kind, string][] = [
  ["kb", "Keyboard"],
  ["mo", "Mouse"],
  ["js", "Stick"],
  ["gp", "Gamepad"],
];
const filters = (
  [
    ["all", "All"],
    ["sticks", "On your sticks"],
    ["changed", "Changed by you"],
    ["lost", "Cleared by you"],
    ["unbound", "No binding"],
    ["clash", "Shared inputs"],
    ["dash", "Dash keys"],
  ] as [Filter, string][]
).filter(([id]) => id !== "dash" || offers("keys"));
const changed = (a: Action) =>
  columns.some(([k]) => a[k] && a[k]!.from !== "game");
const onStick = (a: Action) => a.js?.from === "you" && !!a.js.inputs?.length;
/** Nothing at all, on any device the player uses. */
const none = (a: Action) => (a.status ? a.status === "none" : a.unbound);
const tag = (device?: string) => (device || "").toUpperCase();
/** One input on one device, whatever order the file lists its modifiers in. */
const slot = (kind: Kind, i: Input) =>
  (i.device || kind + "1") + "|" + i.input.split("+").sort().join("+");
type Use = { g: Group; a: Action; mine: boolean };
type Shared = { text: string; with: Use[]; clash: boolean };
/**
 * Inputs that do more than one thing, where at least one of them is the
 * player's own binding. Two actions of one section with the same kind of press
 * fire together, which is a clash. Others share an input by design, such as a
 * trigger that fires guns in one mode and the mining laser in another.
 */
function sharing(groups: Group[]) {
  const uses = new Map<string, { text: string; list: Use[] }>();
  for (const g of groups)
    for (const a of g.actions)
      for (const [k] of columns)
        for (const i of a[k]?.inputs || []) {
          const key = slot(k, i),
            entry = uses.get(key) || { text: "", list: [] };
          entry.text =
            (k === "js" ? tag(i.device || "js1") + " " : "") + i.text;
          entry.list.push({ g, a, mine: a[k]!.from === "you" });
          uses.set(key, entry);
        }
  const out = new Map<Action, Shared[]>();
  uses.forEach(({ text, list }) => {
    if (list.length < 2 || !list.some((u) => u.mine)) return;
    for (const u of list) {
      const rest = list.filter((x) => x.a !== u.a);
      if (!rest.length) continue;
      const clash = rest.some(
        (x) => x.g.id === u.g.id && x.a.mode === u.a.mode,
      );
      out.set(u.a, (out.get(u.a) || []).concat({ text, with: rest, clash }));
    }
  });
  return out;
}

function Binding({ cell, devices }: { cell?: Cell; devices: Device[] }) {
  if (!cell) return <span className="bind none">—</span>;
  if (cell.from === "cleared")
    return (
      <span className="bind cleared" title="You cleared the game's default">
        Cleared
      </span>
    );
  return (
    <>
      {(cell.inputs || []).map((i) => {
        const device = devices.find((d) => d.id === i.device);
        return (
          <span
            key={(i.device || "") + i.input}
            className={"bind " + cell.from}
            title={
              (cell.from === "you" ? "Your binding" : "The game's default") +
              (device ? " · " + device.name : "")
            }
          >
            {i.device && i.device !== "kb1" && i.device !== "mo1" && (
              <i>{tag(i.device)}</i>
            )}
            {i.text}
          </span>
        );
      })}
    </>
  );
}

export default function Bindings({
  mock,
  back,
}: {
  mock: boolean;
  back: () => void;
}) {
  const [book, set] = useState<Book>();
  // Without the game's own list every row is a change the player made, so one
  // with nothing on it was cleared by them.
  const whole = book?.defaults !== false;
  const lost = (a: Action) => (whole ? a.status === "lost" : none(a));
  const bare = (a: Action) => whole && none(a);
  const [filter, pick] = useState<Filter>("all"),
    [error, fail] = useState(""),
    [query, search] = useState(""),
    [group, open] = useState(""),
    [device, only] = useState(""),
    [listening, listen] = useState(false),
    [found, find] = useState<Found | null>(null),
    [tab, show] = useKept<Tab | "">(
      "bindings",
      "",
      tabs.map(([id]) => id),
    );
  // The sticks come first when the game's file names one this page can draw.
  const view: Tab =
    tab ||
    (book?.reference?.sticks.some((s) => s.drawn) ? "sticks" : "actions");
  const sticks = useFinder(listening, find, view === "sticks");
  useEffect(() => {
    let done = false,
      last = "";
    async function load() {
      if (document.hidden) return;
      try {
        const r = await fetch("/api/bindings", { cache: "no-store" });
        if (!r.ok) throw Error();
        const text = await r.text();
        if (done || text === last) return;
        last = text;
        set(JSON.parse(text));
        fail("");
      } catch {
        if (!done) fail("The key bindings could not be read.");
      }
    }
    load();
    // A rebind saved in the game shows up here without a reload.
    const timer = window.setInterval(load, 4000);
    return () => {
      done = true;
      clearInterval(timer);
    };
  }, []);
  const dash = useMemo(() => {
    const map: Record<string, Control> = {};
    for (const c of book?.bridge.controls || []) map[c.map + "/" + c.id] = c;
    return map;
  }, [book]);
  const all = useMemo(
    () =>
      (book?.groups || []).flatMap((g) =>
        g.actions.map((a) => ({ g, a, dash: dash[g.id + "/" + a.id] })),
      ),
    [book, dash],
  );
  const shared = useMemo(() => sharing(book?.groups || []), [book]);
  // A pressed input reads as the list shows it, or by the same rule when
  // nothing is bound to it yet.
  const pressed = (f: { kind: string; input: string }) => {
    const parts = f.input.split("+").sort().join("+");
    for (const { a } of all)
      for (const i of a[f.kind as "kb" | "js"]?.inputs || [])
        if (i.input.split("+").sort().join("+") === parts) return i.text;
    return f.input
      .replace(/^button(\d+)$/, "Button $1")
      .replace(/^hat(\d+)_(\w+)$/, "Hat $1 $2")
      .replace(/_/g, " ")
      .replace(/\+/g, " + ");
  };
  const clashes = Array.from(shared.values()).filter((s) =>
    s.some((x) => x.clash),
  ).length;
  // The stick that was pressed, by the number the game gave it.
  const source =
    found &&
    (found.kind === "kb"
      ? "kb1"
      : book?.devices.find((d) => d.hid && d.hid === found.hid)?.id || "");
  const matches = (a: Action) => {
    if (!found) return true;
    const parts = found.input.split("+").sort();
    return !!a[found.kind]?.inputs?.some((i) => {
      if ((i.device || found.kind + "1") !== source) return false;
      const own = i.input.split("+");
      // A stick button also finds the bindings that add a modifier to it.
      return found.kind === "js"
        ? own.indexOf(found.input) >= 0
        : own.sort().join("+") === parts.join("+");
    });
  };
  const stickName = (hid?: string) =>
    sticks?.sticks.find((s) => s.hid === hid)?.name || "Stick";
  const present = (d: Device) =>
    !!d.hid && !!sticks?.sticks.some((s) => s.hid === d.hid);
  const strangers = (sticks?.sticks || []).filter(
    (s) => !book?.devices.some((d) => d.hid === s.hid),
  );
  useEffect(() => {
    if (!listening) return;
    const stop = (e: KeyboardEvent) => e.key === "Escape" && listen(false);
    addEventListener("keydown", stop);
    return () => removeEventListener("keydown", stop);
  }, [listening]);
  const needle = query.trim().toLowerCase();
  const shown = useMemo(
    () =>
      all.filter(({ g, a, dash }) => {
        if (group && g.id !== group) return false;
        if (filter === "unbound" && !bare(a)) return false;
        if (filter === "lost" && !lost(a)) return false;
        if (filter === "sticks" && !onStick(a)) return false;
        if (filter === "changed" && !changed(a)) return false;
        if (filter === "dash" && !dash) return false;
        if (filter === "clash" && !shared.has(a)) return false;
        if (!matches(a)) return false;
        if (
          device &&
          !columns.some(([k]) =>
            a[k]?.inputs?.some((i) => (i.device || k + "1") === device),
          )
        )
          return false;
        if (!needle) return true;
        return (
          a.label.toLowerCase().includes(needle) ||
          a.id.includes(needle) ||
          columns.some(([k]) =>
            a[k]?.inputs?.some(
              (i) =>
                i.text.toLowerCase().includes(needle) ||
                i.input.includes(needle),
            ),
          )
        );
      }),
    [all, group, filter, device, needle, found, source, shared],
  );
  async function flip(c: Control) {
    try {
      const r = await fetch("/api/bindings", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id: c.id, on: !c.on }),
      });
      if (!r.ok)
        throw Error(
          r.status === 403 ? "Requires CONTROL pairing" : "Switch unavailable",
        );
      const bridge = await r.json();
      set((b) => (b ? { ...b, bridge } : b));
      fail("");
    } catch (e) {
      fail((e as Error).message);
    }
  }
  const controls = book?.bridge.controls || [];
  const stick = (c: Control) =>
    all.find((x) => x.dash === c)?.a.js as Cell | undefined;
  const sections = Array.from(new Set(controls.map((c) => c.group)));
  const count = (list: { a: Action }[], test: (a: Action) => boolean) =>
    list.filter((x) => test(x.a)).length;
  let heading = "";
  return (
    <main className="bindings">
      {/* The views sit in the top line, as on Items and Hangar. */}
      <PageHeader title="Bindings" mock={mock} back={back} hint="">
        {book && (
          <nav className="desk-tabs" role="tablist" aria-label="Bindings views">
            {tabs.map(([id, label]) => (
              <button
                key={id}
                role="tab"
                aria-selected={view === id}
                onClick={() => show(id)}
              >
                {label}
              </button>
            ))}
          </nav>
        )}
      </PageHeader>
      <div className="bind-top">
        <div>
          <p>
            {whole
              ? "Read from the game's own files: your changes over the game's defaults."
              : "Read from the game's own file: the bindings you changed."}{" "}
            Dogleg never changes a binding.
          </p>
        </div>
        {book && (
          <dl>
            {whole && (
              <div>
                <dt>Actions</dt>
                <dd>{all.length}</dd>
              </div>
            )}
            <div>
              <dt>On your sticks</dt>
              <dd>{count(all, onStick)}</dd>
            </div>
            <div>
              <dt>Changed by you</dt>
              <dd>{whole ? count(all, changed) : all.length}</dd>
            </div>
            <div title="You cleared the game's default and nothing else does the job. Often on purpose.">
              <dt>Cleared by you</dt>
              <dd>{count(all, lost)}</dd>
            </div>
            {whole && (
              <div
                className="quiet"
                title="No binding in the game's defaults or in yours. The game ships many actions this way."
              >
                <dt>No binding</dt>
                <dd>{count(all, bare)}</dd>
              </div>
            )}
            <div className={clashes ? "warn" : ""}>
              <dt>Clashing</dt>
              <dd>{clashes}</dd>
            </div>
            {offers("keys") && (
              <div>
                <dt>Dash keys ready</dt>
                <dd>
                  {controls.filter((c) => c.ready).length}
                  <small> / {controls.length}</small>
                </dd>
              </div>
            )}
          </dl>
        )}
      </div>
      {error && <p role="alert">{error}</p>}
      {!book && !error && <p className="bind-note">Reading the bindings…</p>}
      {book && !book.profile && (
        <p className="bind-note warn">
          The game has no saved bindings file yet
          {whole ? ", so only the game's defaults are shown." : "."}
        </p>
      )}
      {book && !book.defaults && (
        <p className={"bind-note" + (offers("defaults") ? " warn" : "")}>
          {offers("defaults")
            ? "The game's default key list could not be read on this PC, so only the bindings you changed are shown."
            : "This page lists the bindings you changed in the game. Everything else works as the game set it up. The game's own list is not in this version: reading it waits for permission from Cloud Imperium Games."}
        </p>
      )}
      {book && view === "sticks" && (
        <Sticks
          reference={book.reference || { modes: [], sticks: [] }}
          whole={whole}
          down={sticks?.down || {}}
          present={(hid) =>
            sticks && hid ? sticks.sticks.some((s) => s.hid === hid) : undefined
          }
          pick={(stick, input) => {
            if (!stick.hid) return;
            find({ kind: "js", hid: stick.hid, input });
            pick("all");
            open("");
            only("");
            search("");
            show("actions");
          }}
        />
      )}
      {book && view === "safety" && <Safety />}
      {book && view === "dash" && (
        <section className="bind-dash">
          <h2>
            The dash presses
            <small>
              {book.bridge.mode === "live"
                ? "One tap sends one key, only while Star Citizen is the window in front"
                : book.bridge.mode === "simulated"
                  ? "Simulation · no key is pressed"
                  : "The keyboard bridge is off"}
            </small>
          </h2>
          <div className="bind-cards">
            {sections.map((s) => (
              <div key={s} className="bind-card" data-group={s}>
                <h3>{s}</h3>
                {controls
                  .filter((c) => c.group === s)
                  .map((c) => (
                    <div
                      key={c.id}
                      className={"dash-row" + (c.ready ? "" : " idle")}
                      data-control={c.id}
                    >
                      <span>
                        {c.label}
                        {c.press === "hold" && <em>hold</em>}
                      </span>
                      <span className="dash-keys">
                        {c.keys ? (
                          <span className="bind you">{c.keys}</span>
                        ) : (
                          <span className="bind need" title={c.reason}>
                            {!c.on
                              ? "Switched off"
                              : /No keyboard key/.test(c.reason || "")
                                ? "No keyboard key"
                                : c.reason}
                          </span>
                        )}
                        <Binding cell={stick(c)} devices={book.devices} />
                      </span>
                      <button
                        role="switch"
                        aria-checked={c.on}
                        aria-label={c.label + " dash key"}
                        onClick={() => flip(c)}
                      >
                        {c.on ? "On" : "Off"}
                      </button>
                    </div>
                  ))}
              </div>
            ))}
          </div>
          <p className="bind-note">
            The dash can press keyboard keys only. Give an action marked amber a
            keyboard key in the game's keybinding menu, beside its stick button,
            and it turns on here within a few seconds.
          </p>
        </section>
      )}
      {book && view === "actions" && (
        <>
          <div className="bind-tools">
            <button
              className="bind-find"
              aria-pressed={listening}
              title="Press a key here, or a button on a stick at the gaming PC, to see what it does"
              onClick={(e) => {
                // Space or Enter would press this button again.
                e.currentTarget.blur();
                if (listening) find(null);
                listen(!listening);
              }}
            >
              {listening ? "Listening… Esc stops" : "Press to find"}
            </button>
            <input
              type="search"
              placeholder="Search by action or key"
              aria-label="Search bindings"
              value={query}
              onChange={(e) => search(e.target.value)}
            />
            <div role="group" aria-label="Show">
              {filters
                .filter(
                  ([id]) => whole || (id !== "changed" && id !== "unbound"),
                )
                .map(([id, label]) => (
                  <button
                    key={id}
                    aria-pressed={filter === id}
                    onClick={() => pick(id)}
                  >
                    {label}
                  </button>
                ))}
            </div>
            <div className="bind-devices" role="group" aria-label="Devices">
              {book.devices.map((d) => (
                <button
                  key={d.id}
                  aria-pressed={device === d.id}
                  title={"Show only bindings on " + d.name}
                  onClick={() => only(device === d.id ? "" : d.id)}
                >
                  <i>{tag(d.id)}</i>
                  {d.name}
                  {d.kind === "js" && sticks && (
                    <em className={present(d) ? "in" : "out"}>
                      {present(d) ? "Connected" : "Not connected"}
                    </em>
                  )}
                </button>
              ))}
              {strangers.map((s) => (
                <span key={s.hid} className="bind-new">
                  {s.name}: connected, not in your saved bindings yet
                </span>
              ))}
            </div>
          </div>
          {(listening || found) && (
            <div className="bind-found" role="status">
              {found ? (
                <>
                  <span>
                    {found.kind === "kb"
                      ? "Keyboard"
                      : (source ? tag(source) + " · " : "") +
                        (book.devices.find((d) => d.id === source)?.name ||
                          stickName(found.hid))}
                  </span>
                  <strong>{pressed(found)}</strong>
                  <span>
                    {(() => {
                      const n = count(all, matches);
                      return n
                        ? n + (n === 1 ? " action" : " actions")
                        : whole
                          ? "Nothing is bound to it"
                          : "You bound nothing to it. The game's own use of it is not listed.";
                    })()}
                  </span>
                  <button onClick={() => find(null)}>Clear</button>
                </>
              ) : (
                <span>
                  Press a key on this page, or a button, hat or axis on a stick
                  at the gaming PC. Nothing is sent to the game.
                </span>
              )}
            </div>
          )}
          {filter === "clash" && (
            <p className="bind-note">
              Amber marks two actions of one section on the same input and the
              same kind of press, so both can fire together. The rest share an
              input across modes or kinds of press, which is often intended.
            </p>
          )}
          <div className="bind-body">
            <nav aria-label="Sections">
              <button aria-pressed={!group} onClick={() => open("")}>
                Everything <b>{all.length}</b>
              </button>
              {book.groups.map((g) => {
                const mine = g.actions.filter(onStick).length;
                return (
                  <button
                    key={g.id}
                    aria-pressed={group === g.id}
                    onClick={() => open(group === g.id ? "" : g.id)}
                  >
                    {g.label}
                    <b className={mine ? "mine" : ""}>
                      {mine ? mine + " on sticks" : g.actions.length}
                    </b>
                  </button>
                );
              })}
            </nav>
            <div className="bind-list" role="table" aria-label="Bindings">
              <div className="bind-head" role="row">
                <span role="columnheader">Action</span>
                {columns.map(([k, label]) => (
                  <span key={k} role="columnheader">
                    {label}
                  </span>
                ))}
              </div>
              {shown.length === 0 && (
                <p className="bind-note">
                  {all.length
                    ? "Nothing matches."
                    : "You have not changed a binding. When you do, in the game's keybinding menu, it shows here within a few seconds."}
                </p>
              )}
              {shown.slice(0, 400).map(({ g, a, dash }) => {
                const first = heading !== g.id;
                heading = g.id;
                return (
                  <React.Fragment key={g.id + "/" + a.id}>
                    {first && <h3>{g.label}</h3>}
                    <div
                      role="row"
                      className={
                        "bind-row" +
                        (lost(a) ? " unbound" : a.unbound ? " quiet" : "")
                      }
                      data-action={a.id}
                      data-status={a.status}
                    >
                      <span role="cell" title={a.id}>
                        {a.label}
                        {a.mode && a.mode !== "press" && (
                          <em>{a.mode.replace(/_/g, " ")}</em>
                        )}
                        {lost(a) && (
                          <mark title="You cleared the game's default and nothing else does this">
                            Cleared by you
                          </mark>
                        )}
                        {bare(a) && <mark className="none">No binding</mark>}
                        {a.status === "pad" && (
                          <mark className="none">Gamepad only</mark>
                        )}
                        {a.via && (
                          <small className="bind-via">
                            Done by{" "}
                            {a.via
                              .map((v) => v.label + " (" + v.text + ")")
                              .join(" and ")}
                          </small>
                        )}
                        {(filter === "clash" ? shared.get(a) || [] : []).map(
                          (s) => (
                            <small
                              key={s.text}
                              className={
                                "bind-share" + (s.clash ? " warn" : "")
                              }
                            >
                              {s.text}: also{" "}
                              {s.with
                                .map((u) =>
                                  u.g.id === g.id
                                    ? u.a.label
                                    : u.a.label + " (" + u.g.label + ")",
                                )
                                .join(", ")}
                            </small>
                          ),
                        )}
                        {filter !== "clash" &&
                          shared.get(a)?.some((s) => s.clash) && (
                            <mark>Clash</mark>
                          )}
                        {dash && (
                          <mark className={dash.ready ? "dash" : "need"}>
                            {dash.ready ? "Dash key" : "Dash key needs a key"}
                          </mark>
                        )}
                      </span>
                      {columns.map(([k]) => (
                        <span key={k} role="cell">
                          <Binding cell={a[k]} devices={book.devices} />
                        </span>
                      ))}
                    </div>
                  </React.Fragment>
                );
              })}
              {shown.length > 400 && (
                <p className="bind-note">
                  Showing the first 400 of {shown.length}. Pick a section or
                  search to narrow it down.
                </p>
              )}
            </div>
          </div>
        </>
      )}
    </main>
  );
}

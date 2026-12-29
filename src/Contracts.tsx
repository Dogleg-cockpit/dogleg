import React, { createContext, useEffect, useRef, useState } from "react";
import { offers, Sheet } from "./Page";
import "./contracts.css";
import "./sheet.css";

declare global {
  interface Window {
    /** public/blueprints.js, shared with the iPad. */
    DoglegBlueprints: {
      build: (
        root: HTMLElement,
        close?: () => void,
        side?: HTMLElement
      ) => () => void;
      mission: (
        root: HTMLElement,
        gives: Gives | null,
        key: string,
        open: boolean
      ) => void;
    };
  }
}
type Phase =
  | "open"
  | "done"
  | "failed"
  | "withdrawn"
  | "expired"
  | "abandoned"
  | "dropped"
  | "ended";
/** What a contract can give. Null when the game files do not say. */
type Gives = {
  items: { name: string; have: boolean }[];
  /** Items the game files give no name. */
  more: number;
  /** The installed game's version, when the list is from another one. */
  patched: string | null;
};
type Contract = {
  gives: Gives | null;
  /** The server's name for it, to send back with a mark. */
  key: string;
  /** Not announced again after the last login, so it may be gone. */
  doubt: boolean;
  title: string;
  tags: string[];
  since: string;
  steps: { text: string; state: Phase }[];
};
type Note = { text: string; at: string };
export type Got = { name: string; at: string; from?: string };
export type Board = {
  active: Contract[];
  /** A key means the game never ended it, so it can be brought back. */
  recent: { title: string; state: Phase; at: number; key?: string }[];
  blueprints: Got[];
  refinery: Note[];
};
const words: Record<Phase, string> = {
  open: "Open",
  done: "Complete",
  failed: "Failed",
  withdrawn: "Withdrawn",
  expired: "Expired",
  abandoned: "Abandoned",
  dropped: "Dropped at logout",
  ended: "Ended",
};
const time = (at: string | number) => {
  const t = new Date(at);
  return isNaN(+t)
    ? ""
    : t.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
};
// The game writes the same title with and without its marks and spacing.
const plain = (s: string) =>
  s
    .replace(/<[^>]*>|\[[^\]]*\]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]/g, "");
export const tracked = (c: { title: string }, mission?: string | null) =>
  !!mission && plain(c.title) === plain(mission);
const next = (c: Contract) => c.steps.find((s) => s.state === "open");

/** The contracts of this game session, read from the game log by the server. */
export function useContracts(paired: boolean) {
  const [board, set] = useState<Board>(),
    [problem, warn] = useState(""),
    take = useRef<(text: string) => void>(() => {}),
    turn = useRef(0);
  useEffect(() => {
    if (!paired) return;
    let done = false,
      last = "";
    take.current = (text) => {
      if (done || text === last) return;
      const value = JSON.parse(text);
      last = text;
      if (value?.active) set(value);
    };
    async function load() {
      if (document.hidden) return;
      const asked = turn.current;
      try {
        const r = await fetch("/api/contracts", { cache: "no-store" });
        if (!r.ok) return;
        const text = await r.text();
        // An answer from before a mark would put the old list back.
        if (asked === turn.current) take.current(text);
      } catch {
        // The next check tries again. The last good list stays up.
      }
    }
    load();
    const timer = window.setInterval(load, 3000);
    return () => {
      done = true;
      clearInterval(timer);
    };
  }, [paired]);
  /** Say that a contract is abandoned, or that it is still held. */
  async function mark(key: string, held: boolean) {
    turn.current++;
    try {
      const r = await fetch("/api/contracts", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ key, held }),
      });
      if (r.ok) take.current(await r.text());
      warn(
        r.ok
          ? ""
          : r.status === 403
            ? "Pair this display for controls to change contracts."
            : r.status === 404
              ? "The game has already closed this contract."
              : "Not saved. Try again."
      );
    } catch {
      warn("Not saved. Check the connection.");
    }
    turn.current++;
  }
  return { board, mark, problem };
}
export const Contracts = createContext<{
  board?: Board;
  open: () => void;
} | null>(null);

/** The other accepted contracts with the step each one is on. */
export function OtherContracts({
  board,
  mission,
  rows,
}: {
  board?: Board;
  mission?: string | null;
  rows: number;
}) {
  const others = (board?.active || []).filter((c) => !tracked(c, mission));
  if (!others.length) return null;
  return (
    <div className="contract-lines">
      {others.slice(0, rows).map((c, i) => (
        <div key={i}>
          <strong>{c.title}</strong>
          <span>{next(c)?.text || "No open step reported"}</span>
        </div>
      ))}
    </div>
  );
}
/** Every blueprint in the game, with the ones the logs say you have. */
function Blueprints() {
  const root = useRef<HTMLDivElement>(null),
    side = useRef<HTMLDivElement>(null);
  useEffect(
    () => window.DoglegBlueprints.build(root.current!, undefined, side.current!),
    []
  );
  return (
    <div className="sheet-split">
      <div>
        <div ref={root} />
      </div>
      <div ref={side} role="region" aria-label="Details" />
    </div>
  );
}
/** Which blueprints of one contract you have. Long lists start closed. */
function ContractPrints({ of: c }: { of: Contract }) {
  const root = useRef<HTMLDivElement>(null),
    text = JSON.stringify(c.gives);
  useEffect(
    () =>
      window.DoglegBlueprints.mission(
        root.current!,
        c.gives,
        c.key,
        (c.gives?.items.length ?? 0) <= 12
      ),
    [c.key, text]
  );
  return <div ref={root} />;
}
export function ContractsPage({
  board,
  mark,
  problem,
  mission,
  left,
  prints,
  setPrints,
  runs,
  mock,
  close,
}: {
  mock?: boolean;
  prints: boolean;
  setPrints: (on: boolean) => void;
  /** Opens the record of how each kind of contract went. */
  runs?: () => void;
  board?: Board;
  mark: (key: string, held: boolean) => void;
  problem: string;
  mission?: string | null;
  left?: string;
  close: () => void;
}) {
  const active = (board?.active || [])
    .slice()
    .sort((a, b) => +tracked(b, mission) - +tracked(a, mission));
  return (
    <Sheet
      title={prints ? "Blueprints" : "Contracts"}
      kind={prints ? "prints-page" : "contracts-page"}
      mock={mock}
      back={close}
      tools={
        <nav className="desk-tabs" aria-label="Contracts views">
          <button aria-pressed={!prints} onClick={() => setPrints(false)}>
            Contracts
            <i>{active.length}</i>
          </button>
          {offers("blueprints") && (
            <button aria-pressed={prints} onClick={() => setPrints(true)}>
              Blueprints
            </button>
          )}
          {runs && (
            <button
              onClick={runs}
              title="How long each kind of contract takes you, and what it gives"
            >
              Runs
            </button>
          )}
        </nav>
      }
    >
      {prints && <Blueprints />}
      <div className="sheet-cols board" hidden={prints}>
        <div>
          {problem && (
            <p role="alert" className="contracts-problem">
              {problem}
            </p>
          )}
          {!active.length && (
            <p>
              No accepted contracts in this game session. A contract shows here
              as soon as you accept it.
            </p>
          )}
          <div className="sheet-cards">
            {active.map((c) => {
              const mine = tracked(c, mission),
                done = c.steps.filter((s) => s.state === "done").length;
              return (
                <article key={c.key} className={mine ? "mine" : ""}>
                  <small>
                    {mine ? "Tracked" : "Accepted"} · {time(c.since)}
                    {mine && left && <b>{left} left</b>}
                    {c.steps.length > 1 && (
                      <span>
                        {done} / {c.steps.length} steps
                      </span>
                    )}
                  </small>
                  <h3>{c.title}</h3>
                  {c.tags.length > 0 && (
                    <p className="contract-tags">
                      {c.tags.map((t) => (
                        <mark
                          key={t}
                          className={/^Blueprint/.test(t) ? "bp" : ""}
                        >
                          {t}
                        </mark>
                      ))}
                    </p>
                  )}
                  {c.steps.length ? (
                    <ul>
                      {c.steps.map((s, n) => (
                        <li key={n} className={s.state} title={words[s.state]}>
                          {s.text}
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p>The game has announced no step yet.</p>
                  )}
                  <ContractPrints of={c} />
                  {c.doubt && (
                    <p className="contract-doubt">
                      The game has not shown this contract since you logged back
                      in. Do you still have it?
                    </p>
                  )}
                  <div className="contract-marks">
                    {c.doubt && (
                      <button onClick={() => mark(c.key, true)}>
                        Still have it
                      </button>
                    )}
                    <button onClick={() => mark(c.key, false)}>
                      Mark abandoned
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        </div>
        <div>
          {!!board?.recent.length && (
            <section>
              <h4>Finished this session</h4>
              {board.recent.map((r, i) => (
                <div key={i} className={"contract-row " + r.state}>
                  <time>{time(r.at)}</time>
                  <span>{r.title}</span>
                  <b>{words[r.state]}</b>
                  {r.key && (
                    <button onClick={() => mark(r.key!, true)}>
                      Bring back
                    </button>
                  )}
                </div>
              ))}
            </section>
          )}
          {!!board?.blueprints.length && (
            <section>
              <h4>Blueprints received</h4>
              {board.blueprints.map((r, i) => (
                <div key={i} className="contract-row">
                  <time>{time(r.at)}</time>
                  <span>
                    {r.name}
                    {r.from && <small>From {r.from}</small>}
                  </span>
                </div>
              ))}
            </section>
          )}
          {!!board?.refinery.length && (
            <section>
              <h4>Refinery orders ready</h4>
              {board.refinery.map((r, i) => (
                <div key={i} className="contract-row">
                  <time>{time(r.at)}</time>
                  <span>{r.text}</span>
                </div>
              ))}
            </section>
          )}
          <p className="contracts-source">
            Read from the game's own log. It holds no payouts. Press the balance
            on the cockpit for what this session earned.
          </p>
        </div>
      </div>
    </Sheet>
  );
}

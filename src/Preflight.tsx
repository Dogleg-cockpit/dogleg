import React, { useEffect, useRef, useState } from "react";
import { Icon, type IconName } from "./Icons";
import "./preflight.css";

export type Card = {
  /** When the seat was taken, which names the check. */
  id: number;
  ship: string;
  issues: number;
  items: {
    name: string;
    value: string;
    note: string;
    tone: "ok" | "warn" | "bad" | "unknown";
  }[];
};
const icons: Record<string, IconName> = {
  Hydrogen: "fuel",
  "Quantum fuel": "atom",
  Hull: "hull",
  Decoys: "star",
  Noise: "voice",
  "Missiles, ammo": "target",
  Systems: "sliders",
};
/** "Ready" only when every reading is there. */
const verdict = (card: Card) =>
  card.issues
    ? card.issues + " to check"
    : card.items.some((i) => i.tone === "unknown")
      ? "Nothing found"
      : "Ready";
/** The card shows itself once for each time the seat is taken, then steps
    aside to the footer so it never sits over the keys or the instruments.
    The gaming PC decides when the check is over. */
export function usePreflight(card?: Card | null) {
  const [seen, see] = useState(0),
    [open, show] = useState(false),
    id = card?.id || 0,
    issues = card?.issues || 0;
  useEffect(() => {
    if (id && id !== seen) {
      see(id);
      show(true);
    }
  }, [id, seen]);
  // By hand it stays until closed. By itself it stays long enough to read.
  // A reading that changes while it shows, or a frame that goes missing,
  // does not start the wait again.
  const [held, hold] = useState(false),
    found = useRef(issues);
  found.current = issues;
  useEffect(() => {
    if (!seen || !open || held) return;
    const timer = window.setTimeout(
      () => show(false),
      found.current ? 20000 : 8000
    );
    return () => clearTimeout(timer);
  }, [seen, open, held]);
  return {
    card: card || null,
    open: !!card && open,
    toggle() {
      hold(!open);
      show(!open);
    },
    close() {
      hold(false);
      show(false);
    },
  };
}
/** The check's place in the footer, and the way to bring the card back. */
export function PreflightChip({
  check,
}: {
  check: ReturnType<typeof usePreflight>;
}) {
  const card = check.card;
  if (!card) return null;
  return (
    <button
      className={"preflight-chip" + (card.issues ? " issues" : "")}
      aria-expanded={check.open}
      title={"Pre-flight check · " + card.ship}
      onClick={check.toggle}
    >
      <Icon name={card.issues ? "alert" : "check"} />
      Pre-flight
      <b>{verdict(card)}</b>
    </button>
  );
}
/** One glance on taking the controls. */
export function Preflight({
  check,
}: {
  check: ReturnType<typeof usePreflight>;
}) {
  const card = check.card;
  if (!card || !check.open) return null;
  return (
    <section
      className={"preflight" + (card.issues ? " issues" : "")}
      aria-label="Pre-flight check"
      role="status"
    >
      <header>
        <b>Pre-flight · {card.ship}</b>
        <em>{verdict(card)}</em>
        <button aria-label="Close pre-flight check" onClick={check.close}>
          ×
        </button>
      </header>
      <div>
        {card.items.map((i) => (
          <span key={i.name} className={i.tone}>
            <small>
              <Icon name={icons[i.name] || "gauge"} />
              {i.name}
            </small>
            <strong>{i.value}</strong>
            {i.note && <i>{i.note}</i>}
          </span>
        ))}
      </div>
    </section>
  );
}

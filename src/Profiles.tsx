import React, { useEffect, useState } from "react";
import type { Prefs } from "./PanelBoard";
import type { Layout, Data } from "./app";

type Profile = Prefs & { layout: Layout };
type Entry = { revision: number; value: Profile | null };
type Book = { revision: number; entries: Record<string, Entry> };
const foot = "On foot";
export function useProfiles(
  live: Data,
  editing: boolean,
  locked: boolean,
  base: Layout,
  choose: (x: Layout) => void
) {
  const [book, setBook] = useState<Book>({ revision: -1, entries: {} });
  const [fleet, setFleet] = useState<string[]>([]);
  const [preview, select] = useState("");
  const [override, switchTo] = useState<Layout>();
  const [message, status] = useState("");
  const [saving, wait] = useState(false);
  const walking = live.movement === "On foot" || live.movement === "EVA";
  const current = walking ? foot : live.ship || "";
  const target = editing ? preview : current;
  const key = "board." + target;
  const entry = book.entries[key];
  const saved = entry?.value;
  const scoped = !!target && (editing || !!saved);
  const layout = scoped ? override || saved?.layout || base : base;
  const ground = editing && preview ? preview === foot : walking;
  const sample = editing && preview && preview !== current;
  const d: Data = sample
    ? ground
      ? { movement: foot }
      : { ship: preview }
    : live;
  useEffect(() => {
    switchTo(undefined);
    status("");
  }, [target, editing]);
  useEffect(() => {
    if (locked) return;
    let stopped = false,
      timer = 0;
    async function refresh() {
      try {
        const r = await fetch(
          "/api/tablet?since=" + Math.max(0, book.revision),
          { cache: "no-store" }
        );
        if (r.status === 204) {
          if (book.revision < 0 && !stopped)
            setBook({ revision: 0, entries: {} });
        } else if (r.ok) {
          const next: Book = await r.json();
          if (!stopped) setBook(next);
        }
      } catch {}
      if (!stopped) timer = window.setTimeout(refresh, 2000);
    }
    if (!editing || book.revision < 0) void refresh();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [locked, editing, book.revision]);
  useEffect(() => {
    if (!editing) {
      select("");
      return;
    }
    fetch("/api/hangar", { cache: "no-store" })
      .then((r) => r.json())
      .then((b) => setFleet(b.ships.map((s: { model: string }) => s.model)))
      .catch(() => status("Hangar unavailable"));
  }, [editing]);
  async function publish(value: Profile | null) {
    wait(true);
    try {
      const r = await fetch("/api/tablet", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ key, revision: entry?.revision || 0, value }),
      });
      if (!r.ok) {
        status(
          r.status === 409
            ? "Updated elsewhere. Close Customize and reopen."
            : r.status === 403
              ? "Pair with CONTROL to publish."
              : "Profile rejected"
        );
        return;
      }
      const { revision } = await r.json();
      setBook((b) => ({
        ...b,
        entries: { ...b.entries, [key]: { revision, value } },
      }));
      status(value ? "Published" : "Using browser default");
    } catch {
      status("Offline · save failed");
    } finally {
      wait(false);
    }
  }
  const models = editing
    ? Array.from(
        new Set([
          ...fleet,
          current,
          preview,
          ...Object.keys(book.entries)
            .filter((k) => k.startsWith("board.") && book.entries[k].value)
            .map((k) => k.slice(6)),
        ])
      )
        .filter((m) => m && m !== foot)
        .sort()
    : [];
  const suffix = ground
    ? "&foot=1"
    : target
      ? "&model=" + encodeURIComponent(target)
      : "";
  return {
    d,
    layout,
    ground,
    sample,
    scoped,
    saved: saved?.layout === layout ? saved : undefined,
    id: scoped ? JSON.stringify([target, entry?.revision, editing]) : "",
    active: !editing && saved && layout === saved.layout,
    open: (v: boolean) => {
      select(v && saved ? current : "");
      switchTo(undefined);
      status("");
    },
    choose: (l: Layout) => {
      if (scoped) {
        switchTo(l);
        status("");
      } else choose(l);
    },
    dirty: () => status("Unpublished changes"),
    controls: (prefs: Prefs) => (
      <div className="profile-row">
        <label>
          Laptop profile{" "}
          <select
            aria-label="Laptop profile"
            disabled={saving}
            value={preview}
            onChange={(e) => select(e.target.value)}
          >
            <option value="">Browser default</option>
            <option>{foot}</option>
            {models.map((m) => (
              <option key={m}>{m}</option>
            ))}
          </select>
        </label>
        {target && (
          <>
            <button
              disabled={saving || book.revision < 0}
              onClick={() => publish({ ...prefs, layout })}
            >
              Publish {layout}
            </button>
            {saved && (
              <button disabled={saving} onClick={() => publish(null)}>
                Use default
              </button>
            )}
          </>
        )}
        <a
          href={"/ipad.html?edit=laptop" + suffix}
          target="_blank"
          rel="noopener"
        >
          Laptop buttons ↗
        </a>
        <a href={"/ipad.html?edit=1" + suffix} target="_blank" rel="noopener">
          iPad buttons ↗
        </a>
        <button onClick={() => window.DoglegVersion.pick("light")}>
          Switch to light version
        </button>
        <small role="status">
          {message ||
            (target
              ? "Publish before changing layout or leaving."
              : "Local edits save automatically. Select a vehicle to publish.")}
        </small>
      </div>
    ),
  };
}

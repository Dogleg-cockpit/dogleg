import React, { useEffect, useState } from "react";
import { offers } from "./Page";

type Change = {
  file?: string;
  where?: string;
  name: string;
  was?: string;
  now: string;
};
type Copy = {
  id: string;
  at: number;
  build: string;
  why: string;
  files: number;
  count: number;
  changes: Change[];
};
type Layout = {
  file: string;
  name: string;
  at: number | null;
  count: number;
  changes: Change[];
};
type Patch = {
  from: string;
  to: string;
  added: Change[];
  removed: Change[];
  changed: Change[];
};
type Net = {
  folder: string | null;
  build: string;
  watching: number;
  bindings: boolean;
  checked: number | null;
  trouble: string[];
  note: string;
  copies: Copy[];
  layouts: Layout[];
  patch: Patch | null;
  keep: number;
};

const when = (at: number | null) =>
  at
    ? new Date(at).toLocaleString([], {
        weekday: "short",
        day: "numeric",
        month: "short",
        hour: "2-digit",
        minute: "2-digit",
      })
    : "";
const count = (n: number, one: string, many = one + "s") =>
  n + " " + (n === 1 ? one : many);

function Lines({
  list,
  total,
  was,
  now,
}: {
  list: Change[];
  total: number;
  was: string;
  now: string;
}) {
  if (!list.length) return null;
  let heading = "";
  return (
    <div className="net-lines" role="table">
      <div className="net-line head" role="row">
        <span role="columnheader">What</span>
        <span role="columnheader">{was}</span>
        <span role="columnheader">{now}</span>
      </div>
      {list.map((c, i) => {
        const group = [c.file, c.where].filter(Boolean).join(" · ");
        const first = group !== heading;
        heading = group;
        return (
          <React.Fragment key={i}>
            {first && group && <h5>{group}</h5>}
            <div className="net-line" role="row">
              <span role="cell">{c.name}</span>
              <span role="cell" className="was">
                {c.was || "—"}
              </span>
              <span role="cell" className="now">
                {c.now}
              </span>
            </div>
          </React.Fragment>
        );
      })}
      {total > list.length && (
        <p className="bind-note">
          And {total - list.length} more. The copy itself holds all of it.
        </p>
      )}
    </div>
  );
}

/** Copies of the game's bindings and settings, and what changed between them. */
export default function Safety() {
  const [net, set] = useState<Net>(),
    [error, fail] = useState(""),
    [busy, work] = useState(false);
  useEffect(() => {
    let done = false;
    async function load() {
      if (document.hidden) return;
      try {
        const r = await fetch("/api/safety", { cache: "no-store" });
        if (!r.ok)
          throw Error(
            r.status === 403
              ? "The safety net shows on a display paired for CONTROL."
              : "The safety net could not be read.",
          );
        const next = await r.json();
        if (!done) {
          set(next);
          fail("");
        }
      } catch (e) {
        if (!done) fail((e as Error).message);
      }
    }
    load();
    const timer = window.setInterval(load, 15000);
    return () => {
      done = true;
      clearInterval(timer);
    };
  }, []);
  async function copyNow() {
    work(true);
    try {
      const r = await fetch("/api/safety", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action: "copy" }),
      });
      if (!r.ok) throw Error("The copy could not be made.");
      set(await r.json());
      fail("");
    } catch (e) {
      fail((e as Error).message);
    }
    work(false);
  }
  if (!net)
    return (
      <section className="net">
        {error ? (
          <p role="alert">{error}</p>
        ) : (
          <p className="bind-note">Reading the safety net…</p>
        )}
      </section>
    );
  const newest = net.copies[0];
  const patch = net.patch;
  return (
    <section className="net">
      <div className="net-top">
        <div>
          <h2>Safety net</h2>
          <p>
            A dated copy of the game's bindings, saved layouts, settings and
            characters is kept each time one of them changes. Dogleg only reads
            the game folder. Putting a copy back is a script you run yourself.
          </p>
        </div>
        <dl>
          <div>
            <dt>Copies kept</dt>
            <dd>{net.copies.length}</dd>
          </div>
          <div>
            <dt>Files watched</dt>
            <dd>{net.watching}</dd>
          </div>
          <div>
            <dt>Game build</dt>
            <dd className="small">{net.build || "Unknown"}</dd>
          </div>
        </dl>
      </div>
      {error && <p role="alert">{error}</p>}
      {net.trouble.map((t) => (
        <p key={t} className="bind-note warn" role="alert">
          {t}
        </p>
      ))}
      {!net.bindings && !net.trouble.length && (
        <p className="bind-note warn">
          The game has no saved bindings file right now.
        </p>
      )}
      <div className="net-bar">
        <button onClick={copyNow} disabled={busy}>
          {busy ? "Copying…" : "Copy now"}
        </button>
        <span role="status">
          {net.note ||
            (newest
              ? "Last copy " + when(newest.at)
              : "No copy yet. The first one is made within a minute.")}
        </span>
        {net.folder && <code>{net.folder}</code>}
      </div>

      <h3>Saved layouts</h3>
      {net.layouts.length === 0 && (
        <p className="bind-note">
          No layout is saved in the game's Controls folder. Saving one from the
          game's keybinding menu gives you a file the game can load back.
        </p>
      )}
      {net.layouts.map((l) => (
        <details
          key={l.file}
          className={"net-card" + (l.count ? " differs" : " same")}
          data-layout={l.file}
        >
          <summary>
            <strong>{l.name}</strong>
            <small>
              {l.file} · saved {when(l.at)}
            </small>
            <mark>
              {l.count
                ? count(l.count, "difference") + " from what the game has now"
                : "Same as what the game has now"}
            </mark>
          </summary>
          {l.count ? (
            <Lines
              list={l.changes}
              total={l.count}
              was="In the game now"
              now="In this layout"
            />
          ) : (
            <p className="bind-note">
              Loading it would change nothing. It is a full copy of the bindings
              the game has now.
            </p>
          )}
        </details>
      ))}

      {offers("defaults") && <h3>What a game update changed</h3>}
      {!offers("defaults") ? null : patch ? (
        <details className="net-card differs" open>
          <summary>
            <strong>
              {patch.from} to {patch.to}
            </strong>
            <mark>
              {count(patch.added.length, "new action")}, {patch.removed.length}{" "}
              removed, {count(patch.changed.length, "default")} changed
            </mark>
          </summary>
          <Lines
            list={[
              ...patch.added.map((c) => ({ ...c, file: "New in the game" })),
              ...patch.removed.map((c) => ({
                ...c,
                file: "Removed from the game",
                was: c.now,
                now: "Gone",
              })),
              ...patch.changed.map((c) => ({
                ...c,
                file: "Default changed",
              })),
            ]}
            total={0}
            was="Before"
            now="After"
          />
        </details>
      ) : (
        <p className="bind-note">
          No game update since the safety net started on build{" "}
          {net.build || "unknown"}. After the next one this lists the actions
          the game added, removed or gave a new default, and the copy below it
          shows what happened to your own bindings.
        </p>
      )}

      <h3>Copies</h3>
      {net.copies.length === 0 && <p className="bind-note">None yet.</p>}
      {net.copies.map((c, i) => (
        <details key={c.id} className="net-card" data-copy={c.id}>
          <summary>
            <strong>{when(c.at)}</strong>
            <small>
              {c.why} · build {c.build || "unknown"} · {count(c.files, "file")}
            </small>
            <mark>
              {i === net.copies.length - 1 && c.why === "First copy"
                ? "Starting point"
                : count(c.count, "change")}
            </mark>
          </summary>
          <Lines list={c.changes} total={c.count} was="Before" now="After" />
          <p className="bind-note">
            To put this copy back, close Star Citizen and run this in PowerShell
            from the Dogleg folder. The files the game has at that moment are
            set aside first.
          </p>
          <code className="net-run">.\Restore-Bindings.ps1 -Copy {c.id}</code>
        </details>
      ))}
      {net.copies.length > 0 && (
        <p className="bind-note">
          The newest {net.keep} copies are all kept. Older ones thin out to the
          last of each day.
        </p>
      )}
    </section>
  );
}

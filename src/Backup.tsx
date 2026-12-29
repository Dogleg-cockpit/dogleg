import React, { useEffect, useState } from "react";

type State = {
  folder: string | null;
  days: number;
  oldest: string | null;
  keep: number;
  last: number | null;
  trouble: string[];
};
/** The daily copies on the gaming PC: when, how many, and what went wrong. */
export function Backup() {
  const [state, set] = useState<State>(),
    [busy, work] = useState(false),
    [failed, fail] = useState(false);
  async function load(save = false) {
    work(save);
    try {
      const r = await fetch("/api/backup", {
        method: save ? "POST" : "GET",
        cache: "no-store",
      });
      if (r.ok) set(await r.json());
      fail(!r.ok);
    } catch {
      fail(true);
    } finally {
      work(false);
    }
  }
  useEffect(() => {
    load();
    const timer = setInterval(() => !document.hidden && load(), 60000);
    return () => clearInterval(timer);
  }, []);
  if (!state && !failed) return null;
  const bad = failed || !state?.last || !!state.trouble.length;
  return (
    <section
      className={"backup" + (bad ? " bad" : "")}
      aria-label="Backups"
      title={state?.folder || undefined}
    >
      <span>
        {failed
          ? "Backups cannot be checked right now."
          : state!.last
            ? "Backed up " +
              new Date(state!.last).toLocaleString("en-GB", {
                day: "numeric",
                month: "short",
                hour: "2-digit",
                minute: "2-digit",
              }) +
              " · " +
              state!.days +
              (state!.days === 1 ? " day" : " days") +
              " kept"
            : "Not backed up yet."}
        {!failed &&
          state!.trouble.map((t) => (
            <small key={t} role="alert">
              {t}
            </small>
          ))}
      </span>
      <button disabled={busy} onClick={() => load(true)}>
        {busy ? "Saving…" : "Back up now"}
      </button>
    </section>
  );
}

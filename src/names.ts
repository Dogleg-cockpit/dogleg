import { useEffect, useState } from "react";

// Reported name to display name, shared by every panel in this tab.
const known = new Map<string, string>();
const asked = new Set<string>();

/** Fallback when the PC has no readable name: drop the entity number. */
export function tidy(raw: string) {
  const base = raw.replace(/_\d{6,}$/, "");
  return /^[A-Za-z0-9]+(_[A-Za-z0-9]+)+$/.test(base)
    ? base.replace(/_/g, " ").replace(/([a-z])([A-Z])/g, "$1 $2")
    : raw;
}

/**
 * Display names for reported weapon names such as
 * GATS_BallisticGatling_S3_1000000007041. The gaming PC reads them from the
 * game's own local name file. Returns the tidy fallback until they arrive.
 */
export function useNames(raw: (string | null | undefined)[] = []) {
  const [, redraw] = useState(0);
  const wanted = Array.from(
    new Set(raw.filter((n): n is string => !!n && !asked.has(n)))
  );
  const key = wanted.join("\n");
  useEffect(() => {
    if (!wanted.length) return;
    wanted.forEach((n) => asked.add(n));
    let live = true;
    fetch("/api/item-names", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ names: wanted.slice(0, 256) }),
    })
      .then((r) => (r.ok ? r.json() : Promise.reject()))
      .then((found: Record<string, string>) => {
        for (const [k, v] of Object.entries(found)) known.set(k, v);
        if (live) redraw((n) => n + 1);
      })
      // Ask again later, for example after pairing or a server restart.
      .catch(() =>
        setTimeout(() => wanted.forEach((n) => asked.delete(n)), 30000)
      );
    return () => {
      live = false;
    };
  }, [key]);
  return (name: string) => known.get(name) || tidy(name);
}

/** "2 × Mantis GT-220 Gatling", grouped by display name. */
export function counted(names: string[], label: (n: string) => string) {
  const counts = new Map<string, number>();
  for (const n of names) counts.set(label(n), (counts.get(label(n)) || 0) + 1);
  return [...counts].map(([name, count]) => count + " × " + name);
}

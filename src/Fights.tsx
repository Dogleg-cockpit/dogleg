import React, { useEffect, useState } from "react";
import { Table } from "./Desk";
import { when } from "./Incidents";

/** A jump that ended early. */
export type Stop = {
  at: number;
  ship: string;
  /** The game says an interdiction jammer did it. Else the player did. */
  jam: boolean;
  flown: number;
  whole: number;
  part: number | null;
  from: string;
  near: string;
  to: string;
};
export type Lost = {
  at: number;
  ship: string;
  why: string;
  died: boolean;
  guess: boolean;
  near: string;
};
export type Kill = {
  at: number;
  ship: string;
  side: string;
  with: string;
  mission: string;
  open: number;
  near: string;
};
export type Fights = {
  stops: Stop[];
  lost: Lost[];
  kills: Kill[];
  left: number;
};

export function useFights(on = true) {
  const [data, set] = useState<Fights>(),
    [error, fail] = useState("");
  useEffect(() => {
    if (!on) return;
    let gone = false;
    async function load() {
      try {
        const r = await fetch("/api/fights", { cache: "no-store" });
        if (gone) return;
        if (!r.ok) throw Error();
        set(await r.json());
        fail("");
      } catch {
        if (!gone) fail("Jumps, losses and kills are unavailable.");
      }
    }
    load();
    const poll = setInterval(() => !document.hidden && load(), 10000);
    return () => {
      gone = true;
      clearInterval(poll);
    };
  }, [on]);
  return { data, error };
}
const clock = (s: number) =>
  Math.floor(s / 60) + ":" + String(Math.floor(s % 60)).padStart(2, "0");
const At = ({ at }: { at: number }) => <span className="line">{when(at)}</span>;
const Reading = ({ left }: { left: number }) =>
  left ? <p>Still reading {left} older logs.</p> : null;

export function Stops({ data }: { data: Fights }) {
  return (
    <>
      <Reading left={data.left} />
      <Table
        label="Jumps cut short"
        rows={data.stops}
        id={(s) => String(s.at)}
        first={["When", true]}
        empty="No jump was cut short in the logs."
        columns={[
          {
            name: "When",
            cell: (s) => <At at={s.at} />,
            by: (s) => s.at,
            number: true,
          },
          {
            name: "Ship",
            cell: (s) => <b>{s.ship || "—"}</b>,
            by: (s) => s.ship,
          },
          {
            name: "Ended by",
            cell: (s) => (s.jam ? <b>An interdiction jammer</b> : "You"),
            by: (s) => (s.jam ? 0 : 1),
          },
          {
            name: "Into the jump",
            cell: (s) =>
              s.part == null
                ? "—"
                : Math.round(s.part * 100) + "% · " + clock(s.flown),
            by: (s) => s.part ?? "",
            number: true,
          },
          {
            name: "Jump time",
            cell: (s) => (s.whole ? clock(s.whole) : "—"),
            by: (s) => s.whole || "",
            number: true,
          },
          {
            name: "Set off from",
            cell: (s) => s.from || "—",
            by: (s) => s.from,
          },
          { name: "Bound for", cell: (s) => s.to || "—", by: (s) => s.to },
          {
            name: "Stopped near",
            cell: (s) => s.near || "—",
            by: (s) => s.near,
          },
        ]}
      />
      <p className="contracts-source">
        From the game's log, since December 2026. The game writes the same
        reason for an interdiction and for a jump you call off yourself. It
        counts as yours when you switched the drive off at that very moment. The
        share is of the jump's time, not its distance. Destination and place
        come from the telemetry, so older rows have none.
      </p>
    </>
  );
}
export function Losses({ data }: { data: Fights }) {
  return (
    <>
      <Reading left={data.left} />
      <Table
        label="Ships lost"
        rows={data.lost}
        id={(l) => String(l.at)}
        first={["When", true]}
        empty="No lost ships in the logs."
        columns={[
          {
            name: "When",
            cell: (l) => <At at={l.at} />,
            by: (l) => l.at,
            number: true,
          },
          { name: "Ship", cell: (l) => <b>{l.ship}</b>, by: (l) => l.ship },
          {
            name: "What happened",
            cell: (l) => l.why,
            by: (l) => l.why,
          },
          {
            name: "You",
            cell: (l) => (l.died ? "Died aboard" : "Not aboard, or got out"),
            by: (l) => (l.died ? 0 : 1),
          },
          { name: "Where", cell: (l) => l.near || "—", by: (l) => l.near },
          {
            name: "Known from",
            cell: (l) => (
              <small>
                {l.guess ? "Worked out from your death" : "The game log"}
              </small>
            ),
            by: (l) => (l.guess ? 1 : 0),
          },
        ]}
      />
      <p className="contracts-source">
        Since 6 November the log names every ship of yours that is destroyed.
        Before that only ships you died in are known. A ship that breaks apart
        after being left behind is here too.
      </p>
    </>
  );
}
export function Kills({ data }: { data: Fights }) {
  return (
    <>
      <Reading left={data.left} />
      <Table
        label="Ships shot down"
        rows={data.kills}
        id={(k) => String(k.at)}
        first={["When", true]}
        empty="No ships shot down in the logs."
        columns={[
          {
            name: "When",
            cell: (k) => <At at={k.at} />,
            by: (k) => k.at,
            number: true,
          },
          { name: "Ship", cell: (k) => <b>{k.ship}</b>, by: (k) => k.ship },
          { name: "Side", cell: (k) => k.side, by: (k) => k.side },
          {
            name: "You flew",
            cell: (k) => k.with || "—",
            by: (k) => k.with,
          },
          {
            name: "Contract",
            cell: (k) =>
              k.mission ||
              (k.open ? <small>One of {k.open} you held</small> : "—"),
            by: (k) => k.mission,
          },
          { name: "Where", cell: (k) => k.near || "—", by: (k) => k.near },
        ]}
      />
      <p className="contracts-source">
        The log credits these to you, since 6 November. A ship someone else
        finished off is missing, and so are damage and weapons. What you flew is
        the ship whose controls you let go of next.
      </p>
    </>
  );
}

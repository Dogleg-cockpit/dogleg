import { useEffect, useState, type ReactNode } from "react";
import type { Data } from "./app";
import { Spark, useTrail } from "./Live";

export type Link = {
  status: string;
  sequence?: number;
  gaps?: number;
  duplicates?: number;
  // Seconds since the game link came up.
  session?: number;
  data?: Data;
};
const dash = "—",
  two = (n: number) => String(n).padStart(2, "0");
// Hours appear only once they are needed, as on the arrival clock.
function span(seconds?: number | null) {
  if (seconds == null || seconds < 0) return dash;
  const n = Math.floor(seconds);
  return n >= 3600
    ? `${Math.floor(n / 3600)}:${two(Math.floor((n % 3600) / 60))}:${two(n % 60)}`
    : `${Math.floor(n / 60)}:${two(n % 60)}`;
}
// LIVE sends no shard name, only an id such as pub_use1b_10000001_030. The
// region and shard number are the parts worth reading; the middle is the
// game build. The # keeps the number from reading as a count of players. Any
// other id shows as it is.
export function shard(d: Data) {
  if (d.shardName) return d.shardName;
  const parts = /^pub_([a-z0-9]+)_\d+_(\d+)$/i.exec(d.shard || "");
  return parts ? parts[1].toUpperCase() + " #" + parts[2] : d.shard || dash;
}
function Item({
  name,
  value,
  title,
  alert = false,
  className,
}: {
  name: string;
  value: string;
  title?: string;
  alert?: boolean;
  className?: string;
}) {
  return (
    <span className={alert ? "alert" : className} title={title}>
      <small>{name}</small>
      {value}
    </span>
  );
}
// One line in one place on every view, and the same line as on the iPad:
// where the pilot is, then shard, frame rates, ping, link time and the clock.
export function StatusBar({ f, children }: { f: Link; children?: ReactNode }) {
  const [now, tick] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => tick(new Date()), 1000);
    return () => clearInterval(timer);
  }, []);
  const d = f.data || {},
    foot = d.movement === "On foot" || d.movement === "EVA",
    state = !f.data
      ? f.status
      : foot
        ? d.movement
        : d.landed == null
          ? d.identity === "log"
            ? "No vehicle readings from the game"
            : d.movement || f.status
          : d.landed
            ? "Landed"
            : "Airborne",
    fixed = (n?: number | null, places = 0) =>
      n == null ? dash : n.toFixed(places);
  const rates = useTrail(f.data ? d.fps : null, 90);
  return (
    <footer
      className="status-bar"
      data-frame={f.sequence ?? ""}
      title={
        f.sequence == null
          ? undefined
          : `Frame ${f.sequence} · ${f.gaps ?? 0} drawn between updates · duplicates ${f.duplicates ?? 0}`
      }
    >
      <span className="where">
        <b>{state}</b>
        {d.location ? " · " + d.location : ""}
      </span>
      {children}
      <div>
        <Item name="Shard" value={shard(d)} title={d.shard || undefined} />
        {d.crowd && (
          <Item
            className="players"
            name="Players"
            value={`${d.crowd.server} server · ${d.crowd.shard} shard`}
            title={`Read off the game's debug text ${d.crowd.age < 60 ? "just now" : Math.floor(d.crowd.age / 60) + " min ago"}`}
          />
        )}
        {d.loss != null && d.loss >= 1 && (
          <Item
            alert
            name="Loss"
            value={fixed(d.loss) + "%"}
            title="Network packets lost, as the game reports it"
          />
        )}
        <span className="rate" title="Game client FPS, last 90 seconds">
          <small>FPS</small>
          {fixed(d.fps)}
          <Spark points={rates} floor={0} />
        </span>
        <Item name="Server FPS" value={fixed(d.server, 1)} />
        <Item
          name="Ping"
          value={d.ping == null ? dash : fixed(d.ping) + " ms"}
        />
        <Item
          className="spare"
          name="Session"
          value={span(f.session)}
          title="Time since Dogleg connected to the game"
        />
        <span className="clock">
          {two(now.getHours())}:{two(now.getMinutes())}:{two(now.getSeconds())}
        </span>
      </div>
    </footer>
  );
}

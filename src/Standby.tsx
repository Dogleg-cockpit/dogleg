import { Icon, type IconName } from "./Icons";
import "./standby.css";

const words: Record<string, [string, string]> = {
  Connecting: [
    "Reaching the game",
    "The dash is asking Star Citizen for its telemetry.",
  ],
  Disconnected: [
    "Star Citizen is not running",
    "The dash wakes by itself when the game starts. Everything below works without it.",
  ],
  Menu: [
    "At the main menu",
    "Instruments and keys come up when you are in the verse.",
  ],
  Loading: ["Loading into the verse", "Instruments come up in a moment."],
  "Host offline": [
    "The gaming PC is not answering",
    "Check that Dogleg is running there. This page tries again every two seconds.",
  ],
  "Waiting for host": [
    "The gaming PC went quiet",
    "No readings for a few seconds. This page keeps listening.",
  ],
  Stale: [
    "The game stopped sending",
    "Telemetry went quiet. The dash reconnects by itself.",
  ],
  "Authentication rejected": [
    "The game refused the telemetry passphrase",
    "Run Set-Passphrase.ps1 on the gaming PC, then start Dogleg again.",
  ],
  "Incompatible service": [
    "This game build speaks another telemetry version",
    "Dogleg needs an update for this build of Star Citizen.",
  ],
};
/** True when there is no cockpit to show: no game, a menu or a loading screen. */
export function idle(status: string, live: boolean) {
  return !live || status === "Menu" || status === "Loading";
}
export type Shortcut = {
  icon: IconName;
  name: string;
  note: string;
  /** Shortcuts that belong together sit under one heading. */
  group?: string;
  open: () => void;
};
/** What the laptop shows while the game is away: why, and what still works. */
export function Standby({
  status,
  shortcuts,
}: {
  status: string;
  shortcuts: Shortcut[];
}) {
  const [title, hint] = words[status] || [status, "Waiting for the game."];
  const trouble = /offline|rejected|Incompatible/.test(status);
  const groups: string[] = [];
  for (const s of shortcuts)
    if (!groups.includes(s.group || "")) groups.push(s.group || "");
  return (
    <section className={"standby" + (trouble ? " trouble" : "")}>
      <div className="standby-scope" aria-hidden="true">
        <i />
        <i />
        <i />
        <b />
      </div>
      <small>Standby · {status}</small>
      <h2>{title}</h2>
      <p role="status">{hint}</p>
      <div className="standby-tiles">
        {groups.map((g) => (
          <div className="standby-group" key={g}>
            {g && <small>{g}</small>}
            <div>
              {shortcuts
                .filter((s) => (s.group || "") === g)
                .map((s) => (
                  <button key={s.name} onClick={s.open}>
                    <Icon name={s.icon} />
                    <b>{s.name}</b>
                    <span>{s.note}</span>
                  </button>
                ))}
            </div>
          </div>
        ))}
      </div>
    </section>
  );
}

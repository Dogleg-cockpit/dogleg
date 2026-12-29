import React, { useState, useEffect } from "react";
import type { Data } from "./app";
import { Hologram } from "./Hologram";
import { Icon, Scale, Tile, type IconName } from "./Icons";
const num = (n?: number | null, p = 0) => (n == null ? "—" : n.toFixed(p));
export function Velocity({ d, trail }: { d: Data; trail?: React.ReactNode }) {
  const v = d.speed,
    scale = v == null ? 1000 : Math.max(500, Math.ceil(v / 500) * 500),
    fill = v == null ? 0 : Math.min(1, v / scale),
    // Quantum speeds: km/s, grouped, and no decimals once they stop mattering.
    fast = v != null && v >= 10000,
    text = !fast
      ? num(v)
      : v >= 1e6
        ? Math.round(v / 1000).toLocaleString("en-US")
        : num(v / 1000, 1);
  return (
    <div
      className={
        "velocity" +
        (d.boosting ? " boosting" : "") +
        (text.length > 5 ? " long" : "")
      }
    >
      {trail}
      <div>
        <small>Velocity</small>
        <strong>
          {text} <em>{fast ? "km/s" : "m/s"}</em>
        </strong>
        <span>
          {d.jumpState === 4
            ? "Quantum travel"
            : d.landed == null
              ? "—"
              : d.landed
                ? "Landed"
                : "Airborne"}{" "}
          · {["—", "NAV", "SCM", "Stealth"][d.mode || 0] || "—"}
        </span>
      </div>
      <svg viewBox="-72 -63 144 126" role="img" aria-label="Velocity gauge">
        <g fill="none" transform="rotate(140)">
          <circle
            r="51"
            stroke="#173b4c"
            strokeWidth="7"
            pathLength="360"
            strokeDasharray="260 360"
          />
          <circle
            r="51"
            stroke="#56e2fa"
            strokeWidth="7"
            pathLength="360"
            strokeDasharray={fill * 260 + " 360"}
          />
          {Array.from({ length: 41 }, (_, i) => (
            <path
              d={"M57 0H" + (i % 5 === 0 ? 64 : 60)}
              stroke={i <= 40 * fill ? "#a8fbff" : "#41677b"}
              strokeWidth="1.7"
              key={i}
              transform={"rotate(" + i * 6.5 + ")"}
            />
          ))}
          {v != null && (
            <path
              d="M45 0L32 4V-4Z"
              fill="#ffb868"
              transform={"rotate(" + fill * 260 + ")"}
            />
          )}
        </g>
        <text y="6">{d.boost == null ? "—" : num(d.boost * 100) + "%"}</text>
        <text y="21">BOOST</text>
        <text y="56">
          {scale >= 10000
            ? Math.round(scale / 1000).toLocaleString("en-US") + " KM/S"
            : scale + " M/S"}
        </text>
      </svg>
    </div>
  );
}
export function FlightBar({
  d,
  ground,
  flags: chips = true,
  callout,
}: {
  d: Data;
  ground: boolean;
  // The power and assist chips, shown on the Flight layout.
  flags?: boolean;
  // The newest flight log line, shown for a few seconds.
  callout?: { id: number; text: string; tone: string } | null;
}) {
  const w = d.warnings;
  const flags: [string, boolean | null | undefined][] = [
    ["ENG", d.engines],
    ["SHD", d.shieldPower],
    ["WPN", d.weaponsPower],
    ["COOL", d.cooling],
    ["CPL", d.coupled],
    ["ESP", d.esp],
  ];
  const active = (n?: number) => n != null && n >= 3 && n <= 6;
  const hazard = ground
    ? d.vitalHealth != null && d.vitalHealth < 0.3
      ? "Health critical"
      : d.oxygen != null && d.oxygen < 0.8
        ? "Low oxygen"
        : ""
    : active(w?.missile)
      ? "Missile warning"
      : active(w?.hit)
        ? "Impact warning"
        : d.health != null && d.health < 0.3
          ? "Hull critical"
          : d.shield != null && d.shield < 0.25 && !d.quiet?.shield
            ? "Low shields"
            : active(w?.proximity)
              ? "Proximity warning"
              : "";
  return (
    <div className={"system-bus" + (hazard ? " danger" : "")}>
      {hazard ? (
        <b role="alert">▲ {hazard}</b>
      ) : callout ? (
        <b key={callout.id} className={"callout " + callout.tone}>
          {callout.text}
        </b>
      ) : !chips ? null : ground ? (
        <b>
          {d.breathable == null
            ? "Atmosphere unknown"
            : d.breathable
              ? "Breathable"
              : "Unbreathable"}
        </b>
      ) : (
        flags.map(([name, on]) => (
          <span key={name} className={on == null ? "" : on ? "on" : "off"}>
            {name}
          </span>
        ))
      )}
    </div>
  );
}
type Equipment = {
  automatic?: boolean;
  at: string | null;
  slots: Record<string, string>;
};
const describe = (name: string) =>
  (
    ({
      gmni_rifle_ballistic_01: "Gemini S71",
      klwe_smg_energy_01: "K&W Lumin",
      crlf_medgun_01: "Medical gun",
      grin_multitool_01: "Multi-tool",
      grin_multitool_01_default_salvage_repair: "Salvage multi-tool",
    }) as Record<string, string>
  )[name] || name.replace(/(_\d+)+$/, "").replace(/_/g, " ");
export function SuitStatus({ d, editing }: { d: Data; editing: boolean }) {
  const [gear, set] = useState<Equipment>(),
    [notice, note] = useState("");
  const pending = React.useRef(false);
  async function load() {
    if (pending.current) return;
    pending.current = true;
    try {
      const r = await fetch("/api/gear");
      if (!r.ok) {
        set(undefined);
        note(
          r.status === 403
            ? "CONTROL pairing required"
            : "No saved snapshot · Run Import-Gear.ps1"
        );
        return;
      }
      const next: Equipment = await r.json();
      set((prev) =>
        JSON.stringify(prev) === JSON.stringify(next) ? prev : next
      );
      note("");
    } catch {
      note("Gear unavailable");
    } finally {
      pending.current = false;
    }
  }
  useEffect(() => {
    load();
    const timer = setInterval(() => {
      if (!document.hidden) load();
    }, 3000);
    return () => clearInterval(timer);
  }, []);
  const groups = [
    ["Helmet", "Armor_Helmet"],
    ["Torso", "Armor_Torso"],
    ["Arms", "Armor_Arms"],
    ["Legs", "Armor_Legs"],
    ["Suit", "Armor_Undersuit"],
    ["Pack", "backpack"],
    ["Right hand", "weapon_attach_hand_right"],
    ["Left hand", "weapon_attach_hand_left"],
    ["Sidearm", "wep_sidearm"],
    ["Weapon 1", "wep_stocked_1"],
    ["Weapon 2", "wep_stocked_2"],
    ["Weapon 3", "wep_stocked_3"],
    ["Utility 1", "utility_attach_1"],
    ["Utility 2", "utility_attach_2"],
  ];
  const slots = gear?.slots || {};
  return (
    <div className="suit-wrap">
      <div className="life">
        {(
          [
            ["Health", d.vitalHealth, "heart"],
            ["Blood O₂", d.oxygen, "oxygen"],
            ["Nutrition", d.nutrition, "food"],
            ["Hydration", d.hydration, "drop"],
          ] as [string, number | null | undefined, IconName][]
        ).map(([label, value, icon]) => (
          <Tile
            key={label}
            icon={icon}
            name={label}
            value={typeof value === "number" ? num(value * 100) : "—"}
            unit={typeof value === "number" ? "%" : undefined}
            tone={
              typeof value !== "number"
                ? undefined
                : value < 0.3
                  ? "bad"
                  : value < 0.6
                    ? "warn"
                    : "ok"
            }
          >
            <Scale
              fill
              value={value}
              marks={[
                [0, "0"],
                [0.5, "50"],
                [1, "100"],
              ]}
            />
          </Tile>
        ))}
      </div>
      <div className="body-fit">
        <Hologram
          key={gear?.automatic ? JSON.stringify(slots) : "manual"}
          revision={gear?.automatic ? JSON.stringify(slots) : undefined}
          d={d}
          gear={slots}
          suit
          editing={editing}
        />
        <div className="gear-list">
          <div className="kit-head">
            <small>Last reported gear</small>
            <button onClick={load}>Reload</button>
          </div>
          <p>
            {notice ||
              (gear?.at
                ? new Date(gear.at).toLocaleString()
                : "Simulation")}{" "}
            {gear?.automatic
              ? " · Auto · Removals may lag"
              : " · Snapshot may be stale"}
          </p>
          {groups.map(
            ([label, key]) =>
              slots[key] && (
                <div key={key} title={slots[key]}>
                  <span>{label}</span>
                  <strong>{describe(slots[key])}</strong>
                </div>
              )
          )}
        </div>
      </div>
      <div className="row pulse">
        <span>
          <Icon name="pulse" />
          Pulse
        </span>
        <svg
          viewBox="0 0 240 30"
          preserveAspectRatio="none"
          aria-hidden="true"
          className={d.pulse ? "beat" : undefined}
          style={
            d.pulse
              ? ({
                  "--beat": Math.max(0.3, 60 / d.pulse) + "s",
                } as React.CSSProperties)
              : undefined
          }
        >
          <path d="M0 18H34L40 13 46 18H58L62 22 68 2 74 27 79 18H94L102 11 110 18H154L160 13 166 18H178L182 22 188 2 194 27 199 18H214L222 11 230 18H240" />
        </svg>
        <strong>
          {num(d.pulse)} <em>BPM</em>
        </strong>
      </div>
    </div>
  );
}

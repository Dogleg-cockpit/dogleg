import React, { memo, useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";
import {
  Operations,
  Manifest,
  activity,
  operations,
  type Mode,
} from "./Industrial";
import "./work.css";
import { Velocity, FlightBar, SuitStatus } from "./Avionics";
import { Hologram } from "./Hologram";
import "./flight.css";
import { counted, useNames } from "./names";
import { useProfiles } from "./Profiles";
import { PanelBoard } from "./PanelBoard";
import { StatusBar, type Link } from "./StatusBar";
import { Icon, Scale, Tile, type IconName } from "./Icons";
import {
  FlightLog,
  WORN,
  Jump,
  target,
  Spark,
  canSpeak,
  threat,
  useCallouts,
  useExit,
  useTrail,
} from "./Live";

import { Crafting } from "./Crafting";
import { Handins } from "./Handins";
import { Runs } from "./Runs";
import { Career } from "./Career";
import { Rates } from "./Rates";
import { Atlas } from "./Atlas";
import { Planner } from "./Planner";
import { Items } from "./Items";
import { PricesPage } from "./Prices";
import { ShopsPage } from "./Shops";
import {
  Contracts,
  ContractsPage,
  OtherContracts,
  useContracts,
} from "./Contracts";
import { MiningPage, useRefinery } from "./Mining";
import { EarningsPage } from "./Earnings";
import { Recap } from "./Recap";
import { Preflight, PreflightChip, usePreflight, type Card } from "./Preflight";
import {
  FitName,
  Guard,
  PlaceMenu,
  nav,
  offers,
  useBack,
  useEscape,
  type Place,
} from "./Page";
import { Standby, idle } from "./Standby";
import { IncidentsPage, Notices, type Death, type Low } from "./Incidents";
import { FuelNote, useGoal, type Range } from "./Goal";
import Hangar from "./Hangar";
import Bindings from "./Bindings";
import { History, RecorderButtons } from "./History";
import { useAwake } from "./touch";
// After every page's own styles: what they all share.
import "./same.css";
// The game sends 20 frames a second and the app draws on each. A full page
// that never reads a frame draws again only when its own data changes,
// instead of running its filters with every one of them.
const ItemsPage = memo(Items),
  CraftingPage = memo(Crafting),
  HandinsPage = memo(Handins),
  RatesPage = memo(Rates),
  BindingsPage = memo(Bindings);
// Last, so it wins over the sizes the pages set for a mouse.
import "./touch.css";
export type Data = Partial<
  Record<
    | "jumpState"
    | "ambient"
    | "pulse"
    | "nutrition"
    | "hydration"
    | "vehicleType"
    | "radar"
    | "operator"
    | "role"
    | "doors"
    | "locks"
    | "distance"
    | "remaining"
    | "oxygen"
    | "vitalHealth"
    | "speed"
    | "heading"
    | "altitude"
    | "climb"
    | "g"
    | "shield"
    | "health"
    | "boost"
    | "h2"
    | "qt"
    | "fps"
    | "server"
    | "ping"
    | "gear"
    | "vtol"
    | "mode"
    | "decoy"
    | "noise"
    | "eta"
    | "spool"
    | "calibration"
    | "balance"
    | "gravity"
    | "pressure"
    | "bodyTemp"
    | "intoxication"
    | "radiation"
    | "crimeStat"
    | "gMax"
    | "density"
    | "gunfire"
    | "shaker"
    | "transform"
    | "frameMs"
    | "gpuMs"
    | "vram"
    | "loss"
    | "hitches",
    number | null
  > &
    Record<
      | "workspace"
      | "identity"
      | "vehicleClass"
      | "movement"
      | "giver"
      | "objective"
      | "progress"
      | "maker"
      | "ship"
      | "dest"
      | "aim"
      | "mission"
      | "location"
      | "shard"
      | "shardName"
      | "jurisdiction"
      | "preset"
      | "ready",
      string | null
    > &
    Record<
      | "breathable"
      | "armistice"
      | "shieldPower"
      | "weaponsPower"
      | "esp"
      | "engines"
      | "cooling"
      | "landed"
      | "lights"
      | "safe"
      | "boosting"
      | "boostCritical"
      | "spooled"
      | "coupled",
      boolean | null
    > & {
      warnings: Record<string, number> | null;
      // Warnings the flight mode explains, as alert rule and reason.
      quiet?: Record<string, string> | null;
      /** The check on taking the seat, while it should be on screen. */
      preflight?: Card | null;
      /** Fuel left as time and distance. */
      range?: Range | null;
      /** Players, read off the game's debug text. The age is in seconds. */
      crowd?: { shard: number; server: number; age: number } | null;
      /** The countdown to leave quantum travel, from src/spots.rs. */
      exit?: unknown;
      weaponIssue?: { text: string; short: string } | null;
      faces: number[] | null;
      pilotWeapons: string[] | null;
      guns?: {
        name: string;
        powered: boolean;
        ready: boolean;
        preset: boolean;
      }[];
    }
>;
type Frame = Link & {
  hold?: string | null;
  mock?: boolean;
  /** What just killed the player, while the pop-up is up. */
  death?: Death | null;
  /** Set while the gaming PC is short of memory. */
  memory?: Low | null;
  /** Changes when the gaming PC serves a new build of these pages. */
  ui?: number;
};
type Action = { id: string; category: string; holdable: boolean };
const dash = "—";
function fmt(n?: number | null, d = 0) {
  return n == null ? dash : n.toFixed(d);
}
// Minutes and seconds to arrival, with hours for the long hauls.
function clock(s?: number | null) {
  if (s == null || s < 0) return dash;
  const n = Math.round(s),
    two = (x: number) => String(x).padStart(2, "0");
  return n >= 3600
    ? `${Math.floor(n / 3600)}:${two(Math.floor((n % 3600) / 60))}:${two(n % 60)}`
    : `${Math.floor(n / 60)}:${two(n % 60)}`;
}
// The units the ship's own HUD uses: m, km, Mm and Gm.
function far(m?: number | null) {
  if (m == null || m < 0) return dash;
  return m < 1e3
    ? m.toFixed(0) + " m"
    : m < 1e6
      ? (m / 1e3).toFixed(1) + " km"
      : m < 1e9
        ? (m / 1e6).toFixed(1) + " Mm"
        : (m / 1e9).toFixed(2) + " Gm";
}
const jumps = ["", "Drive off", "Ready", "Spooling", "Traveling", "Cooldown"];
function pct(n?: number | null) {
  return n == null ? dash : fmt(n * 100) + "%";
}
function toggle(v?: boolean | null) {
  return v == null ? dash : v ? "On" : "Off";
}
function Row({
  name,
  value,
  icon,
  aside,
}: {
  name: string;
  value?: React.ReactNode;
  icon?: IconName;
  // A short note between the name and the reading.
  aside?: React.ReactNode;
}) {
  return (
    <div className="row">
      <span>
        {icon && <Icon name={icon} />}
        {name}
      </span>
      {aside}
      <strong>{value ?? dash}</strong>
    </div>
  );
}
const reserves: Record<string, IconName> = {
  Hydrogen: "fuel",
  "Quantum fuel": "atom",
  Boost: "bolt",
  "Vehicle health": "hull",
};
function Bar({
  name,
  value,
  note,
  children,
}: {
  name: string;
  value?: number | null;
  // Why there is no reading, such as "Engines off".
  note?: string | null;
  children?: React.ReactNode;
}) {
  return (
    <div
      className={
        "meter" +
        (name === "Vehicle health" && value != null && value <= WORN
          ? " worn"
          : "") +
        (value != null && value < 0.25 ? " low" : "")
      }
      title={
        name === "Vehicle health"
          ? "Combined equipment and structural health reported by the SDK"
          : undefined
      }
    >
      <Row
        name={name}
        icon={reserves[name]}
        aside={children}
        value={
          name === "Vehicle health" && value != null && value < 1
            ? (value > 0.99995 ? "<100" : (value * 100).toFixed(2)) + "%"
            : value == null && note
              ? note[0].toUpperCase() + note.slice(1)
              : pct(value)
        }
      />
      <div className="rail">
        <div
          style={{
            width:
              (value == null ? 0 : Math.min(1, Math.max(0, value)) * 100) + "%",
          }}
        />
      </div>
      <div className="rail-marks" aria-hidden="true">
        <span data-v="0" />
        <span data-v="25" />
        <span data-v="50" />
        <span data-v="75" />
        <span data-v="100" />
      </div>
    </div>
  );
}
function Stat({
  name,
  value,
  unit,
  icon,
  tone,
  children,
}: {
  name: string;
  value: string;
  unit: string;
  icon: IconName;
  tone?: string;
  children?: React.ReactNode;
}) {
  return (
    <div className={"stat" + (tone ? " " + tone : "")}>
      {children}
      <small>
        <Icon name={icon} />
        {name}
      </small>
      <div>
        {value} <em>{unit}</em>
      </div>
    </div>
  );
}
function Flight({
  d,
  modern,
  live,
}: {
  d: Data;
  modern?: boolean;
  live?: boolean;
}) {
  const heading = d.heading;
  // Close to the ground the height above terrain is the one that matters.
  const low =
    d.radar != null && d.radar > 0 && d.radar < 2500 && d.landed === false;
  const speeds = useTrail(live ? d.speed : null),
    heights = useTrail(live ? (low ? d.radar : d.altitude) : null),
    climbs = useTrail(live ? d.climb : null),
    pulls = useTrail(live ? d.g : null);
  return (
    <>
      <div className="tape">
        <svg viewBox="0 0 400 54" aria-label="Heading tape">
          {heading != null &&
            Array.from({ length: 23 }, (_, i) => {
              const deg = Math.floor(heading / 5) * 5 + (i - 11) * 5;
              return (
                <g
                  key={i}
                  transform={"translate(" + (200 + (deg - heading) * 4) + " 0)"}
                >
                  <path d={"M0 34v" + (deg % 15 === 0 ? 14 : 7)} />
                  {/* Clear of the reading in the middle, with air around
                      it, however narrow the panel draws the tape. */}
                  {deg % 15 === 0 &&
                    Math.abs(deg - heading) > 20 &&
                    Math.abs(deg - heading) < 46 && (
                      <text y="24">
                        {String((deg + 360) % 360).padStart(3, "0")}
                      </text>
                    )}
                </g>
              );
            })}
          <path fill="#58def1" d="M194 53l6-10 6 10Z" />
        </svg>
        <b>{heading == null ? dash : fmt(heading).padStart(3, "0") + "°"}</b>
      </div>
      {modern ? (
        <Velocity d={d} trail={<Spark points={speeds} floor={0} />} />
      ) : (
        <div className="speed">
          <small>Velocity</small>
          <div>
            {fmt(d.speed)} <em>m/s</em>
          </div>
        </div>
      )}
      <div className="stats">
        <Stat
          name={low ? "Radar alt" : "Altitude"}
          value={fmt(low ? d.radar : d.altitude)}
          unit="m"
          icon="peak"
          tone={low && d.radar! < 300 && (d.climb ?? 0) < -1 ? "near" : ""}
        >
          <Spark points={heights} />
        </Stat>
        <Stat name="Vertical" value={fmt(d.climb, 1)} unit="m/s" icon="climb">
          <Spark points={climbs} />
        </Stat>
        <Stat
          name="G-force"
          value={fmt(d.g, 1)}
          unit="G"
          icon="gforce"
          tone={d.g != null && Math.abs(d.g) >= 6 ? "near" : ""}
        >
          <Spark points={pulls} floor={0} />
        </Stat>
      </div>
    </>
  );
}
function Shield({ d }: { d: Data }) {
  const faces = d.faces || [],
    labels =
      faces.length === 1 ? ["Bubble"] : ["Front", "Back", "Left", "Right"];
  return (
    <div className="shield">
      <svg
        viewBox="-150 -118 300 236"
        role="img"
        aria-label="Shield distribution"
      >
        <defs>
          <pattern
            id="grid"
            width="12"
            height="12"
            patternUnits="userSpaceOnUse"
          >
            <path d="M12 0H0V12" stroke="#1b3342" fill="none" />
          </pattern>
        </defs>
        <circle r="87" fill="url(#grid)" stroke="#224557" />
        <circle r="73" fill="none" stroke="#32566b" strokeDasharray="2 5" />
        {Array.from({ length: 60 }, (_, i) => (
          <path
            key={i}
            d="M0 -83V-87"
            stroke="#416478"
            transform={"rotate(" + i * 6 + ")"}
          />
        ))}
        {faces.map((v, i) => {
          const arc = (2 * Math.PI * 78) / faces.length - 5,
            rot =
              (faces.length <= 4
                ? [0, 180, -90, 90][i]
                : (i * 360) / faces.length) -
              90 -
              (arc * 90) / (Math.PI * 78);
          return (
            <g key={i} transform={"rotate(" + rot + ")"}>
              {["#203947", v < 0.35 ? "#ff995c" : "#66e6f6"].map((c, j) => (
                <circle
                  key={j}
                  r="78"
                  fill="none"
                  stroke={c}
                  strokeWidth="5"
                  strokeDasharray={arc * (j ? v : 1) + " 500"}
                />
              ))}
            </g>
          );
        })}
        <g stroke="#87cfe0" strokeLinejoin="round" strokeWidth="1.1">
          {[1, -1].map((x) => (
            <g key={x} transform={"scale(" + x + " 1)"}>
              <path
                fill="#214657"
                d="M0 -56L7 -36 10 -11 24 3 26 -19 32 -14 35 9 50 26 48 34 31 29 29 43 21 43 18 27 11 25 9 47 0 43Z"
              />
              <path
                fill="#112b3b"
                d="M0 -42L4 -27 0 -17M0 31H6L8 9 4 -6H0M12 4L21 15 17 20 12 17ZM24 10L30 14 28 35H23Z"
              />
              <path d="M21 46H29M2 49H8" stroke="#65eafd" strokeWidth="3" />
            </g>
          ))}
        </g>
        {faces.map(
          (v, i) =>
            i < 4 && (
              <g
                key={i}
                transform={
                  "translate(" +
                  [0, 0, -118, 118][i] +
                  " " +
                  [-102, 102, 0, 0][i] +
                  ")"
                }
              >
                <text y="-4">{labels[i]}</text>
                <text y="11" className="reading">
                  {pct(v)}
                </text>
              </g>
            )
        )}
      </svg>
    </div>
  );
}
const names = [
  "Flight instruments",
  "Shield array",
  "Reserves",
  "Flight systems",
  "Navigation",
  "Armament",
  // Retired: frame rates, ping and shard live in the status footer.
  "Performance",
  "Suit status",
  "Field briefing",
  "Control deck",
  "Operations",
  "Load sheet",
  "Environment",
  "Flight log",
];
const icons: IconName[] = [
  "speed",
  "shield",
  "cells",
  "sliders",
  "pin",
  "target",
  "gauge",
  "suit",
  "brief",
  "sliders",
  "ops",
  "cargo",
  "globe",
  "log",
];
const layouts = {
  Flight: [0, 1, 2, 3, 4, 5, 13],
  Tablet: [3, 2, 1, 0, 5, 4, 13],
  Combat: [1, 5, 2, 0, 3, 13],
  Industrial: [10, 11, 4, 2, 0, 3, 1, 13],
};
export type Layout = keyof typeof layouts;
const remaining = (s: number) =>
  Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
/** `brief` keeps to three lines, for the Navigation panel in a ship. */
function Mission({ d, brief }: { d: Data; brief?: boolean }) {
  const contracts = React.useContext(Contracts);
  const count = contracts?.board?.active.length;
  const short = [
    d.progress,
    d.remaining != null && remaining(d.remaining) + " left",
  ].filter(Boolean);
  return (
    <div className={"mission" + (brief ? " brief" : "")}>
      <small className="mission-head">
        {brief && short.length ? short.join(" · ") : "Tracked mission"}
        {!!count && (
          <button onClick={contracts!.open}>
            {count} {count === 1 ? "contract" : "contracts"}
          </button>
        )}
      </small>
      <strong title={brief ? d.mission || undefined : undefined}>
        {d.mission || "No tracked mission reported"}
      </strong>
      {d.objective && (
        <p title={brief ? d.objective : undefined}>{d.objective}</p>
      )}
      {!brief && d.giver && <Row name="From" value={d.giver} />}
      {!brief && d.progress && <Row name="Objectives" value={d.progress} />}
      {!brief && d.remaining != null && (
        <Row name="Time left" value={remaining(d.remaining)} />
      )}
    </div>
  );
}
function Armament({ d, modern }: { d: Data; modern: boolean }) {
  const label = useNames([
    ...(d.guns || []).map((g) => g.name),
    ...(d.pilotWeapons || []),
  ]);
  const fault = [3, 4, 5, 6].includes(d.warnings?.weapons ?? 0);
  return (
    <>
      {modern && fault && !d.quiet?.weapons && (
        <div className="weapon-warning" role="alert">
          ▲ Weapons · {(d.warnings?.weapons ?? 0) >= 5 ? "Major" : "Minor"} ·{" "}
          {d.weaponIssue?.text || "No cause reported by the ship"}
        </div>
      )}
      {modern && fault && d.quiet?.weapons && (
        <div className="weapon-note">
          Weapon warning · Expected in {d.quiet.weapons}
        </div>
      )}
      <div className="arm-stats">
        <Row name="Weapons ready" value={d.ready} />
        <Row name="Decoys" value={d.decoy} />
        <Row name="Noise" value={d.noise} />
      </div>
      {modern && d.guns?.length ? (
        <div className="gun-list">
          {d.guns.map((gun, i) => (
            <div
              className="gun"
              key={i}
              title={
                gun.name +
                " · " +
                (gun.preset ? "In preset" : "Outside preset") +
                " · Individual health unavailable"
              }
            >
              <small>{String(i + 1).padStart(2, "0")}</small>
              <span>{gun.name ? label(gun.name) : "Unnamed weapon"}</span>
              {!gun.preset && <small>OUT</small>}
              <b
                className={
                  !gun.powered ? "off" : gun.ready ? "ready" : undefined
                }
              >
                {!gun.powered ? "OFF" : gun.ready ? "READY" : "WAIT"}
              </b>
            </div>
          ))}
          <small>Gun health unavailable</small>
        </div>
      ) : modern && d.pilotWeapons?.length ? (
        <div className="weapon-banks">
          {counted(d.pilotWeapons, label).map((line) => (
            <div key={line}>{line}</div>
          ))}
        </div>
      ) : null}
    </>
  );
}
function Panel({
  id,
  d,
  modern = false,
  editing = false,
  live = false,
}: {
  id: number;
  d: Data;
  modern?: boolean;
  editing?: boolean;
  // Live telemetry, as opposed to a sample from a recording.
  live?: boolean;
}) {
  const deploy = (v?: number | null) =>
    ["", "Retracted", "Deploying", "Deployed", "Retracting"][v ?? 0] || dash;
  // How a tile is lit: on, off, or moving between the two.
  const moving = (v?: number | null) =>
    ["", "off", "moving", "on", "moving"][v ?? 0] || "";
  const lit = (v?: boolean | null) => (v == null ? "" : v ? "on" : "off");
  return (
    <>
      {id === 0 ? (
        <Flight d={d} modern={modern} live={live} />
      ) : id === 1 ? (
        modern ? (
          <Hologram key={d.vehicleClass || d.ship} d={d} editing={editing} />
        ) : (
          <Shield d={d} />
        )
      ) : id === 2 ? (
        <>
          <Bar name="Hydrogen" value={d.h2} note={d.quiet?.h2}>
            {live && <FuelNote range={d.range} tank="h2" />}
          </Bar>
          <Bar name="Quantum fuel" value={d.qt}>
            {live && <FuelNote range={d.range} tank="qt" />}
          </Bar>
          <Bar name="Boost" value={d.boost} />
          <Bar name="Vehicle health" value={d.health} />
        </>
      ) : id === 3 ? (
        <div className="systems">
          {(
            [
              ["Gear", deploy(d.gear), "gear", moving(d.gear)],
              ["VTOL", deploy(d.vtol), "vtol", moving(d.vtol)],
              ["Lights", toggle(d.lights), "lamp", lit(d.lights)],
              ["Coupled", toggle(d.coupled), "link", lit(d.coupled)],
              ["G-safe", toggle(d.safe), "guard", lit(d.safe)],
              [
                "Master mode",
                ["", "NAV", "SCM", "Stealth"][d.mode ?? 0] || dash,
                "dial",
                d.mode ? "on" : "",
              ],
            ] as [string, string, IconName, string][]
          ).map(([a, b, icon, tone]) => (
            <div key={a} className={tone || undefined}>
              <small>
                <Icon name={icon} />
                {a}
              </small>
              <strong>{b}</strong>
            </div>
          ))}
        </div>
      ) : id === 4 ? (
        <>
          <Row name="Location" icon="pin" value={d.location || dash} />
          {live && [3, 4, 5].includes(d.jumpState ?? 0) ? (
            <Jump d={d} />
          ) : (
            <>
              <Row
                name="Quantum drive"
                icon="atom"
                value={
                  (jumps[d.jumpState ?? 0] || dash) +
                  (d.jumpState === 3 && d.spool != null
                    ? " · " + pct(d.spool)
                    : "")
                }
              />
              <Row name="Quantum target" icon="target" value={target(d) || dash} />
              <Row
                name="Arrival in"
                icon="dial"
                value={
                  clock(d.eta) +
                  (d.distance == null ? "" : " · " + far(d.distance))
                }
              />
            </>
          )}
          <Mission d={d} brief />
        </>
      ) : id === 5 ? (
        <Armament d={d} modern={modern} />
      ) : (
        <Environment d={d} />
      )}
    </>
  );
}
// What the game reports about the pilot's surroundings. Each tile is one
// reading and stays a dash while the game sends none.
function Environment({ d }: { d: Data }) {
  const drug =
    d.intoxication == null
      ? dash
      : ["Clear", "Mild", "Intoxicated", "Overdosed"][d.intoxication] ||
        String(d.intoxication);
  return (
    <div className="surroundings">
      <Tile
        icon="air"
        name="Atmosphere"
        value={
          d.breathable == null
            ? dash
            : d.breathable
              ? "Breathable"
              : "Unbreathable"
        }
        tone={
          d.breathable == null ? "word" : d.breathable ? "word ok" : "word warn"
        }
      />
      <Tile
        icon="thermo"
        name="Outside"
        value={fmt(d.ambient, 1)}
        unit={d.ambient == null ? undefined : "°C"}
      >
        <Scale
          value={d.ambient}
          min={-100}
          max={100}
          tone="heat"
          marks={[
            [-100, "-100"],
            [-50, "-50"],
            [0, "0"],
            [50, "50"],
            [100, "100"],
          ]}
        />
      </Tile>
      <Tile
        icon="gauge"
        name="Pressure"
        value={fmt(d.pressure, 2)}
        unit={d.pressure == null ? undefined : "atm"}
      >
        <Scale
          value={d.pressure}
          max={2}
          marks={[
            [0, "0"],
            [1, "1 atm"],
            [2, "2"],
          ]}
        />
      </Tile>
      <Tile
        icon="gravity"
        name="Gravity"
        value={fmt(d.gravity, 2)}
        unit={d.gravity == null ? undefined : "G"}
      >
        <Scale
          value={d.gravity}
          max={2}
          marks={[
            [0, "0"],
            [1, "1 G"],
            [2, "2"],
          ]}
        />
      </Tile>
      <Tile
        icon="radiation"
        name="Radiation"
        value={fmt(d.radiation, 3)}
        tone={d.radiation ? "warn" : undefined}
      />
      <Tile
        icon="thermo"
        name="Body temp"
        value={fmt(d.bodyTemp, 1)}
        unit={d.bodyTemp == null ? undefined : "°C"}
      >
        <Scale
          value={d.bodyTemp}
          min={33}
          max={41}
          tone="heat"
          marks={[
            [33, "33"],
            [35, "35"],
            [37, "37"],
            [39, "39"],
            [41, "41"],
          ]}
        />
      </Tile>
      <Tile
        icon="shield"
        name="Zone"
        value={
          d.armistice == null
            ? dash
            : d.armistice
              ? "Armistice"
              : "No armistice"
        }
        tone={d.armistice ? "word ok" : "word"}
      />
      <Tile
        icon="scales"
        name="Law"
        value={d.armistice == null ? dash : d.jurisdiction || "No jurisdiction"}
        tone="word"
      />
      <Tile
        icon="star"
        name="CrimeStat"
        value={d.crimeStat == null ? dash : String(d.crimeStat)}
        tone={d.crimeStat ? "warn" : undefined}
      >
        <div className="pips" data-on={d.crimeStat ?? 0}>
          {[1, 2, 3, 4, 5].map((n) => (
            <i key={n} className={(d.crimeStat ?? 0) >= n ? "on" : ""} />
          ))}
        </div>
      </Tile>
      <Tile
        icon="flask"
        name="Drug level"
        value={drug}
        tone={d.intoxication ? "word warn" : "word"}
      >
        <div className="pips">
          {[1, 2, 3].map((n) => (
            <i key={n} className={(d.intoxication ?? 0) >= n ? "on" : ""} />
          ))}
        </div>
      </Tile>
    </div>
  );
}
type DeckUpdate = ((f: Frame) => void) & { dispose: () => void };
declare global {
  interface Window {
    DoglegDeck: (root: HTMLElement, tablet: boolean) => DeckUpdate;
  }
}
function Cockpit({ frame, tablet }: { frame: Frame; tablet: boolean }) {
  const root = React.useRef<HTMLDivElement>(null);
  const update = React.useRef<DeckUpdate | null>(null);
  useEffect(() => () => update.current?.dispose(), []);
  useEffect(() => {
    if (root.current && !update.current)
      update.current = window.DoglegDeck(root.current, tablet);
    update.current?.(frame);
  }, [frame, tablet]);
  return <div ref={root} />;
}
type Drawer =
  | "contracts"
  | "blueprints"
  | "prices"
  | "shops"
  | "mining"
  | "earnings"
  | "incidents"
  | null;
function App() {
  const [f, set] = useState<Frame>({ status: "Connecting" }),
    [locked, lock] = useState(false),
    [bad, error] = useState(""),
    [pairing, setPairing] = useState(false),
    [simulator, setSimulator] = useState(false),
    [mode, setMode] = useState<Mode>(
      () =>
        operations.find((m) => m === localStorage.getItem("industrial.mode")) ||
        "Auto"
    ),
    [hangar, openHangar] = useState(false),
    [binds, openBinds] = useState(false),
    [items, openItems] = useState(false),
    [crafting, openCrafting] = useState(false),
    [handing, openHandins] = useState(false),
    [runs, openRuns] = useState(false),
    [career, openCareer] = useState(false),
    [rates, openRates] = useState(false),
    [atlas, openAtlas] = useState(false),
    [planner, openPlanner] = useState(false),
    [history, review] = useState<boolean | number>(false),
    [settings, edit] = useState(false),
    [actions, list] = useState<Action[] | null>(null);
  // The same functions on every draw, so those pages can tell that nothing
  // of theirs changed.
  const shut = useMemo(
    () => ({
      items: () => openItems(false),
      crafting: () => openCrafting(false),
      handins: () => openHandins(false),
      rates: () => openRates(false),
      binds: () => openBinds(false),
    }),
    []
  );
  const [base, choose] = useState<Layout>(() => {
    const x = localStorage.getItem("layout") as Layout;
    return Object.keys(layouts).includes(x)
      ? x
      : innerWidth <= 1024
        ? "Tablet"
        : "Flight";
  });
  useEffect(() => {
    localStorage.setItem("layout", base);
  }, [base]);
  useEffect(() => {
    if (locked) return;
    let es: EventSource | undefined,
      closed = false,
      timer: number;
    function start() {
      fetch("/api/actions")
        .then(async (r) => {
          if (closed) return;
          if (r.status === 401) {
            lock(true);
            return;
          }
          if (!r.ok) throw Error();
          es = new EventSource("/api/events");
          es.onmessage = (e) => {
            const next: Frame = JSON.parse(e.data);
            set(next);
            clearTimeout(timer);
            if (!next.data) return;
            timer = window.setTimeout(
              () => set({ status: "Waiting for host" }),
              6500
            );
          };
          es.onerror = () => {
            es?.close();
            clearTimeout(timer);
            set({ status: "Host offline" });
            timer = window.setTimeout(start, 2000);
          };
        })
        .catch(() => {
          if (!closed) {
            set({ status: "Host offline" });
            timer = window.setTimeout(start, 2000);
          }
        });
    }
    start();
    return () => {
      closed = true;
      es?.close();
      clearTimeout(timer);
    };
  }, [locked]);
  // The real server may come back and know this browser.
  useEffect(() => {
    if (!locked) return;
    let closed = false;
    async function look() {
      try {
        const r = await fetch("/api/actions", { cache: "no-store" });
        const body = await r.json().catch(() => null);
        if (closed) return;
        if (r.ok) lock(false);
        else if (r.status === 401) setSimulator(body?.mock === true);
      } catch {}
    }
    look();
    const timer = window.setInterval(look, 3000);
    return () => {
      closed = true;
      clearInterval(timer);
    };
  }, [locked]);
  useEffect(() => {
    if (settings)
      fetch("/api/actions")
        .then((r) => r.json())
        .then(list)
        .catch(() => list(null));
  }, [settings, f.status]);
  const profiles = useProfiles(f.data || {}, settings, locked, base, choose);
  const { d, ground, layout } = profiles;
  const { board, mark, problem } = useContracts(!locked);
  // These were drawers over the right edge. Each is a page of its own now,
  // and one of them is open at a time.
  const [drawer, pull] = useState<Drawer>(null),
    slide = (name: Drawer) => pull(name),
    prints = drawer === "blueprints",
    briefed = drawer === "contracts" || prints,
    prices = drawer === "prices",
    shops = drawer === "shops",
    mining = drawer === "mining",
    earnings = drawer === "earnings",
    incidents = drawer === "incidents";
  useEffect(() => {
    window.DoglegShops.open = () => pull("shops");
  }, []);
  const goal = useGoal(!locked, earnings);
  // Only while the game sends readings, so a tablet left alone goes to sleep.
  useAwake(!!f.data);
  const [recap, setRecap] = useState<{ id?: number; auto?: boolean } | null>(
    null
  );
  // Load a new build once its files have settled and nothing is being edited.
  const busy =
    settings ||
    hangar ||
    binds ||
    briefed ||
    items ||
    crafting ||
    handing ||
    runs ||
    career ||
    rates ||
    atlas ||
    planner ||
    mining ||
    earnings ||
    incidents ||
    prices ||
    shops ||
    !!recap ||
    !!history;
  // The recap opens when the game closes after some play, unless something
  // else is open, and makes room again when the game is back.
  const played = React.useRef(0),
    inPlay = !!f.data && ["Connected", "On foot", "EVA"].includes(f.status);
  useEffect(() => {
    if (inPlay) {
      played.current ||= Date.now();
      setRecap((r) => (r?.auto ? null : r));
      return;
    }
    if (f.status !== "Disconnected" || !played.current || busy) return;
    const timer = window.setTimeout(() => {
      if (Date.now() - played.current >= 5 * 60000) setRecap({ auto: true });
      played.current = 0;
    }, 8000);
    return () => clearTimeout(timer);
  }, [inPlay, f.status, busy]);
  useEffect(() => {
    // The page's own mark is in the start page it was made from. The first
    // frame's would be the server's, which a page brought back from what the
    // browser kept would take for its own and stay old.
    if (!f.ui || !window.DoglegVersion.stale(f.ui) || busy) return;
    const ui = f.ui,
      timer = window.setInterval(() => window.DoglegVersion.renew(ui), 6000);
    return () => clearInterval(timer);
  }, [f.ui, busy]);
  const refined = useRefinery(!locked);
  // Every place the laptop can show, once: the Standby screen, the menu on
  // each page and Go to in each drawer all read this list.
  const leave = () => {
      setRecap(null);
      openBinds(false);
      openHandins(false);
      openRuns(false);
      openCareer(false);
      openRates(false);
      openAtlas(false);
      openPlanner(false);
      openCrafting(false);
      openItems(false);
      openHangar(false);
      review(false);
    },
    page = (open: () => void) => () => {
      leave();
      pull(null);
      open();
    },
    beside = (name: Drawer) => () => {
      leave();
      pull(name);
    },
    // Straight to the cockpit, from a page that was opened from another.
    home = () => {
      leave();
      pull(null);
    };
  const place = (
    id: string,
    group: string,
    icon: IconName,
    name: string,
    note: string,
    open: () => void
  ): Place => ({ id, group, icon, name, note, open });
  const places = [
    place(
      "cockpit",
      "Flying",
      "gauge",
      "Cockpit",
      "Instruments and keys",
      page(() => {})
    ),
    place(
      "hangar",
      "Flying",
      "hangar",
      "Hangar",
      "Your fleet and its flights",
      page(() => openHangar(true))
    ),
    place(
      "recorder",
      "Flying",
      "disc",
      "Flight recorder",
      "Replay, compare and performance",
      page(() => review(true))
    ),
    place(
      "rates",
      "Flying",
      "gauge",
      "Performance",
      "Your FPS over time, by session, ship and place",
      page(() => openRates(true))
    ),
    place(
      "incidents",
      "Flying",
      "heart",
      "Incidents",
      "Deaths, crashes and this PC's memory",
      beside("incidents")
    ),
    place(
      "bindings",
      "Flying",
      "keys",
      "Bindings",
      "Every key, stick and dash control",
      page(() => openBinds(true))
    ),
    place(
      "career",
      "Flying",
      "medal",
      "Career",
      "Your hours, ships, ribbons and milestones",
      page(() => openCareer(true))
    ),
    place(
      "atlas",
      "Flying",
      "orbit",
      "Star map",
      "Everywhere you have been, and every jump between",
      page(() => openAtlas(true))
    ),
    place(
      "planner",
      "Jobs",
      "dial",
      "Session plan",
      "What to do with the time you have",
      page(() => openPlanner(true))
    ),
    place(
      "contracts",
      "Jobs",
      "brief",
      "Contracts",
      "Accepted and finished",
      beside("contracts")
    ),
    place(
      "blueprints",
      "Jobs",
      "print",
      "Blueprints",
      "What you have and what to find",
      beside("blueprints")
    ),
    place(
      "handins",
      "Jobs",
      "hand",
      "Hand-ins",
      "Easy missions with what you own, and Wikelo",
      page(() => openHandins(true))
    ),
    place(
      "runs",
      "Jobs",
      "log",
      "Mission runs",
      "Your time, rep and blueprints per contract",
      page(() => openRuns(true))
    ),
    place(
      "mining",
      "Jobs",
      "ops",
      "Mining tools",
      offers("rocks")
        ? "Find ore, rocks, lasers and refinery timers"
        : "Refinery timers",
      beside("mining")
    ),
    place(
      "items",
      "Goods and money",
      "cargo",
      "Items",
      "Everything you own, and where",
      page(() => openItems(true))
    ),
    place(
      "crafting",
      "Goods and money",
      "craft",
      "Crafting",
      "What you can build, and what is missing",
      page(() => openCrafting(true))
    ),
    place(
      "shops",
      "Goods and money",
      "coins",
      "While you're here",
      "What the shops at your station sell, and what fits your ship",
      beside("shops")
    ),
    place(
      "prices",
      "Goods and money",
      "coins",
      "Prices",
      "What goods sell for, and where",
      beside("prices")
    ),
    place(
      "earnings",
      "Goods and money",
      "scales",
      "Earnings",
      "Jobs, ship costs and play sessions",
      beside("earnings")
    ),
    place(
      "recap",
      "Goods and money",
      "log",
      "Last session",
      "What you earned, flew and finished",
      page(() => setRecap({}))
    ),
  ].filter((p) => offers(p.id));
  nav.places = places;
  nav.here = drawer || "cockpit";
  // The browser's Back leaves a page for the cockpit, and the recap for the
  // Earnings page it was opened from.
  useBack(
    !locked &&
      !!(
        drawer ||
        recap ||
        binds ||
        career ||
        rates ||
        atlas ||
        planner ||
        runs ||
        handing ||
        crafting ||
        items ||
        hangar ||
        history
      ),
    () => {
      leave();
      pull(null);
    }
  );
  useBack(!locked && !!recap && earnings, () => setRecap(null));
  const shell = (
    here: string,
    name: string,
    back: () => void,
    body: React.ReactNode
  ) => {
    nav.here = here;
    return (
      <>
        <Guard name={name} back={back}>
          {body}
        </Guard>
        <Notices f={f} rentals={goal?.rentals} />
        <StatusBar f={f} />
      </>
    );
  };
  // The log follows the game, never a layout preview.
  const callouts = useCallouts(f.data, f.sequence);
  useExit(f.data?.exit, f.sequence, callouts.voice);
  const edge = f.data && !profiles.sample ? threat(f.data, ground) : "";
  const operation = activity(mode, d);
  const traveling = d.jumpState === 4 && !settings && !profiles.sample;
  // With no game to show, the board of empty readings gives way to one
  // screen that says why. Arranging panels still shows the board.
  const standby = idle(f.status, !!f.data) && !settings && !profiles.sample;
  // The pre-flight check belongs to the game's own frame and a ship's seat.
  const check = usePreflight(
    !settings && !ground && !profiles.sample ? f.data?.preflight : null
  );
  // Leaving the cockpit for one of these pages sends the card to its button.
  useEffect(() => {
    if (drawer) check.close();
  }, [drawer]);
  // Escape leaves a page. Bindings keeps the
  // key for its own press-to-find, and has its Back button.
  useEscape(
    locked || binds
      ? null
      : recap
        ? () => setRecap(null)
        : history
          ? () => review(false)
          : hangar
            ? () => openHangar(false)
            : items
              ? () => openItems(false)
              : crafting
                ? () => openCrafting(false)
                : handing
                  ? () => openHandins(false)
                  : runs
                    ? () => openRuns(false)
                    : career
                      ? () => openCareer(false)
                      : rates
                        ? () => openRates(false)
                        : atlas
                          ? () => openAtlas(false)
                          : planner
                            ? () => openPlanner(false)
                            : drawer
                              ? () => pull(null)
                              : check.open
                                ? check.close
                                : null
  );
  const sheetKey = JSON.stringify([
    "load",
    !!f.mock,
    d.vehicleClass || d.ship || "unknown",
    operation,
  ]);
  if (locked)
    return (
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const fields = new FormData(e.currentTarget);
          const code = String(fields.get("code"))
            .replace(/[\s-]/g, "")
            .toLowerCase();
          if (pairing) return;
          setPairing(true);
          error("");
          try {
            const r = await fetch("/pair", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({
                code,
                remember: fields.has("remember"),
                name: fields.get("device") || "Laptop",
              }),
            });
            if (!r.ok) {
              error(
                r.status === 401
                  ? "Code rejected. The codes change at every start: look them up again under Pair a device on the PC."
                  : r.status === 429
                    ? "Too many wrong codes. Wait 10 minutes and try again."
                    : "Pairing failed (HTTP " +
                      r.status +
                      "). Check the server."
              );
              return;
            }
            const check = await fetch("/api/deck", { cache: "no-store" });
            if (check.ok) lock(false);
            else if (check.status === 401)
              error(
                "Code accepted, but this browser did not return a valid session. Check cookies for this site and refresh."
              );
            else
              error(
                "Session check failed (HTTP " +
                  check.status +
                  "). Refresh to reconnect."
              );
          } catch {
            error("Connection interrupted. Refresh to reconnect.");
          } finally {
            setPairing(false);
          }
        }}
      >
        <h1>Dogleg</h1>
        {simulator && (
          <p>
            Dogleg is running its simulator, which keeps its own pairings. Your
            saved pairing is for the real game. Start it with{" "}
            <b>Start-Live.cmd</b> on the PC and this page comes back by itself.
          </p>
        )}
        {window.DoglegVersion.code ? (
          <p>
            The code came with the link. Press <b>Pair display</b>.
          </p>
        ) : (
          <p>
            Type the 8 digits the PC shows, without spaces: CONTROL for buttons,
            display only for viewing. On the PC they are under{" "}
            <b>Pair a device</b> in the menu of the Dogleg icon beside the
            clock, or in the Dogleg window.
          </p>
        )}
        <input
          name="code"
          defaultValue={window.DoglegVersion.code}
          required
          autoComplete="off"
          aria-label="Pairing code"
        />
        {location.protocol === "https:" && (
          <div className="remember">
            <label>
              <input type="checkbox" name="remember" defaultChecked /> Remember
              this device for 180 days
            </label>
            <input
              name="device"
              aria-label="Device name"
              placeholder="Device name"
              maxLength={40}
              defaultValue="Laptop"
            />
          </div>
        )}
        <button disabled={pairing}>
          {pairing ? "Checking…" : "Pair display"}
        </button>
        {bad && <p role="alert">{bad}</p>}
      </form>
    );
  if (recap)
    return shell(
      "recap",
      "Last session",
      () => setRecap(null),
      <Recap
        session={recap.id}
        mock={!!f.mock}
        back={() => setRecap(null)}
        home={home}
        from={earnings ? "Earnings" : undefined}
      />
    );
  if (binds && !history)
    return shell(
      "bindings",
      "Bindings",
      () => openBinds(false),
      <BindingsPage mock={!!f.mock} back={shut.binds} />
    );
  if (career)
    return shell(
      "career",
      "Career",
      () => openCareer(false),
      <Career mock={!!f.mock} back={() => openCareer(false)} />
    );
  if (rates)
    return shell(
      "rates",
      "Performance",
      () => openRates(false),
      <RatesPage mock={!!f.mock} back={shut.rates} />
    );
  if (atlas)
    return shell(
      "atlas",
      "Star map",
      () => openAtlas(false),
      <Atlas mock={!!f.mock} back={() => openAtlas(false)} />
    );
  if (planner)
    return shell(
      "planner",
      "Session plan",
      () => openPlanner(false),
      <Planner mock={!!f.mock} back={() => openPlanner(false)} />
    );
  if (runs)
    return shell(
      "runs",
      "Mission runs",
      () => openRuns(false),
      <Runs mock={!!f.mock} back={() => openRuns(false)} />
    );
  if (handing)
    return shell(
      "handins",
      "Hand-ins",
      () => openHandins(false),
      <HandinsPage mock={!!f.mock} back={shut.handins} />
    );
  if (crafting)
    return shell(
      "crafting",
      "Crafting",
      () => openCrafting(false),
      <CraftingPage mock={!!f.mock} back={shut.crafting} />
    );
  if (items)
    return shell(
      "items",
      "Items",
      () => openItems(false),
      <ItemsPage mock={!!f.mock} back={shut.items} />
    );
  if (hangar && !history)
    return shell(
      "hangar",
      "Hangar",
      () => openHangar(false),
      <Hangar
        current={f.data || {}}
        mock={!!f.mock}
        back={() => openHangar(false)}
        replay={(id) => review(id)}
        earnings={beside("earnings")}
      />
    );
  if (history)
    return shell(
      "recorder",
      "Flight recorder",
      () => review(false),
      <History
        mock={!!f.mock}
        initial={typeof history === "number" ? history : undefined}
        back={() => review(false)}
        home={home}
        instruments={(sample) => (
          <>
            {[0, 1, 2].map((id) => (
              <section key={id}>
                <h2>
                  <Icon name={icons[id]} />
                  {names[id]}
                  {id === 1 && <b>{pct(sample.shield)}</b>}
                </h2>
                <Panel d={sample} id={id} />
              </section>
            ))}
          </>
        )}
      />
    );
  if (prices)
    return shell(
      "prices",
      "Prices",
      () => pull(null),
      <PricesPage mock={!!f.mock} close={() => pull(null)} />
    );
  if (shops)
    return shell(
      "shops",
      "While you're here",
      () => pull(null),
      <ShopsPage mock={!!f.mock} close={() => pull(null)} />
    );
  if (mining)
    return shell(
      "mining",
      "Mining tools",
      () => pull(null),
      <MiningPage mock={!!f.mock} close={() => pull(null)} />
    );
  if (earnings)
    return shell(
      "earnings",
      "Earnings",
      () => pull(null),
      <EarningsPage
        mock={!!f.mock}
        close={() => pull(null)}
        recap={(id) => setRecap({ id })}
      />
    );
  if (incidents)
    return shell(
      "incidents",
      "Incidents",
      () => pull(null),
      <IncidentsPage mock={!!f.mock} close={() => pull(null)} />
    );
  if (briefed)
    return shell(
      prints ? "blueprints" : "contracts",
      prints ? "Blueprints" : "Contracts",
      () => pull(null),
      <ContractsPage
        mock={!!f.mock}
        board={board}
        mark={mark}
        problem={problem}
        mission={d.mission}
        left={d.remaining != null ? remaining(d.remaining) : undefined}
        prints={prints}
        setPrints={(on) => pull(on ? "blueprints" : "contracts")}
        runs={page(() => openRuns(true))}
        close={() => pull(null)}
      />
    );
  return (
    <Contracts.Provider
      value={{
        board,
        open: () => pull("contracts"),
      }}
    >
      <main
        className={
          "cockpit " +
          layout +
          (ground ? " walking" : "") +
          (!ground && (d.gunfire ?? 0) > 0.05 ? " firing" : "")
        }
      >
        {edge && <div className={"threat " + edge} aria-hidden="true" />}
        <header className={traveling ? "traveling" : undefined}>
          <div className="brand">
            <i />
            DOG<span>LEG</span>
            {offers("earnings") && (
              <button
                className="wallet"
                title="aUEC balance, as the game reports it. Open session earnings. Shown only on paired devices and saved only on the gaming PC."
                onClick={() => slide("earnings")}
              >
                {d.balance == null ? dash : d.balance.toLocaleString("en-US")}
                <small>aUEC</small>
                <em>Earnings</em>
                {goal?.goal && d.balance != null && (
                  <span
                    className="wallet-goal"
                    title={"Saving for " + goal.goal.name}
                  >
                    <i
                      style={{
                        width:
                          Math.min(100, (100 * d.balance) / goal.goal.price) +
                          "%",
                      }}
                    />
                  </span>
                )}
              </button>
            )}
          </div>
          {/* The same list as on every other page, in the same corner. */}
          <PlaceMenu title="Cockpit" />
          <nav>
            {(Object.keys(layouts) as Layout[]).map((l) => (
              <button
                key={l}
                aria-pressed={l === layout}
                onClick={() => profiles.choose(l)}
              >
                {l}
              </button>
            ))}
          </nav>
          {offers("incidents") && (
            <button
              className="tool"
              title="Deaths, game crashes and the PC's memory"
              onClick={() => slide("incidents")}
            >
              <Icon name="heart" />
              Incidents
            </button>
          )}
          {offers("recorder") && (
            <RecorderButtons open={() => review(true)} />
          )}
          {canSpeak() && (
            <button
              className="tool voice"
              aria-pressed={callouts.voice}
              title="Speak the flight log: gear, modes, jumps, shields and warnings"
              onClick={callouts.toggleVoice}
            >
              <Icon name="voice" />
              <span>Voice</span>
            </button>
          )}
          {offers("tablet") && (
            <a
              className="ipad-link"
              href="/ipad.html?edit=1"
              target="_blank"
              rel="noopener"
              title="Arrange the iPad's keys and alerts from this PC, in a new tab"
            >
              <Icon name="tablet" />
              Edit iPad
            </a>
          )}
          <button
            className="tool arrange"
            title="Arrange panels and keys, and pick the ship model"
            onClick={() => {
              profiles.open(!settings);
              edit(!settings);
            }}
          >
            <Icon name="sliders" />
            {settings ? "Done" : "Customize"}
          </button>
          {/* In the corner where the map has its way back, so one spot
              switches both ways. */}
          {traveling && offers("atlas") && (
            <button
              className="tool to-map"
              title="Follow this jump on the star map"
              onClick={() => openAtlas(true)}
            >
              <Icon name="orbit" />
              Star map
            </button>
          )}
        </header>
        <div className="identity">
          <div>
            <small
              className={!ground && d.identity === "log" ? undefined : "maker"}
            >
              {standby
                ? "No game readings"
                : ground
                  ? "Player telemetry"
                  : d.identity === "log"
                    ? "Named from the game log · the game sends no vehicle readings here"
                    : d.maker || "Vehicle telemetry"}
            </small>
            <FitName
              text={
                standby
                  ? "Standby"
                  : ground
                    ? d.movement
                    : d.ship || "No vehicle"
              }
            />
          </div>
          {!standby && (layout === "Flight" || callouts.latest) && (
            <FlightBar
              d={d}
              ground={ground}
              flags={layout === "Flight"}
              callout={callouts.latest}
            />
          )}
          <aside>
            {offers("contracts") && (
              <button
                className="tool"
                title="Accepted and finished contracts, from the game log"
                onClick={() => slide("contracts")}
              >
                <Icon name="brief" />
                Contracts{board?.active.length ? " " + board.active.length : ""}
              </button>
            )}
            {offers("blueprints") && (
              <button
                className="tool prints"
                title="Blueprints you have, the ones to find and what each needs"
                onClick={() => slide("blueprints")}
              >
                <Icon name="print" />
                Blueprints
              </button>
            )}
            {offers("handins") && (
              <button
                className="tool"
                title="Missions that take goods you already own, and how far along each Wikelo trade is"
                onClick={() => openHandins(true)}
              >
                <Icon name="hand" />
                Hand-ins
              </button>
            )}
            {offers("items") && (
              <button
                className="tool lead"
                title="Everything you own: items, materials, supplies and Stor-Alls"
                onClick={() => openItems(true)}
              >
                <Icon name="cargo" />
                Items
              </button>
            )}
            {offers("crafting") && (
              <button
                className="tool"
                title="What you can build with your blueprints and materials, and where to get the rest"
                onClick={() => openCrafting(true)}
              >
                <Icon name="craft" />
                Crafting
              </button>
            )}
            {offers("prices") && (
              <button
                className="tool"
                title="What salvage, ore and cargo sell for, and where"
                onClick={() => slide("prices")}
              >
                <Icon name="coins" />
                Prices
              </button>
            )}
            {offers("mining") && (
              <button
                className={"tool" + (refined ? " refined" : "")}
                aria-label="Mining tools"
                title={
                  refined
                    ? refined + " refinery timers done"
                    : offers("rocks")
                      ? "Name a rock from its scan, check your laser and set refinery timers"
                      : "Refinery timers"
                }
                onClick={() => slide("mining")}
              >
                <Icon name="ops" />
                Mining{refined ? <em>{refined}</em> : null}
              </button>
            )}
            {offers("hangar") && (
              <button
                className="tool lead"
                title="Your ships, their flights and what they cost"
                onClick={() => openHangar(true)}
              >
                <Icon name="hangar" />
                Hangar
              </button>
            )}
            {offers("bindings") && (
              <button
                className="tool"
                title="Every game action and the key or button bound to it"
                onClick={() => openBinds(true)}
              >
                <Icon name="keys" />
                Bindings
              </button>
            )}
            {profiles.sample ? (
              <mark>Layout preview</mark>
            ) : profiles.active ? (
              <small>Profile active</small>
            ) : null}
            {f.mock && <mark>Simulation</mark>}
            <span className={f.data ? "ok" : ""}>● {f.status}</span>
          </aside>
        </div>
        {standby ? (
          <Standby
            status={f.status}
            shortcuts={places.filter((p) => p.id !== "cockpit")}
          />
        ) : (
          <PanelBoard
            key={layout + (ground ? ".ground" : "") + profiles.id}
            initial={profiles.saved}
            scoped={profiles.scoped}
            dirty={profiles.dirty}
            controls={profiles.controls}
            storage={layout + (ground ? ".ground" : "")}
            title={ground ? layout + " · On foot" : layout}
            names={names}
            icons={icons}
            ids={
              layout === "Flight"
                ? ground
                  ? [7, 12, 8, 9]
                  : [...layouts.Flight, 9]
                : ground
                  ? [9, 7, 12, 8]
                  : [9, ...layouts[layout]]
            }
            widths={
              ground
                ? layout === "Flight"
                  ? [4, 4, 4, 3, 3, 3, 3, 6, 3, 12, 4, 4, 3, 3]
                  : [4, 4, 4, 3, 3, 3, 4, 3, 5, 12, 4, 4, 4, 4]
                : layout === "Tablet"
                  ? [6, 6, 6, 6, 6, 6, 12, 3, 5, 12, 6, 6, 6, 6]
                  : layout === "Flight"
                    ? [4, 5, 3, 3, 3, 3, 3, 3, 5, 12, 4, 4, 4, 3]
                    : [4, 4, 4, 4, 4, 4, 4, 3, 5, 12, 4, 4, 4, 4]
            }
            editing={settings}
            badge={<b>{pct(d.shield)}</b>}
            details={
              <details>
                <summary>
                  Discovered SDK actions · {actions?.length ?? dash}
                </summary>
                {actions?.map((a) => (
                  <Row
                    key={a.id}
                    name={a.id}
                    value={a.category + (a.holdable ? " / hold" : "")}
                  />
                ))}
              </details>
            }
          >
            {(id) =>
              id === 10 ? (
                <Operations
                  mode={mode}
                  choose={(m) => {
                    setMode(m);
                    localStorage.setItem("industrial.mode", m);
                  }}
                  d={d}
                />
              ) : id === 11 ? (
                profiles.sample ? (
                  <div className="deck-placeholder">Manifest preview</div>
                ) : (
                  <Manifest key={sheetKey} mode={operation} store={sheetKey} />
                )
              ) : id === 9 ? (
                <Cockpit
                  frame={
                    layout === "Industrial" && !ground
                      ? { ...f, data: { ...d, workspace: operation } }
                      : f
                  }
                  tablet={layout === "Tablet"}
                />
              ) : id === 7 && layout === "Flight" ? (
                <SuitStatus d={d} editing={settings} />
              ) : id === 7 ? (
                <>
                  <Row name="Health" icon="heart" value={pct(d.vitalHealth)} />
                  <Row name="Blood O₂" icon="oxygen" value={pct(d.oxygen)} />
                </>
              ) : id === 8 ? (
                <>
                  <div className="place">
                    <Icon name="pin" />
                    {d.location || dash}
                  </div>
                  <Mission d={d} />
                  <OtherContracts board={board} mission={d.mission} rows={3} />
                  <small className="log-title">Flight log</small>
                  <FlightLog c={callouts} rows={9} />
                </>
              ) : id === 13 ? (
                <FlightLog c={callouts} rows={14} />
              ) : (
                <Panel
                  id={id}
                  d={d}
                  modern={layout === "Flight"}
                  editing={settings}
                  live={!profiles.sample}
                />
              )
            }
          </PanelBoard>
        )}
        <Preflight check={check} />
      </main>
      <Notices f={f} rentals={goal?.rentals} />
      <StatusBar f={f}>
        <PreflightChip check={check} />
      </StatusBar>
    </Contracts.Provider>
  );
}
createRoot(document.getElementById("root")!).render(
  <Guard name="Dogleg">
    <App />
  </Guard>
);

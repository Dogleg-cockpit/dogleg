import React from "react";

// Line icons on a 24 unit grid, drawn for Dogleg in the same stroke as the
// control deck's key symbols.
const paths = {
  heart:
    "M12 20.5L4.6 13A4.7 4.7 0 0 1 11.2 6.3L12 7.1 12.8 6.3A4.7 4.7 0 0 1 19.4 13Z",
  oxygen:
    "M9.5 2.5H14.5V5.5H9.5ZM8 5.5H16A2 2 0 0 1 18 7.5V19.5A2 2 0 0 1 16 21.5H8A2 2 0 0 1 6 19.5V7.5A2 2 0 0 1 8 5.5ZM9.5 10.5H14.5M9.5 14H14.5",
  drop: "M12 3C16 8 18 11 18 14.5A6 6 0 0 1 6 14.5C6 11 8 8 12 3ZM9 15A3 3 0 0 0 12 18",
  food: "M7 3V10A2 2 0 0 0 9 12V21M5 3V8M9 3V8M16.5 21V13M16.5 13C14.5 12 13.5 10 13.5 7.5 13.5 5 14.5 3 16.5 3Z",
  pulse: "M2 12.5H6L8.5 6 12.5 19 15.5 9.5 17.5 12.5H22",
  thermo: "M10 4.5A2 2 0 0 1 14 4.5V13.6A4.2 4.2 0 1 1 10 13.6ZM12 9V16.5",
  gauge: "M4 17A8.2 8.2 0 1 1 20 17M12 17L16.5 10.5M3 20H21",
  gravity: "M12 3V15M7.5 10.5L12 15 16.5 10.5M5 20H19",
  radiation:
    "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M13.6 12A1.6 1.6 0 1 1 10.4 12A1.6 1.6 0 1 1 13.6 12M12 10.4V3.6M13.4 12.8L19.3 16.2M10.6 12.8L4.7 16.2",
  air: "M3 9H13.5A2.8 2.8 0 1 0 10.7 6.2M3 14H17.5A2.8 2.8 0 1 1 14.7 16.8M3 19H9",
  shield: "M12 3L20 6V12C20 17 16.5 20 12 21 7.5 20 4 17 4 12V6Z",
  scales:
    "M12 4V20M7 20H17M5 8H19M5 8L2.5 14A2.7 2.7 0 0 0 7.5 14ZM19 8L16.5 14A2.7 2.7 0 0 0 21.5 14Z",
  star: "M12 3L14.6 8.7 20.8 9.4 16.2 13.6 17.4 19.7 12 16.6 6.6 19.7 7.8 13.6 3.2 9.4 9.4 8.7Z",
  flask:
    "M9 3H15M10 3V9L5 18A2 2 0 0 0 6.8 21H17.2A2 2 0 0 0 19 18L14 9V3M7.5 15H16.5",
  fuel: "M4 20V6A2 2 0 0 1 6 4H11A2 2 0 0 1 13 6V20M3 20H14M6 8H11V12H6ZM13 10H15A2 2 0 0 1 17 12V17A1.5 1.5 0 0 0 20 17V9L17.5 6.5",
  atom: "M13.8 12A1.8 1.8 0 1 1 10.2 12A1.8 1.8 0 1 1 13.8 12M3 12C3 9.2 7 7 12 7S21 9.2 21 12 17 17 12 17 3 14.8 3 12ZM7.5 4.2C9.9 2.8 13.9 5.2 16.4 9.5S18.9 18.4 16.5 19.8 10.1 18.8 7.6 14.5 5.1 5.6 7.5 4.2Z",
  bolt: "M13 2.5L5 13.5H11L10 21.5 18 10.5H12Z",
  hull: "M12 2.5L15.5 11 20.5 14.5V17.5L14 15.5V18.5L16 20.5V21.5H8V20.5L10 18.5V15.5L3.5 17.5V14.5L8.5 11Z",
  gear: "M4 4H20M12 4V11L6 17M12 11L18 17M2 19H9M15 19H22",
  vtol: "M12 21V10M7.5 14.5L12 10 16.5 14.5M4 6H20M8 6V3.5M16 6V3.5",
  lamp: "M2 9H8L13 5V19L8 15H2ZM17 7L21 5M17 12H22M17 17L21 19",
  link: "M9 15L15 9M10.5 6.5L12 5A4.2 4.2 0 0 1 18 11L16.5 12.5M13.5 17.5L12 19A4.2 4.2 0 0 1 6 13L7.5 11.5",
  guard:
    "M12 3L20 6V12C20 17 16.5 20 12 21 7.5 20 4 17 4 12V6ZM8.5 12L11 14.5 15.5 9.5",
  dial: "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M12 12L16 8M12 5V7M5 12H7M17 12H19",
  pin: "M12 21.5S5.5 15.3 5.5 10.5A6.5 6.5 0 0 1 18.5 10.5C18.5 15.3 12 21.5 12 21.5ZM14.3 10.5A2.3 2.3 0 1 1 9.7 10.5A2.3 2.3 0 1 1 14.3 10.5",
  target:
    "M4 12A8 8 0 1 0 20 12A8 8 0 1 0 4 12M12 1V7M12 17V23M1 12H7M17 12H23",
  speed: "M3 18A10 10 0 1 1 21 18ZM12 15L17 8M7 10L8 11M12 6V8",
  climb: "M12 3V21M8 7L12 3 16 7M8 17L12 21 16 17",
  peak: "M2.5 20H21.5M5 20L10 8 13 14 15 11 19 20",
  gforce:
    "M20 12A8 8 0 1 1 4 12A8 8 0 1 1 20 12M15.2 9.8A3.6 3.6 0 1 0 15.6 13.5H12.5",
  suit: "M14.5 5A2.5 2.5 0 1 1 9.5 5A2.5 2.5 0 1 1 14.5 5M7 21V15L5 10 9 8H15L19 10 17 15V21M10 21V16H14V21",
  brief: "M9 3.5H15V6.5H9ZM7 5H5V21H19V5H17M8.5 11H15.5M8.5 15H13.5",
  globe:
    "M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M3 12H21M12 3C15 6 15 18 12 21M12 3C9 6 9 18 12 21",
  cells:
    "M3 8H18V16H3ZM18 10.5H21V13.5H18M6.5 10.5V13.5M9.5 10.5V13.5M12.5 10.5V13.5",
  print: "M5 3H15L19 7V21H5ZM15 3V7H19M8 11H16V17H8ZM12 11V17M8 14H12",
  sliders:
    "M4 6H13M17 6H20M4 12H7M11 12H20M4 18H15M19 18H20M15 4V8M9 10V14M17 16V20",
  cargo: "M3 7L12 2 21 7V17L12 22 3 17ZM3 7L12 12 21 7M12 12V22M7 5L16 10",
  coins:
    "M4 7A6 2.6 0 0 1 16 7A6 2.6 0 0 1 4 7M4 7V12C4 13.5 6.7 14.6 10 14.6M4 12V17C4 18.5 6.7 19.6 10 19.6M8.5 14.5A6 2.6 0 0 1 20.5 14.5A6 2.6 0 0 1 8.5 14.5M8.5 14.5V18.5C8.5 20 11.2 21.1 14.5 21.1S20.5 20 20.5 18.5V14.5M16 7V11",
  disc: "M20 12A8 8 0 1 1 4 12A8 8 0 1 1 20 12M15 12A3 3 0 1 1 9 12A3 3 0 1 1 15 12",
  tablet: "M5 3H19V21H5ZM10 18H14",
  // A lens, for a field that finds.
  find: "M16.5 10.5A6 6 0 1 1 4.5 10.5A6 6 0 1 1 16.5 10.5M15 15L20.5 20.5",
  hangar: "M3 10L12 4 21 10V20H3ZM7 20V14H17V20",
  // A box handed over.
  hand: "M8 3H16V11H8ZM12 3V6M3 14H7L10 16H14A1.5 1.5 0 0 1 14 19H9M14.5 18L20 15.5A1.5 1.5 0 0 1 21 18L14 21.5H8L6 20.5H3",
  craft: "M3 8H15V5L21 9.5V12H13V15H16V20H7V15H9V12H6A3 3 0 0 1 3 9ZM7 17.5H16",
  keys: "M3 6H21V18H3ZM6.5 10H8M11.2 10H12.8M16 10H17.5M6.5 14H8M10.5 14H17.5",
  ops: "M3 20H21M6 20V10L12 5 18 10V20M10 20V14H14V20",
  log: "M3 6H14M3 11H10M3 16H8M22 16A5 5 0 1 1 12 16A5 5 0 1 1 22 16M17 13.5V16L18.8 17.5",
  orbit:
    "M14.5 12A2.5 2.5 0 1 1 9.5 12A2.5 2.5 0 1 1 14.5 12M21.5 12C21.5 14.8 17.2 17 12 17S2.5 14.8 2.5 12 6.8 7 12 7 21.5 9.2 21.5 12M19.5 5.5A1.2 1.2 0 1 1 17.1 5.5A1.2 1.2 0 1 1 19.5 5.5",
  medal:
    "M7 2.5L10.5 9M17 2.5L13.5 9M10 2.5H14M17.5 14.5A5.5 5.5 0 1 1 6.5 14.5A5.5 5.5 0 1 1 17.5 14.5M12 12V17",
  voice:
    "M3 9.5H7L12 5.5V18.5L7 14.5H3ZM15.5 9A4.2 4.2 0 0 1 15.5 15M18 6.5A8 8 0 0 1 18 17.5",
  back: "M10 5L3 12L10 19M3 12H21",
  check: "M4 12.5L9.5 18L20 6.5",
  alert: "M12 3.5L21.5 20H2.5ZM12 10V14.5M12 17.2V17.6",
};
export type IconName = keyof typeof paths;
export function Icon({ name, big }: { name: IconName; big?: boolean }) {
  return (
    <svg
      className={"ico" + (big ? " big" : "")}
      viewBox="0 0 24 24"
      aria-hidden="true"
    >
      <path d={paths[name]} />
    </svg>
  );
}
// A bar with a scale under it. `fill` draws from the left edge to the value;
// without it a marker sits at the value. Marks are drawn from data attributes,
// so the numbers of a scale never join the reading's own text.
export function Scale({
  value,
  min = 0,
  max = 1,
  marks,
  fill = false,
  tone,
}: {
  value?: number | null;
  min?: number;
  max?: number;
  marks: [number, string][];
  fill?: boolean;
  tone?: string;
}) {
  const at = (n: number) =>
    Math.min(1, Math.max(0, (n - min) / (max - min))) * 100 + "%";
  return (
    <div className={"scale" + (tone ? " " + tone : "")}>
      <div className="scale-track">
        {value != null &&
          (fill ? (
            <i style={{ width: at(value) }} />
          ) : (
            <u style={{ left: at(value) }} />
          ))}
      </div>
      <div className="scale-marks">
        {marks.map(([n, label]) => (
          <span key={n} style={{ left: at(n) }} data-v={label} />
        ))}
      </div>
    </div>
  );
}
// One reading as a tile: icon and name, the number with its unit, an optional
// tag on the right and an optional scale underneath.
export function Tile({
  icon,
  name,
  value,
  unit,
  tag,
  tone,
  children,
}: {
  icon: IconName;
  name: string;
  value: React.ReactNode;
  unit?: string;
  tag?: React.ReactNode;
  tone?: string;
  children?: React.ReactNode;
}) {
  return (
    <div className={"tile" + (tone ? " " + tone : "")}>
      <small>
        <Icon name={icon} />
        {name}
      </small>
      <strong>
        {value}
        {unit && (
          <>
            {" "}
            <em>{unit}</em>
          </>
        )}
      </strong>
      {tag}
      {children}
    </div>
  );
}

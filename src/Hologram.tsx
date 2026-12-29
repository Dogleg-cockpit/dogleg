import React, { useState, useEffect, useMemo, useRef } from "react";
import { airframe, draw, type Face } from "./airframe";
import { orbit } from "./orbit";
import { WORN } from "./Live";
import type { Data } from "./app";

function cache(key: string, write?: Face[] | null) {
  return new Promise<Face[] | undefined>((resolve, reject) => {
    const db = indexedDB.open("dogleg-geometry", 1);
    db.onupgradeneeded = () => db.result.createObjectStore("mesh");
    db.onerror = () => reject(Error("Local storage unavailable."));
    db.onsuccess = () => {
      const tx = db.result.transaction(
          "mesh",
          write === undefined ? "readonly" : "readwrite",
        ),
        store = tx.objectStore("mesh");
      const req =
        write === undefined
          ? store.get(key)
          : write
            ? store.put(write, key)
            : store.delete(key);
      tx.oncomplete = () => {
        db.result.close();
        resolve(write === undefined ? req.result : write || undefined);
      };
      tx.onabort = () => {
        db.result.close();
        reject(Error("Model storage failed."));
      };
    };
  });
}
export function Hologram({
  d,
  editing,
  suit = false,
  gear = {},
  revision,
  hangarId,
}: {
  d: Data;
  editing: boolean;
  suit?: boolean;
  gear?: Record<string, string>;
  revision?: string;
  hangarId?: string;
}) {
  const model = suit ? "eva-suit" : d.vehicleClass || d.ship || "";
  const guns = (d.pilotWeapons || [])
    .map((n) => n.replace(/_\d{8,}$/, ""))
    .sort()
    .join(",");
  const spin = useRef<ReturnType<typeof orbit>>();
  const remote = useRef<() => void>();
  const remoteFrame = useRef<ImageBitmap>();
  const repaint = useRef<() => void>();
  const rotation = useRef({ yaw: 0, pitch: 0 });
  const dialog = useRef<HTMLDialogElement>(null);
  const [local, set] = useState<Face[]>(),
    [msg, note] = useState("");
  const [view, show] = useState<{
    image: ImageBitmap;
    match: string | null;
    source: string | null;
    url: string;
    live: boolean;
  }>();
  const [angle, turn] = useState({ yaw: 0, pitch: 0 });
  const [busy, wait] = useState(false);
  const [issue, report] = useState("");
  useEffect(() => {
    if (
      (suit ? !revision : !d.vehicleClass) ||
      local ||
      !window.createImageBitmap
    ) {
      wait(false);
      if (suit) show(undefined);
      return;
    }
    const ctrl = new AbortController();
    wait(true);
    report("");
    let timer: number | undefined;
    let interval = 30000;
    async function refresh() {
      let retryModel = !suit;
      try {
        if (document.hidden && timer !== undefined) return;
        const query = new URLSearchParams({
          yaw: String(angle.yaw),
          pitch: String(angle.pitch),
        });
        if (hangarId) query.set("id", hangarId);
        else query.set("class", suit ? "suit" : d.vehicleClass!);
        const url =
          (hangarId
            ? "/api/hangar-view?"
            : suit
              ? "/api/suit-view?"
              : "/api/ship-view?") + query;
        const request = () =>
          fetch(url, { signal: ctrl.signal, cache: "no-store" });
        let response = await request();
        for (let retry = 0; response.status === 429 && retry < 3; retry++) {
          await new Promise((resolve) =>
            setTimeout(resolve, 500 * (retry + 1)),
          );
          if (ctrl.signal.aborted) return;
          response = await request();
        }
        if (response.status !== 200) {
          if (!ctrl.signal.aborted)
            report(
              response.status === 404
                ? "No matching model"
                : "Preview unavailable",
            );
          return;
        }
        const image = await createImageBitmap(await response.blob());
        if (ctrl.signal.aborted) image.close();
        else {
          report("");
          const pending = response.headers.has("x-model-pending");
          interval = pending ? 4000 : 30000;
          retryModel =
            !suit &&
            (pending ||
              response.headers.get("x-ship-model") !==
                d.vehicleClass?.toLowerCase());
          show({
            image,
            live: response.headers.has("x-live-guns"),
            url,
            match: response.headers.get("x-ship-match"),
            source: response.headers.get("x-ship-model"),
          });
        }
      } catch {
        if (!ctrl.signal.aborted) report("Preview unavailable");
      } finally {
        if (!ctrl.signal.aborted) wait(false);
        if (retryModel && !ctrl.signal.aborted)
          timer = window.setTimeout(refresh, interval);
      }
    }
    void refresh();
    return () => {
      ctrl.abort();
      clearTimeout(timer);
    };
  }, [d.vehicleClass, angle, suit, local, revision, hangarId, guns]);
  useEffect(() => () => view?.image.close(), [view]);
  const projected = local ? undefined : view;
  const spinTarget = projected
    ? projected.url.replace(/yaw=\d+&pitch=-?\d+/, "yaw=0&pitch=0") +
      "&spin=true"
    : "";
  useEffect(() => {
    if (!spinTarget) return;
    const ctrl = new AbortController();
    async function prepare() {
      try {
        for (let attempt = 0; attempt < 5; attempt++) {
          const r = await fetch(spinTarget, {
            signal: ctrl.signal,
            cache: "no-store",
          });
          if (r.status === 429) {
            await new Promise((resolve) => setTimeout(resolve, 1500));
            continue;
          }
          if (!r.ok) return;
          if (r.headers.get("content-type") === "image/webp") {
            const preview = await createImageBitmap(await r.blob());
            if (ctrl.signal.aborted) {
              preview.close();
              return;
            }
            remoteFrame.current = preview;
            if (canvas.current) canvas.current.dataset.rotation = "host-webgl";
            let busy = false,
              dirty = false;
            // Coalesce mouse events. Only the newest target follows an in-flight frame.
            remote.current = async () => {
              dirty = true;
              if (busy) return;
              busy = true;
              try {
                while (dirty && !ctrl.signal.aborted) {
                  dirty = false;
                  const { yaw, pitch } = rotation.current;
                  const response = await fetch(
                    spinTarget +
                      "&az=" +
                      (yaw % (2 * Math.PI)).toFixed(5) +
                      "&el=" +
                      pitch.toFixed(5),
                    { signal: ctrl.signal, cache: "no-store" },
                  );
                  if (
                    !response.ok ||
                    response.headers.get("content-type") !== "image/webp"
                  )
                    throw Error("Host view unavailable");
                  const next = await createImageBitmap(await response.blob());
                  if (ctrl.signal.aborted) {
                    next.close();
                    return;
                  }
                  remoteFrame.current?.close();
                  remoteFrame.current = next;
                  repaint.current?.();
                }
              } catch {
                if (!ctrl.signal.aborted) {
                  remote.current = undefined;
                  remoteFrame.current?.close();
                  remoteFrame.current = undefined;
                  if (canvas.current) delete canvas.current.dataset.rotation;
                  repaint.current?.();
                }
              } finally {
                busy = false;
              }
            };
            if (rotation.current.yaw || rotation.current.pitch)
              remote.current();
          } else if (
            r.headers.get("content-type") === "application/octet-stream"
          ) {
            const data = await r.arrayBuffer();
            if (!ctrl.signal.aborted) {
              spin.current = orbit(data);
              if (canvas.current) canvas.current.dataset.rotation = "webgl";
            }
          }
          return;
        }
      } catch {
        /* PNG rotation remains available on low-memory clients. */
      }
    }
    void prepare();
    return () => {
      ctrl.abort();
      if (canvas.current) delete canvas.current.dataset.rotation;
      spin.current?.dispose();
      spin.current = undefined;
      remote.current = undefined;
      remoteFrame.current?.close();
      remoteFrame.current = undefined;
    };
  }, [spinTarget, suit, revision, projected?.match, guns]);
  const mesh = useMemo(() => local || airframe(model), [model, local]);
  const canvas = useRef<HTMLCanvasElement>(null);
  const pose = useRef({ x: suit ? 0 : 0.51, y: suit ? 0 : 0.47 });
  useEffect(() => {
    let live = true;
    if (model)
      cache(model)
        .then((m) => {
          if (live) set(m);
        })
        .catch(() => {
          if (live) note("Storage unavailable");
        });
    return () => {
      live = false;
    };
  }, [model]);
  const hidden = !model || (suit && !local && !projected);
  useEffect(() => {
    const c = canvas.current;
    if (!c) return;
    let drag = false,
      frame = 0;
    const paint = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        if (!projected) return draw(c, mesh, pose.current.x, pose.current.y);
        const image = remoteFrame.current || projected.image;
        const w = Math.round(c.clientWidth * 2),
          h = Math.round(c.clientHeight * 2);
        if (c.width !== w) c.width = w;
        if (c.height !== h) c.height = h;
        const ctx = c.getContext("2d");
        // The schematic leaves its scale and offset behind when the canvas
        // keeps its size, and the model would be drawn outside the panel.
        ctx?.setTransform(1, 0, 0, 1, 0, 0);
        ctx?.clearRect(0, 0, w, h);
        if (spin.current) {
          spin.current.draw(
            c,
            2.55 + rotation.current.yaw,
            0.43 + rotation.current.pitch,
          );
          return;
        }
        const k = Math.min(c.width / image.width, c.height / image.height);
        ctx?.drawImage(
          image,
          (c.width - image.width * k) / 2,
          (c.height - image.height * k) / 2,
          image.width * k,
          image.height * k,
        );
      });
    };
    repaint.current = paint;
    const resize = new ResizeObserver(paint);
    resize.observe(c);
    let startX = 0,
      startY = 0,
      originX = 0,
      originY = 0;
    const rotate = (e: PointerEvent) => {
      rotation.current.yaw = originX + ((e.clientX - startX) * Math.PI) / 216;
      rotation.current.pitch = Math.max(
        -1.54,
        Math.min(1.1, originY + (e.clientY - startY) * 0.011),
      );
    };
    c.onpointerdown = (e) => {
      originX = rotation.current.yaw;
      originY = rotation.current.pitch;
      startX = e.clientX;
      startY = e.clientY;
      c.setPointerCapture(e.pointerId);
      drag = true;
    };
    c.onpointerup = (e) => {
      if (!drag || !projected) return;
      drag = false;
      if (spin.current || remote.current) {
        rotate(e);
        remote.current?.();
        paint();
        return;
      }
      const dx = Math.round((e.clientX - startX) / 18),
        dy = Math.round((e.clientY - startY) / 20);
      rotation.current = {
        yaw: ((angle.yaw + dx) * Math.PI) / 12,
        pitch: Math.max(-7, Math.min(5, angle.pitch + dy)) * 0.22,
      };
      if (!dx && !dy) paint();
      if (dx || dy)
        turn((a) => ({
          yaw: (((a.yaw + dx) % 24) + 24) % 24,
          pitch: Math.max(-7, Math.min(5, a.pitch + dy)),
        }));
    };
    c.onlostpointercapture = () => {
      drag = false;
    };
    c.onpointermove = (e) => {
      if (drag && projected && (spin.current || remote.current)) {
        rotate(e);
        remote.current?.();
        paint();
      }
      if (drag && !projected) {
        pose.current.x += e.movementX * 0.013;
        pose.current.y = Math.max(
          -1.55,
          Math.min(1.55, pose.current.y + e.movementY * 0.012),
        );
        paint();
      }
    };
    c.ondblclick = () => {
      rotation.current = { yaw: 0, pitch: 0 };
      remote.current?.();
      if (projected && !spin.current && !remote.current)
        turn({ yaw: 0, pitch: 0 });
      pose.current = { x: suit ? 0 : 0.51, y: suit ? 0 : 0.47 };
      paint();
    };
    return () => {
      repaint.current = undefined;
      resize.disconnect();
      cancelAnimationFrame(frame);
      c.onpointerup =
        c.onpointerdown =
        c.onpointermove =
        c.ondblclick =
        c.onlostpointercapture =
          null;
    };
  }, [mesh, hidden, suit, projected, angle]);
  const faces = d.faces || [];
  // Anything but this ship's own model says so on the panel.
  const other =
    projected?.source?.split("_").slice(1).join(" ") || "related ship";
  const standIn =
    suit || local
      ? undefined
      : !projected
        ? {
            tag: "Stand-in drawing",
            why: "A general drawing, not this ship. No model of it is ready.",
          }
        : projected.match === "family"
          ? {
              tag: "Stand-in: " + other,
              why: "No model of this version. This is the " + other + ".",
            }
          : projected.match === "base"
            ? {
                tag: "Stand-in: base hull",
                why: "No model of this edition. This is the standard ship.",
              }
            : undefined;
  return (
    <>
      <div className={"holo" + (suit ? " figure" : "")}>
        {!suit && (
          <svg
            className="orbit"
            viewBox="-220 -110 440 220"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <g fill="none" stroke="#4ad3ed" strokeWidth=".8">
              {[1, 0.83, 0.58].map((k) => (
                <ellipse key={k} rx={169 * k} ry={68 * k} opacity=".3" />
              ))}
              <ellipse rx="161" ry="63" strokeDasharray="1 5" opacity=".7" />
              <path
                d="M-210 0H210M0 -90V90M-132 -56L132 56M-132 56L132 -56"
                opacity=".22"
              />
              {faces.map((v, i) => {
                const arc = 360 / faces.length - 5,
                  base = faces.length === 1 ? 0 : ([-90, 90, 180, 0][i] ?? 0);
                return (
                  <g key={i} transform="scale(1 .4)">
                    <circle
                      r="175"
                      pathLength="360"
                      transform={"rotate(" + (base - arc / 2) + ")"}
                      stroke="#184454"
                      strokeWidth="6"
                      strokeDasharray={arc + " 360"}
                    />
                    <circle
                      r="175"
                      pathLength="360"
                      transform={"rotate(" + (base - arc / 2) + ")"}
                      stroke={
                        v < 0.3 ? "#ff7256" : v < 0.6 ? "#fcb253" : "#51edde"
                      }
                      strokeWidth="6"
                      strokeDasharray={arc * v + " 360"}
                    />
                  </g>
                );
              })}
            </g>
          </svg>
        )}
        {busy && !projected && !local && (
          <span className="model-wait" role="status">
            Preparing {suit ? "gear" : "ship"} model…
          </span>
        )}
        {hidden ? (
          suit ? (
            <Suit gear={gear} />
          ) : (
            <span className="no-link">Awaiting vehicle</span>
          )
        ) : (
          <canvas
            ref={canvas}
            aria-label={
              local
                ? "Local 3D model"
                : projected
                  ? suit
                    ? "Equipment projection"
                    : "Ship projection"
                  : "Illustrative ship schematic"
            }
            title={
              projected
                ? "Drag to rotate · double-click to reset"
                : "Drag to rotate · double-click to reset"
            }
          />
        )}
        {!suit &&
          faces.map((v, i) => (
            <div
              key={i}
              className={"face f" + i}
              style={{
                color: v < 0.3 ? "#ff7256" : v < 0.6 ? "#fcb253" : undefined,
              }}
            >
              <small>
                {faces.length === 1
                  ? "Bubble"
                  : ["Front", "Back", "Left", "Right"][i]}
              </small>
              {Math.round(v * 100)}%
            </div>
          ))}
        {!suit && model && d.health != null && (
          <span
            className={"ship-condition" + (d.health <= WORN ? " worn" : "")}
            title="Overall vehicle health including equipment and structural damage"
          >
            SHIP{" "}
            {d.health > 0.99995 && d.health < 1
              ? "<100"
              : (100 * d.health).toFixed(d.health === 1 ? 0 : 2)}
            %
          </span>
        )}
        {model && (
          <span
            className={"source-tag" + (standIn ? " stand-in" : "")}
            title={
              [standIn?.why, projected?.source && projected.source + ".glb"]
                .filter(Boolean)
                .join(" ") || undefined
            }
          >
            {local
              ? "Local mesh"
              : standIn
                ? standIn.tag
                : busy
                  ? "Rendering…"
                  : !projected
                    ? "Schematic"
                    : suit
                      ? "Gear model"
                      : projected.match === "fitted"
                        ? hangarId && !projected.live
                          ? "Saved guns"
                          : "Pilot guns"
                        : projected.match === "stock"
                          ? "Stock loadout"
                          : "Ship model"}
          </span>
        )}
      </div>
      {hangarId && !local && !busy && !projected && (
        <small className="model-issue">{issue || "Looking for a model"}</small>
      )}
      {hangarId && !local && !projected && issue && (
        <small className="model-issue">Showing a stand-in drawing</small>
      )}
      {editing && model && (
        <div className="mesh-edit">
          <button type="button" onClick={() => dialog.current?.showModal()}>
            Model options
          </button>
          <dialog
            ref={dialog}
            className="mesh-modal"
            aria-label="Model options"
          >
            <h2>Local model</h2>
            <p>Use a GLB or OBJ on this browser for {model}.</p>
            <label>
              Local model
              <input
                aria-label="Local model"
                type="file"
                accept=".glb,.obj"
                onChange={async (e) => {
                  const file = e.target.files?.[0];
                  e.target.value = "";
                  if (!file) return;
                  try {
                    note("Reading…");
                    const m = await (
                      await import("./importMesh")
                    ).meshFrom(file);
                    await cache(model, m);
                    set(m);
                    dialog.current?.close();
                    note("");
                  } catch (x) {
                    note((x as Error).message);
                  }
                }}
              />
            </label>
            <small>{msg}</small>
            <button type="button" onClick={() => dialog.current?.close()}>
              Close
            </button>
          </dialog>
          {local && (
            <button
              onClick={() =>
                cache(model, null)
                  .then(() => set(undefined))
                  .catch(() => note("Storage unavailable"))
              }
            >
              Clear model
            </button>
          )}
        </div>
      )}
    </>
  );
}
function Suit({ gear }: { gear: Record<string, string> }) {
  const hand = gear.weapon_attach_hand_right;
  const gun = (
    <g stroke="#8bf4fc" fill="#113345" strokeWidth="1.25">
      <path d="M-6 -33H4V-25H8V-5L13 -1 12 9 6 8 6 17 10 21V25H4L4 36 -4 38 -6 16 -9 13V-4L-6 -8Z" />
      <path d="M-3 -33V-53H1V-33M-5 -48H3V-57H-5ZM-5 -4H6M-2 0V17M-4 -23H5V-12H-4Z" />
    </g>
  );
  return (
    <svg
      viewBox="-87 -5 174 285"
      className="suit-drawing"
      role="img"
      aria-label="Illustrative armor schematic"
    >
      <defs>
        <linearGradient id="plate">
          <stop stopColor="#144662" />
          <stop offset=".55" stopColor="#328eaa" />
          <stop offset="1" stopColor="#10344b" />
        </linearGradient>
      </defs>
      {gear.wep_stocked_2 && (
        <g transform="translate(34 58) rotate(20)">{gun}</g>
      )}
      {gear.wep_stocked_3 && (
        <g transform="translate(-34 58) rotate(-20)">{gun}</g>
      )}
      <g
        fill="url(#plate)"
        stroke="#77eaff"
        strokeWidth=".95"
        strokeLinejoin="round"
      >
        <path d="M-15 10L-9 4H9L15 10 17 25 11 37 5 41H-5L-11 37 -17 25Z" />
        <path d="M-15 15L0 13 15 15 12 25 0 30 -12 25Z" fill="#082535" />
        <path d="M-12 18L0 17 12 18M-5 35H5" fill="none" />
        {[-1, 1].map((k) => (
          <g transform={"scale(" + k + " 1)"} key={k}>
            <path
              d="M7 36L25 41 35 53 26 86 20 119 25 144 21 166 12 162 0 141V45Z"
              fill="#0c374c"
            />
            <path d="M0 48L16 40 31 51 24 72 7 80 0 72ZM0 82L24 76 20 93 3 99 0 95ZM0 102L20 98 22 114 0 119Z" />
            <path d="M4 55L17 49 25 54 20 66 4 72Z" fill="#20546b" />
            <path d="M28 47L39 45 47 53 50 70 36 74 28 63ZM35 75L47 73 50 96 39 102 33 94ZM38 106L49 99 56 113 53 139 44 139 37 117ZM44 142H54L58 160 52 169 43 161 41 151Z" />
            <path d="M0 121L22 118 29 132 18 143 6 140 0 148ZM7 146L28 137 32 159 27 186 11 186 5 171ZM11 190L26 187 31 199 26 208 15 211 10 203ZM13 214L28 210 29 222 26 246 15 246 11 225ZM14 249H27L35 263 33 269H12L10 261Z" />
            <path
              d="M13 150L22 145 27 155 23 177 16 181 11 170ZM16 217L24 214 22 239 17 241Z"
              fill="#154158"
            />
            <path
              d="M38 52L43 64M44 111L49 128M14 198L25 195M6 126H20"
              strokeWidth="3"
            />
            {gear.Armor_Arms?.includes("heavy") && (
              <path d="M28 44L40 40 49 47 55 64 38 69 29 57Z" />
            )}
            {gear.Armor_Torso?.includes("heavy") && (
              <path d="M0 49L22 42 31 54 23 73 0 81Z" fill="#397797" />
            )}
            {gear.Armor_Legs?.includes("heavy") && (
              <path d="M9 147L31 139 36 166 26 185 13 185Z" />
            )}
          </g>
        ))}
      </g>
      {hand && (
        <g
          transform={
            "translate(-48 153) rotate(155) scale(" +
            (/pistol|medgun|tool/.test(hand) ? 0.49 : 0.85) +
            ")"
          }
        >
          {gun}
        </g>
      )}
      {gear.wep_sidearm && <g transform="translate(31 151) scale(.4)">{gun}</g>}
    </svg>
  );
}

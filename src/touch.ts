import { useEffect, type PointerEvent as Press } from "react";

/** A finger is the main way to point here. A laptop with a touch screen still
    has its trackpad as the main one, and keeps the laptop's sizes. */
export const coarse =
  typeof matchMedia === "function" && matchMedia("(pointer: coarse)").matches;

/** For onPointerLeave of a chart. A finger that lifts leaves the last reading
    up, as there is nothing to rest on the chart. */
export const left = (hover: (none: null) => void) => (e: Press) => {
  if (e.pointerType === "mouse") hover(null);
};
/** For a chart of bars side by side: reads the one under a sliding finger. */
export const across =
  <T>(rows: T[], hover: (row: T) => void) =>
  (e: Press<HTMLElement>) => {
    if (e.pointerType === "mouse") return;
    const at = Array.from(e.currentTarget.children).findIndex((bar) => {
      const box = bar.getBoundingClientRect();
      return e.clientX >= box.left && e.clientX < box.right;
    });
    if (rows[at]) hover(rows[at]);
  };

/** Keeps the screen on while `on`, where the browser can. The browser lets go
    of it whenever the page is hidden, so it is asked for again. */
export function useAwake(on: boolean) {
  useEffect(() => {
    if (!on || !coarse || !navigator.wakeLock) return;
    let lock: WakeLockSentinel | undefined,
      done = false;
    async function ask() {
      if (done || document.visibilityState !== "visible") return;
      try {
        const got = await navigator.wakeLock.request("screen");
        if (done) got.release();
        else lock = got;
      } catch {
        // Low battery, or a browser that wants a tap first. The next tap asks.
      }
    }
    const tap = () => {
      if (!lock || lock.released) ask();
    };
    ask();
    document.addEventListener("visibilitychange", ask);
    document.addEventListener("click", tap);
    return () => {
      done = true;
      lock?.release();
      document.removeEventListener("visibilitychange", ask);
      document.removeEventListener("click", tap);
    };
  }, [on]);
}

const HOLD = 500,
  ACTS = "button, a, input, select, summary, label, [role=button]";
/** What a mouse reads by resting on something, a finger reads with a tap. On
    something that acts, it takes a hold, which then does not press it. The
    ship's keys are left alone: a hold means something there. */
function tips() {
  let timer = 0,
    from = [0, 0],
    held = false,
    box: HTMLElement | null = null;
  function hide() {
    box?.remove();
    box = null;
  }
  function show(at: Element) {
    hide();
    const text = at.getAttribute("title");
    if (!text) return;
    box = document.createElement("div");
    box.className = "touch-tip";
    box.setAttribute("role", "status");
    box.textContent = text;
    // A dialog covers all that is outside it.
    (at.closest("dialog") || document.body).append(box);
    const r = at.getBoundingClientRect(),
      b = box.getBoundingClientRect();
    box.style.left =
      Math.max(8, Math.min(innerWidth - b.width - 8, r.left)) + "px";
    box.style.top =
      Math.max(
        8,
        r.bottom + 8 + b.height > innerHeight - 40
          ? r.top - b.height - 8
          : r.bottom + 8
      ) + "px";
  }
  const titled = (e: Event) => {
    const at = (e.target as Element).closest?.("[title]");
    return at && !at.closest(".dd") ? at : null;
  };
  addEventListener(
    "pointerdown",
    (e) => {
      clearTimeout(timer);
      held = false;
      hide();
      if (e.pointerType !== "touch") return;
      const at = titled(e);
      if (!at?.closest(ACTS)) return;
      from = [e.clientX, e.clientY];
      timer = window.setTimeout(() => {
        held = true;
        show(at);
      }, HOLD);
    },
    true
  );
  addEventListener(
    "pointermove",
    (e) => {
      if (Math.hypot(e.clientX - from[0], e.clientY - from[1]) > 10)
        clearTimeout(timer);
    },
    true
  );
  for (const end of ["pointerup", "pointercancel"])
    addEventListener(end, () => clearTimeout(timer), true);
  addEventListener(
    "contextmenu",
    (e) => {
      if (titled(e)) e.preventDefault();
    },
    true
  );
  addEventListener(
    "click",
    (e) => {
      if (held) {
        held = false;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      const at = titled(e);
      if (at && !(e.target as Element).closest(ACTS)) show(at);
    },
    true
  );
  addEventListener("scroll", hide, true);
}
if (coarse) tips();

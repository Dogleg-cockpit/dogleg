import { useEffect, useRef, useState } from "react";

/** An input as the game's binding files spell it. `hid` names the stick. */
export type Found = { kind: "kb" | "js"; hid?: string; input: string };
export type Sticks = {
  seq: number;
  sticks: { hid: string; name: string }[];
  down: Record<string, string[]>;
  presses: { seq: number; hid: string; input: string }[];
};

const named: Record<string, string> = {
  Minus: "minus",
  Equal: "equals",
  Backspace: "backspace",
  Tab: "tab",
  BracketLeft: "lbracket",
  BracketRight: "rbracket",
  Enter: "enter",
  Semicolon: "semicolon",
  Quote: "apostrophe",
  Backquote: "tilde",
  Backslash: "backslash",
  Comma: "comma",
  Period: "period",
  Slash: "slash",
  Space: "space",
  CapsLock: "capslock",
  Home: "home",
  End: "end",
  PageUp: "pgup",
  PageDown: "pgdn",
  Insert: "insert",
  Delete: "delete",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  NumpadAdd: "np_add",
  NumpadSubtract: "np_subtract",
  NumpadMultiply: "np_multiply",
  NumpadDivide: "np_divide",
  NumpadDecimal: "np_period",
  NumpadEnter: "np_enter",
};
const modifiers: Record<string, string> = {
  AltLeft: "lalt",
  AltRight: "ralt",
  ControlLeft: "lctrl",
  ControlRight: "rctrl",
  ShiftLeft: "lshift",
  ShiftRight: "rshift",
};
/** The game's name for a key, from its place on the keyboard. */
export function keyName(code: string) {
  const plain = /^(?:Key([A-Z])|Digit(\d)|(F\d{1,2})|Numpad(\d))$/.exec(code);
  if (!plain) return named[code] || "";
  return plain[4]
    ? "np_" + plain[4]
    : (plain[1] || plain[2] || plain[3]).toLowerCase();
}

/**
 * Press to find: while it listens, the next key pressed on this page or button
 * pressed on a stick at the gaming PC is handed to `found`. The page swallows
 * the key, and nothing is ever sent to the game.
 */
export function useFinder(
  listening: boolean,
  found: (f: Found) => void,
  /** Ask as often as when listening, to show what is held right now. */
  quick = false
) {
  const [sticks, set] = useState<Sticks>();
  const tell = useRef(found);
  tell.current = found;
  useEffect(() => {
    let done = false,
      timer: number,
      after = -1,
      last = "";
    async function ask() {
      try {
        if (!document.hidden) {
          const r = await fetch("/api/sticks?after=" + Math.max(0, after), {
            cache: "no-store",
          });
          if (done) return;
          if (r.ok) {
            const now: Sticks = await r.json();
            if (done) return;
            const shown = JSON.stringify([now.sticks, now.down]);
            if (shown !== last) {
              last = shown;
              set(now);
            }
            // Presses from before the page began to listen don't count.
            if (listening && after >= 0) {
              const fresh = now.presses.filter((p) => p.seq > after);
              const press =
                fresh.filter((p) => /^(button|hat)/.test(p.input)).pop() ||
                fresh.pop();
              if (press)
                tell.current({
                  kind: "js",
                  hid: press.hid,
                  input: press.input,
                });
            }
            after = now.seq;
          }
        }
      } catch {
        // The PC is away. The next round asks again.
      }
      if (!done)
        timer = window.setTimeout(ask, listening || quick ? 150 : 1000);
    }
    ask();
    return () => {
      done = true;
      clearTimeout(timer);
    };
  }, [listening, quick]);
  useEffect(() => {
    if (!listening) return;
    const held = new Set<string>();
    let used = false;
    const down = (e: KeyboardEvent) => {
      if (e.code === "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return;
      const mod = modifiers[e.code];
      if (mod) {
        held.add(mod);
        used = false;
        return;
      }
      const key = keyName(e.code);
      if (!key) return;
      used = true;
      tell.current({
        kind: "kb",
        input: Array.from(held).concat(key).join("+"),
      });
    };
    // A modifier pressed and released alone is a key of its own.
    const up = (e: KeyboardEvent) => {
      const mod = modifiers[e.code];
      if (!mod || !held.delete(mod)) return;
      e.preventDefault();
      if (!used) tell.current({ kind: "kb", input: mod });
      used = true;
    };
    const clear = () => held.clear();
    addEventListener("keydown", down, true);
    addEventListener("keyup", up, true);
    addEventListener("blur", clear);
    return () => {
      removeEventListener("keydown", down, true);
      removeEventListener("keyup", up, true);
      removeEventListener("blur", clear);
    };
  }, [listening]);
  return sticks;
}

import {
  Component,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon, type IconName } from "./Icons";
import { coarse } from "./touch";

/** Somewhere to go: the cockpit or a page of its own. */
export type Place = {
  id: string;
  icon: IconName;
  name: string;
  note: string;
  /** Places that belong together sit under one heading. */
  group: string;
  open: () => void;
};
/** Every place, and the one that is open. The app writes it on each draw,
    so a page reaches the others without a trip back to the cockpit. */
export const nav: { places: Place[]; here: string } = { places: [], here: "" };

/** Whether this build has the page or control of that name. */
export const offers = (name: string) => window.DoglegVersion.offers(name);

/** A choice this browser keeps while its tab is open, such as the tab a page
    was left on. `valid` names what it may be, for a build without one.
    `first` wins over what was kept, for a page opened at a certain spot. */
export function useKept<T extends string>(
  key: string,
  initial: T,
  valid?: readonly string[],
  first?: T | ""
): [T, (next: T) => void] {
  const [value, set] = useState<T>(() => {
    if (first) return first;
    try {
      const was = sessionStorage.getItem("dd.kept." + key);
      if (was != null && (!valid || valid.includes(was))) return was as T;
    } catch {}
    return initial;
  });
  return [
    value,
    (next: T) => {
      set(next);
      try {
        sessionStorage.setItem("dd.kept." + key, next);
      } catch {}
    },
  ];
}

/** A one-line heading that gets smaller until its words fit the room it
    has, to a floor. Past the floor it is cut short with a mark, as before.
    The line keeps its height, so nothing under it moves. */
export function FitName({ text }: { text?: string | null }) {
  const ref = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    function fit() {
      if (!el) return;
      el.style.fontSize = el.style.lineHeight = "";
      const full = el.scrollWidth,
        room = el.clientWidth;
      if (!room || full <= room) return;
      const look = getComputedStyle(el),
        size = parseFloat(look.fontSize),
        line = parseFloat(look.lineHeight);
      if (line) el.style.lineHeight = line + "px";
      const least = size * 0.62;
      let next = Math.floor((size * room * 10) / full) / 10;
      el.style.fontSize = Math.max(least, next) + "px";
      // The space between letters does not shrink with them, so a step or
      // two more can be needed.
      for (let i = 0; i < 12 && next > least; i++) {
        if (el.scrollWidth <= el.clientWidth) break;
        next -= 0.4;
        el.style.fontSize = Math.max(least, next) + "px";
      }
    }
    fit();
    // The webfont can land after the first draw, and is wider.
    document.fonts?.ready.then(fit).catch(() => {});
    // The room changes with the window and with the buttons beside the name.
    const row = el.closest(".identity") || el.parentElement,
      beside = row?.querySelector("aside"),
      seen = new Map<Element, number>();
    if (typeof ResizeObserver === "undefined") {
      window.addEventListener("resize", fit);
      return () => window.removeEventListener("resize", fit);
    }
    const watch = new ResizeObserver((list) => {
      let moved = false;
      for (const e of list) {
        const wide = Math.round(e.contentRect.width);
        if (seen.get(e.target) !== wide) moved = true;
        seen.set(e.target, wide);
      }
      if (moved) fit();
    });
    for (const one of [row, beside]) if (one) watch.observe(one);
    return () => watch.disconnect();
  }, [text]);
  return <h1 ref={ref}>{text}</h1>;
}

const mac =
  typeof navigator !== "undefined" &&
  /Mac|iP(hone|ad|od)/.test(navigator.platform);
/** The page's name, which opens the list of every other place. Typing
    narrows the list, the arrows walk it and Enter goes. Ctrl+K, or ⌘K on a
    Mac, opens it from anywhere. */
export function PlaceMenu({ title }: { title: string }) {
  const [open, setOpen] = useState(false),
    [query, setQuery] = useState(""),
    box = useRef<HTMLDivElement>(null),
    field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (
        e.defaultPrevented ||
        !(e.ctrlKey || e.metaKey) ||
        e.altKey ||
        e.shiftKey ||
        e.key.toLowerCase() !== "k"
      )
        return;
      e.preventDefault();
      setOpen((was) => !was);
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    // A finger would get the keyboard over half the list.
    if (!coarse) field.current?.focus();
    const items = () =>
      Array.from(
        box.current?.querySelectorAll<HTMLButtonElement>(
          ".place-list [role=menuitem]"
        ) || []
      );
    function key(e: KeyboardEvent) {
      if (e.key === "Escape") {
        // The menu closes first. The page stays.
        e.preventDefault();
        e.stopPropagation();
        setOpen(false);
        box.current?.querySelector<HTMLElement>(".place-now")?.focus();
        return;
      }
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      const all = items();
      if (!all.length) return;
      e.preventDefault();
      const at = all.indexOf(document.activeElement as HTMLButtonElement),
        to = e.key === "ArrowDown" ? at + 1 : at - 1;
      if (to < 0) field.current?.focus();
      else all[Math.min(to, all.length - 1)].focus();
    }
    function away(e: PointerEvent) {
      if (box.current && !box.current.contains(e.target as Node))
        setOpen(false);
    }
    document.addEventListener("keydown", key, true);
    document.addEventListener("pointerdown", away);
    return () => {
      document.removeEventListener("keydown", key, true);
      document.removeEventListener("pointerdown", away);
    };
  }, [open]);
  if (!nav.places.length) return <small>{title}</small>;
  const needle = query.trim().toLowerCase(),
    fits = (p: { name: string; note: string }) =>
      !needle || (p.name + " " + p.note).toLowerCase().includes(needle),
    // A page whose name starts with what was typed goes before one that
    // only mentions it.
    found = nav.places
      .filter(fits)
      .sort(
        (a, b) =>
          Number(!a.name.toLowerCase().startsWith(needle)) -
          Number(!b.name.toLowerCase().startsWith(needle))
      ),
    light = { name: "Light version", note: "For old or small tablets" },
    about = { name: "About Dogleg", note: "Contact, privacy and license" },
    // Under the pages: the other version, and in the public copy the page
    // about itself.
    foot = fits(light) || (window.DoglegVersion.about && fits(about));
  const go = (p: Place) => {
    setOpen(false);
    if (p.id !== nav.here) p.open();
  };
  const groups: string[] = [];
  for (const p of nav.places)
    if (!groups.includes(p.group)) groups.push(p.group);
  return (
    <div className="place-menu" ref={box}>
      <button
        className="place-now"
        aria-haspopup="menu"
        aria-expanded={open}
        title={"Go to another page · " + (mac ? "⌘K" : "Ctrl+K")}
        onClick={() => setOpen(!open)}
      >
        {title}
        <i aria-hidden="true" />
      </button>
      {open && (
        <div className="place-list" role="menu" aria-label="Go to">
          <label className="place-find">
            <Icon name="find" />
            <input
              ref={field}
              value={query}
              placeholder="Go to…"
              aria-label="Find a page"
              autoComplete="off"
              spellCheck={false}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && found[0]) go(found[0]);
              }}
            />
            <kbd>{mac ? "⌘K" : "Ctrl K"}</kbd>
          </label>
          {groups.map((g) => {
            const here = nav.places.filter((p) => p.group === g && fits(p));
            return here.length ? (
              <div key={g}>
                <small>{g}</small>
                {here.map((p) => (
                  <button
                    key={p.id}
                    role="menuitem"
                    aria-current={p.id === nav.here ? "page" : undefined}
                    className={
                      needle && p === found[0] ? "place-first" : undefined
                    }
                    onClick={() => go(p)}
                  >
                    <Icon name={p.icon} />
                    <b>{p.name}</b>
                    <span>{p.note}</span>
                  </button>
                ))}
              </div>
            ) : null;
          })}
          {needle && !found.length && !foot && (
            <p className="place-none">No page by that name.</p>
          )}
          {foot && (
            <div className="place-foot">
              {fits(light) && (
                <button
                  role="menuitem"
                  className="place-light"
                  onClick={() => window.DoglegVersion.pick("light")}
                >
                  <Icon name="tablet" />
                  <b>{light.name}</b>
                  <span>
                    For old or small tablets. This device remembers it
                  </span>
                </button>
              )}
              {window.DoglegVersion.about && fits(about) && (
                <button
                  role="menuitem"
                  className="place-light place-about"
                  onClick={() =>
                    window.open("/about.html", "_blank", "noopener")
                  }
                >
                  <Icon name="brief" />
                  <b>{about.name}</b>
                  <span>{about.note}</span>
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** The top line of every page that is not the cockpit: brand, what the page
    is, and the way back, always in the same corner. */
export function PageHeader({
  title,
  mock,
  back,
  up,
  hint = "Esc",
  children,
}: {
  title: string;
  mock?: boolean;
  /** Leaves for the cockpit. Its button is the same on every page and
      always in the right corner. */
  back: () => void;
  /** One step back inside the page, such as from one ship to all of them.
      It stands on the left, after the page's name, so that the right corner
      never means anything but the cockpit. */
  up?: { label: string; go: () => void };
  /** The key that does the same as the nearest step back, where the page
      has one. */
  hint?: string;
  children?: ReactNode;
}) {
  // The views of a page stand in the top line while they fit there on one
  // line. When they don't, they get the line below to themselves, so that
  // their names are never broken up and Back never leaves its corner.
  const head = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const el = head.current;
    if (!el) return;
    const fit = () => {
      const last = el.lastElementChild;
      if (!last || !el.querySelector(".desk-tabs")) {
        delete el.dataset.tabs;
        return;
      }
      // Laid out for a moment as one line with nothing squeezed.
      el.dataset.tabs = "fit";
      const over =
        last.getBoundingClientRect().right >
        el.getBoundingClientRect().right -
          parseFloat(getComputedStyle(el).paddingRight) +
          0.5;
      if (over) el.dataset.tabs = "under";
      else delete el.dataset.tabs;
    };
    fit();
    const sized = new ResizeObserver(fit),
      changed = new MutationObserver(fit);
    sized.observe(el);
    changed.observe(el, {
      childList: true,
      subtree: true,
      characterData: true,
    });
    let here = true;
    document.fonts?.ready.then(() => here && fit());
    return () => {
      here = false;
      sized.disconnect();
      changed.disconnect();
    };
  }, []);
  return (
    <header className="page-header" ref={head}>
      <div className="brand">
        <i />
        DOG<span>LEG</span>
      </div>
      <PlaceMenu title={title} />
      {mock && <mark className="sim">Simulation</mark>}
      {up && (
        <button className="up" onClick={up.go} title={hint}>
          <Icon name="back" />
          {up.label}
        </button>
      )}
      {children}
      <button className="back" onClick={back} title={up ? undefined : hint}>
        <Icon name="back" />
        Back to cockpit
      </button>
    </header>
  );
}

/** A page for what used to slide in from the right: the same top line as
    every other page, and the whole width for what it shows. */
export function Sheet({
  title,
  kind,
  mock,
  back,
  tools,
  children,
}: {
  title: string;
  /** Names the layout of this page in the styles. */
  kind: string;
  mock?: boolean;
  back: () => void;
  /** Tabs and buttons for the top line. */
  tools?: ReactNode;
  children: ReactNode;
}) {
  return (
    <main className={"sheet " + kind} aria-label={title}>
      <PageHeader title={title} mock={mock} back={back}>
        {tools}
      </PageHeader>
      <div className="contracts sheet-body">{children}</div>
    </main>
  );
}

/** Escape leaves the page. A key typed into a field only leaves the field,
    and a page with a form open or a dialog up keeps what is being edited. */
export function useEscape(close: (() => void) | null | false | undefined) {
  const latest = useRef(close);
  latest.current = close;
  const on = !!close;
  useEffect(() => {
    if (!on) return;
    function key(e: KeyboardEvent) {
      if (e.key !== "Escape" || e.defaultPrevented || e.repeat) return;
      const at = document.activeElement as HTMLElement | null;
      if (at && /^(INPUT|TEXTAREA|SELECT)$/.test(at.tagName)) {
        at.blur();
        return;
      }
      if (
        document.querySelector(
          "dialog[open], main:not(.cockpit):not(.desk):not(.sheet) form"
        )
      )
        return;
      latest.current && latest.current();
    }
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [on]);
}

/** A page that fails to draw says so and offers the way back, in place of a
    blank screen. The cockpit and the other pages keep working. */
export class Guard extends Component<
  { name: string; back?: () => void; children: ReactNode },
  { error: string | null }
> {
  state = { error: null as string | null };
  static getDerivedStateFromError(e: unknown) {
    return { error: e instanceof Error ? e.message : String(e) };
  }
  componentDidUpdate(before: { name: string }) {
    if (before.name !== this.props.name && this.state.error)
      this.setState({ error: null });
  }
  render() {
    if (this.state.error == null) return this.props.children;
    return (
      <main className="page-fault" role="alert">
        <small>{this.props.name}</small>
        <h1>This page could not be drawn</h1>
        <p>
          The pages and the Dogleg server on the gaming PC may be from
          different versions. Reload first. If it stays, restart Dogleg on the
          PC.
        </p>
        <code>{this.state.error}</code>
        <div>
          <button onClick={() => location.reload()}>Reload</button>
          {this.props.back && (
            <button
              onClick={() => {
                this.setState({ error: null });
                this.props.back!();
              }}
            >
              Back to cockpit
            </button>
          )}
        </div>
      </main>
    );
  }
}

// The browser's Back, which on a trackpad is a two-finger swipe, closes what
// was opened last: a row's details first, then the page. Each open thing is a
// layer with one history entry of its own.
const layers: { close: () => void }[] = [];
let depth = 0,
  skip = 0,
  due = 0;
function settle() {
  due = 0;
  while (depth < layers.length) history.pushState({ dd: ++depth }, "");
  if (depth > layers.length) {
    // Closed with a button or Escape: its entry goes too.
    skip++;
    history.go(layers.length - depth);
    depth = layers.length;
  }
}
if (typeof window !== "undefined") {
  history.replaceState({ dd: 0 }, "");
  window.addEventListener("popstate", (e) => {
    if (skip) {
      skip--;
      return;
    }
    const to = Number((e.state as { dd?: number } | null)?.dd) || 0;
    if (to > depth) {
      // Forward to something that is closed: there is nothing to show.
      skip++;
      history.go(depth - to);
      return;
    }
    while (depth > to) {
      depth--;
      layers.pop()?.close();
    }
  });
}
/** Something open that Back closes. Returns what to call once it is closed
    another way. */
export function layer(close: () => void) {
  const mine = { close };
  layers.push(mine);
  due ||= window.setTimeout(settle, 0);
  return () => {
    const at = layers.indexOf(mine);
    // Not there when Back itself closed it.
    if (at >= 0) layers.splice(at, 1);
    due ||= window.setTimeout(settle, 0);
  };
}
declare global {
  interface Window {
    /** For the lists in public/, which are not React. */
    DoglegBack: { layer: typeof layer };
    /** public/version.js: which version this browser shows. */
    DoglegVersion: {
      /** The pairing code this page was opened with, or nothing. */
      code: string;
      about: boolean;
      able: () => boolean;
      /** Whether this build has the page or control of that name. */
      offers: (name: string) => boolean;
      /** Whether a frame's `ui` names another build than this page's. */
      stale: (ui: number) => boolean;
      /** Loads the page anew for that build, once the server has it. */
      renew: (ui: number, before?: () => boolean | void) => void;
      pick: (which: string) => void;
    };
  }
}
if (typeof window !== "undefined") window.DoglegBack = { layer };
/** While `on`, the browser's Back calls `close` instead of leaving Dogleg. */
export function useBack(on: boolean, close: () => void) {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => (on ? layer(() => latest.current()) : undefined), [on]);
}

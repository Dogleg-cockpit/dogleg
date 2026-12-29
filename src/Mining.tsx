import { Sheet } from "./Page";
import React, { useEffect, useRef, useState } from "react";

declare global {
  interface Window {
    /** public/mining.js, shared with the iPad. */
    DoglegMining: {
      build: (root: HTMLElement) => () => void;
      watch: (changed: (ready: number) => void) => () => void;
    };
    /** public/overlay.js, shared with the iPad. */
    DoglegOverlay: { build: (root: HTMLElement) => () => void };
  }
}
/** How many refinery timers have run out. */
export function useRefinery(paired: boolean) {
  const [ready, set] = useState(0);
  useEffect(() => (paired ? window.DoglegMining.watch(set) : undefined), [paired]);
  return ready;
}
export function MiningPage({
  mock,
  close,
}: {
  mock?: boolean;
  close: () => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => window.DoglegMining.build(root.current!), []);
  return (
    <Sheet title="Mining tools" kind="mining-page" mock={mock} back={close}>
      <div ref={root} />
    </Sheet>
  );
}

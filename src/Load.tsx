import { useEffect, useRef } from "react";

declare global {
  interface Window {
    /** public/load.js, shared with the iPad. */
    DoglegLoad: {
      build: (root: HTMLElement, close?: () => void) => () => void;
    };
  }
}
/** Goods by where they are, from the refinery to the ship. */
export function Load({ changed }: { changed: () => void }) {
  const root = useRef<HTMLDivElement & { onchanged?: () => void }>(null);
  useEffect(() => window.DoglegLoad.build(root.current!), []);
  // The runs beside it show the same goods.
  useEffect(() => {
    root.current!.onchanged = changed;
  });
  return <div ref={root} />;
}

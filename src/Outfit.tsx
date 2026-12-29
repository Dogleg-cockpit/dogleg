import { useEffect, useRef, type RefObject } from "react";

declare global {
  interface Window {
    /** public/outfit.js, shared with the iPad. */
    DoglegOutfit: {
      build: (
        root: HTMLElement,
        close?: () => void,
        side?: HTMLElement
      ) => () => void;
    };
  }
}
/** What to buy for the ships picked here: missiles, guns and components. */
export function Outfit({ side }: { side: RefObject<HTMLDivElement> }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(
    () => window.DoglegOutfit.build(root.current!, undefined, side.current!),
    []
  );
  return <div ref={root} />;
}

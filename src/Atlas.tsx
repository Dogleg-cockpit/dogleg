import { useEffect, useRef } from "react";
import { PageHeader } from "./Page";

declare global {
  interface Window {
    /** public/atlas.js, shared with the iPad. */
    DoglegAtlas: {
      build: (
        box: HTMLElement,
        close?: () => void,
        wide?: boolean
      ) => () => void;
    };
  }
}

/** The star map of the player's own travels, from the game files and the
    game's logs. The page itself is the script the iPad uses. */
export function Atlas({ mock, back }: { mock: boolean; back: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => window.DoglegAtlas.build(box.current!, back, true), []);
  return (
    <main className="atlas-page" aria-label="Star map">
      <PageHeader title="Star map" mock={mock} back={back} />
      <div ref={box} />
    </main>
  );
}

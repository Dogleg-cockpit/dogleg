import { useEffect, useRef } from "react";
import { PageHeader } from "./Page";

declare global {
  interface Window {
    /** public/runs.js, shared with the iPad. */
    DoglegRuns: {
      build: (
        box: HTMLElement,
        close?: () => void,
        wide?: boolean
      ) => () => void;
    };
  }
}

/** How each kind of contract goes for the player, and a clock on the one held
    now. The list itself is the script the iPad uses. */
export function Runs({ mock, back }: { mock: boolean; back: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => window.DoglegRuns.build(box.current!, back, true), []);
  return (
    <main className="runs-page" aria-label="Mission runs">
      <PageHeader title="Mission runs" mock={mock} back={back} />
      <div ref={box} />
    </main>
  );
}

import { useEffect, useRef } from "react";
import { PageHeader } from "./Page";

declare global {
  interface Window {
    /** public/career.js, shared with the iPad. */
    DoglegCareer: {
      build: (
        box: HTMLElement,
        close?: () => void,
        wide?: boolean
      ) => () => void;
    };
  }
}

/** The player's whole time in the game from its own logs: sums, a calendar,
    ribbons, ships and milestones. The page itself is the script the iPad
    uses. */
export function Career({ mock, back }: { mock: boolean; back: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => window.DoglegCareer.build(box.current!, back, true), []);
  return (
    <main className="career-page" aria-label="Career">
      <PageHeader title="Career" mock={mock} back={back} />
      <div ref={box} />
    </main>
  );
}

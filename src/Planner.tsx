import { useEffect, useRef } from "react";
import { nav, PageHeader } from "./Page";

declare global {
  interface Window {
    /** public/planner.js, shared with the iPad. */
    DoglegPlanner: {
      build: (
        box: HTMLElement,
        close?: () => void,
        wide?: boolean,
        go?: (page: string) => void
      ) => () => void;
    };
  }
}

/** What to do with the time there is, from the player's own mission times,
    the goods in storage and the build list. The page itself is the script the
    iPad uses. */
export function Planner({ mock, back }: { mock: boolean; back: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(
    () =>
      window.DoglegPlanner.build(box.current!, back, true, (page) =>
        nav.places.find((p) => p.id === page)?.open()
      ),
    []
  );
  return (
    <main className="planner-page" aria-label="Session plan">
      <PageHeader title="Session plan" mock={mock} back={back} />
      <div ref={box} />
    </main>
  );
}

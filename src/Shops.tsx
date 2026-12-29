import { Sheet } from "./Page";
import { useEffect, useRef } from "react";

declare global {
  interface Window {
    /** public/shops.js, shared with the iPad. */
    DoglegShops: {
      build: (
        root: HTMLElement,
        close?: () => void,
        side?: HTMLElement
      ) => () => void;
      /** Set by the page around it, for the button on Prices. */
      open?: () => void;
    };
  }
}
/** What the shops where the player is sell, first what fits the ship. */
export function ShopsPage({
  mock,
  close,
}: {
  mock?: boolean;
  close: () => void;
}) {
  const root = useRef<HTMLDivElement>(null),
    side = useRef<HTMLDivElement>(null);
  useEffect(
    () => window.DoglegShops.build(root.current!, undefined, side.current!),
    []
  );
  return (
    <Sheet
      title="While you're here"
      kind="prices-page"
      mock={mock}
      back={close}
    >
      <div className="sheet-split">
        <div>
          <div ref={root} />
        </div>
        <div ref={side} role="region" aria-label="Details" />
      </div>
    </Sheet>
  );
}

import { Sheet } from "./Page";
import React, { useEffect, useRef } from "react";

declare global {
  interface Window {
    /** public/prices.js, shared with the iPad. */
    DoglegPrices: {
      build: (
        root: HTMLElement,
        close?: () => void,
        side?: HTMLElement
      ) => () => void;
    };
  }
}
/** What goods sell for and where, with the age of each price. */
export function PricesPage({
  mock,
  close,
}: {
  mock?: boolean;
  close: () => void;
}) {
  const root = useRef<HTMLDivElement>(null),
    side = useRef<HTMLDivElement>(null);
  useEffect(
    () => window.DoglegPrices.build(root.current!, undefined, side.current!),
    []
  );
  return (
    <Sheet title="Prices" kind="prices-page" mock={mock} back={close}>
      <div className="sheet-split">
        <div>
          <div ref={root} />
        </div>
        <div ref={side} role="region" aria-label="Details" />
      </div>
    </Sheet>
  );
}

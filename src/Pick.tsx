import { useEffect, useRef, type InputHTMLAttributes } from "react";

type Row = { name: string; note?: string };
type Options = {
  /** Which names to search, the likeliest first. */
  lists: ("items" | "goods" | "ships")[];
  /** Leaves out what is counted by the SCU. */
  pieces?: boolean;
  /** What is at hand. Shown before anything is typed. */
  first?: () => Row[];
  /** What to say when nothing fits. */
  none?: string;
};
declare global {
  interface Window {
    /** public/picker.js, shared with the iPad. */
    DoglegPicker: {
      attach: (
        input: HTMLInputElement,
        options: Options
      ) => { value: () => string; stop: () => void };
    };
  }
}

/** A field for a name: a part of it is enough, and only names on the list are taken. */
export function Pick({
  lists,
  pieces,
  first,
  none,
  ...input
}: Options & InputHTMLAttributes<HTMLInputElement>) {
  const field = useRef<HTMLInputElement>(null),
    near = useRef(first);
  near.current = first;
  useEffect(() => {
    const picker = window.DoglegPicker.attach(field.current!, {
      lists,
      pieces,
      none,
      first: () => near.current?.() || [],
    });
    return picker.stop;
  }, [lists.join(), pieces, none]);
  return (
    <span className="pick">
      <input type="text" maxLength={80} {...input} ref={field} />
    </span>
  );
}

import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

/** One choice out of a few, with a thumb that slides to it. */
export function Segments<T extends string | number>({ label, value, options, onChange, disabled }: {
  label: string; value: T; options: readonly (readonly [T, ReactNode])[]; onChange: (value: T) => void; disabled?: boolean;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [thumb, setThumb] = useState({ x: 0, width: 0 });
  useLayoutEffect(() => {
    const place = () => {
      const on = root.current?.querySelector<HTMLElement>("[aria-pressed=true]");
      if (on) setThumb(old => old.x === on.offsetLeft && old.width === on.offsetWidth ? old : { x: on.offsetLeft, width: on.offsetWidth });
    };
    place();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(place);
    for (const button of root.current!.querySelectorAll("button")) observer.observe(button);
    return () => observer.disconnect();
  }, [value, options.length]);
  return <div className="segments" role="group" aria-label={label} ref={root}>
    {thumb.width > 0 && <i style={{ width: thumb.width, transform: `translateX(${thumb.x}px)` }}/>}
    {options.map(([id, text]) => <button key={id} type="button" aria-pressed={value === id} disabled={disabled} onClick={() => onChange(id)}>{text}</button>)}
  </div>;
}

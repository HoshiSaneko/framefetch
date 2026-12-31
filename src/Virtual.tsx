import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";

/** Draws only the rows in view, so thousands of files stay as light as a dozen. */
export function Virtual<T>({ items, rowHeight, minWidth = 0, gap = 0, label, render }: {
  items: T[];
  /** Height of a row, given the width of a tile and the first item in the row. */
  rowHeight: (width: number, item: T) => number;
  /** Smallest tile width; 0 means one item per row. */
  minWidth?: number;
  gap?: number;
  label: string;
  render: (item: T) => ReactNode;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  const [box, setBox] = useState({ width: 1000, height: 800 });
  useLayoutEffect(() => {
    const measure = () => {
      const width = inner.current?.clientWidth || 1000, height = scroller.current?.clientHeight || 800;
      setBox(old => old.width === width && old.height === height ? old : { width, height });
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(scroller.current!);
    return () => observer.disconnect();
  }, []);
  const columns = minWidth ? Math.max(1, Math.floor((box.width + gap) / (minWidth + gap))) : 1;
  /** Where each row starts, and at the end where the last one stops. */
  const starts = useMemo(() => {
    const width = (box.width - gap * (columns - 1)) / columns, list = [0];
    for (let index = 0; index < items.length; index += columns) list.push(list[list.length - 1] + rowHeight(width, items[index]));
    return list;
  }, [items, columns, box.width, gap]);
  const rows = starts.length - 1;
  const rowAt = (offset: number) => {
    let low = 0, high = rows;
    while (low < high) { const middle = (low + high) >> 1; if (starts[middle + 1] > offset) high = middle; else low = middle + 1; }
    return low;
  };
  const first = Math.max(0, Math.min(rowAt(top) - 3, rows - 1));
  const last = Math.min(rows, rowAt(top + box.height) + 4);
  return <div className="virtual" ref={scroller} aria-label={label} role="region" onScroll={event => setTop(event.currentTarget.scrollTop)}>
    <div ref={inner} style={{ height: starts[rows], position: "relative" }}>
      <div style={{ position: "absolute", insetInline: 0, top: starts[first], display: "grid", columnGap: gap,
        gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`, gridTemplateRows: starts.slice(first + 1, last + 1).map((end, index) => `${end - starts[first + index]}px`).join(" ") }}>
        {items.slice(first * columns, last * columns).map(render)}
      </div>
    </div>
  </div>;
}

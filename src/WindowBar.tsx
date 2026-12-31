import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { desktop } from "./bridge";

export const mac = navigator.userAgent.includes("Mac");

/** Replaces the system title bar. It stays above dialogs, so the window can always be moved or closed. */
export function WindowBar() {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    if (!desktop || mac) return;
    let alive = true, stop: (() => void) | undefined;
    const look = () => void getCurrentWindow().isMaximized().then(value => { if (alive) setMaximized(value); }).catch(() => {});
    look();
    void getCurrentWindow().onResized(look).then(off => { if (alive) stop = off; else off(); }).catch(() => {});
    return () => { alive = false; stop?.(); };
  }, []);
  if (!desktop) return null;
  const run = (action: "minimize" | "toggleMaximize" | "close") => () => void getCurrentWindow()[action]().catch(() => {});
  return <div className="window-bar" data-tauri-drag-region>
    {/* macOS draws its own buttons on the left. */}
    {!mac && <>
      <button type="button" tabIndex={-1} aria-label="最小化" onClick={run("minimize")}><Minus size={16} strokeWidth={1.5}/></button>
      <button type="button" tabIndex={-1} aria-label={maximized ? "还原窗口" : "最大化"} onClick={run("toggleMaximize")}>{maximized ? <Copy size={13} strokeWidth={1.7} style={{ transform: "scaleX(-1)" }}/> : <Square size={13} strokeWidth={1.7}/>}</button>
      <button type="button" tabIndex={-1} aria-label="关闭窗口" onClick={run("close")}><X size={17} strokeWidth={1.5}/></button></>}
  </div>;
}

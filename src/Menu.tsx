import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, MoreHorizontal } from "lucide-react";

export interface MenuItem { label: string; run: () => void; danger?: boolean; icon?: ReactNode; selected?: boolean }

const ROW = 36, MARGIN = 8;
function Popover({ label, items, list, className, text, children }: {
  label: string; items: MenuItem[]; list?: boolean; className: string; text?: string; children: ReactNode;
}) {
  const [position, setPosition] = useState<{ top: number; left: number; width: number } | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const id = useId();
  const close = (focus = false) => { setPosition(null); if (focus) trigger.current?.focus(); };
  useEffect(() => {
    if (!position) return;
    (menu.current?.querySelector<HTMLButtonElement>("[aria-selected=true]") ?? menu.current?.querySelector<HTMLButtonElement>("button"))?.focus();
    const outside = (event: PointerEvent) => {
      if (!menu.current?.contains(event.target as Node) && !trigger.current?.contains(event.target as Node)) setPosition(null);
    };
    const dismiss = (event: Event) => { if (!menu.current?.contains(event.target as Node)) setPosition(null); };
    document.addEventListener("pointerdown", outside);
    window.addEventListener("resize", dismiss);
    window.addEventListener("scroll", dismiss, true);
    return () => {
      document.removeEventListener("pointerdown", outside);
      window.removeEventListener("resize", dismiss);
      window.removeEventListener("scroll", dismiss, true);
    };
  }, [position]);
  const open = () => {
    if (position) { close(); return; }
    const box = trigger.current!.getBoundingClientRect(), height = Math.min(items.length * ROW + 10, innerHeight - MARGIN * 2);
    const width = Math.max(176, list ? box.width : 0);
    setPosition({
      width, left: Math.max(MARGIN, Math.min(box.right - width, innerWidth - width - MARGIN)),
      top: box.bottom + height + MARGIN > innerHeight ? Math.max(MARGIN, box.top - height - 4) : box.bottom + 4,
    });
  };
  return <>
    <button ref={trigger} type="button" className={className} aria-label={label} title={list ? undefined : "更多操作"} role={list ? "combobox" : undefined} aria-valuetext={text}
      aria-haspopup={list ? "listbox" : "menu"} aria-expanded={!!position} aria-controls={position ? id : undefined} onClick={open}
      onKeyDown={event => { if (event.key === "ArrowDown" && !position) { event.preventDefault(); open(); } }}>{children}</button>
    {position && createPortal(<div ref={menu} id={id} role={list ? "listbox" : "menu"} aria-label={label} className="menu" style={position} onKeyDown={event => {
      const buttons = [...menu.current!.querySelectorAll("button")], current = buttons.indexOf(document.activeElement as HTMLButtonElement);
      // Stopped here, or Escape would close the dialog underneath as well.
      event.stopPropagation();
      if (event.key === "Escape" || event.key === "Tab") { event.preventDefault(); close(true); }
      else if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
        event.preventDefault();
        buttons[event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : (current + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length].focus();
      }
    }}>{items.map(item => <button key={item.label} type="button" role={list ? "option" : "menuitem"} aria-selected={list ? !!item.selected : undefined} className={item.danger ? "danger" : undefined} onClick={() => { close(true); item.run(); }}>
      {item.icon}<span>{item.label}</span>{item.selected && <Check size={17} aria-hidden="true"/>}</button>)}</div>, document.body)}
  </>;
}

export function Menu({ label, items }: { label: string; items: MenuItem[] }) {
  return <Popover label={label} items={items} className="icon-button"><MoreHorizontal size={18}/></Popover>;
}

/** A dropdown drawn by the app, so it looks the same on every system. */
export function Select({ label, value, options, onChange, disabled }: {
  label: string; value: string; options: (readonly [string, string])[]; onChange: (value: string) => void; disabled?: boolean;
}) {
  const text = options.find(([id]) => id === value)?.[1] ?? "";
  if (disabled) return <button type="button" className="button select" role="combobox" aria-label={label} aria-expanded={false} disabled><span>{text}</span><ChevronDown/></button>;
  return <Popover label={label} list text={text} className="button select" items={options.map(([id, name]) => ({ label: name, selected: id === value, run: () => onChange(id) }))}><span>{text}</span><ChevronDown aria-hidden="true"/></Popover>;
}

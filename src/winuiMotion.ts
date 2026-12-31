import { useLayoutEffect, type RefObject } from "react";

export const fluentMotion = {
  press: 90,
  release: 230,
  enter: 190,
  exit: 150,
  ease: "cubic-bezier(.2,0,0,1)",
};
const preference = () =>
  window.matchMedia?.("(prefers-reduced-motion: reduce)");
export const canAnimate = (element: Element) =>
  !preference()?.matches && typeof element.animate === "function";

/** Each motion can be interrupted at its displayed position, without a jump. */
export function tween(
  element: HTMLElement,
  frames: Keyframe[],
  duration: number,
  finished?: () => void,
) {
  if (!canAnimate(element)) {
    finished?.();
    return () => {};
  }
  const media = preference();
  const animation = element.animate(frames, {
    duration,
    easing: fluentMotion.ease,
    fill: "both",
  });
  const settle = () => {
    media?.removeEventListener("change", reduce);
    animation.cancel();
    finished?.();
  };
  const reduce = () => {
    if (media?.matches) settle();
  };
  animation.onfinish = settle;
  media?.addEventListener("change", reduce);
  return () => {
    animation.onfinish = null;
    media?.removeEventListener("change", reduce);
    animation.cancel();
  };
}

/** Only an inert visual copy exits; the actual dialog and its auth effects unmount immediately. */
export function useDialogMotion(root: RefObject<HTMLDivElement | null>) {
  useLayoutEffect(() => {
    const backdrop = root.current,
      panel = backdrop?.querySelector<HTMLElement>(".modal");
    if (!backdrop || !panel || !canAnimate(panel)) return;
    let painted = false;
    const frame = requestAnimationFrame(() => {
      painted = true;
    });
    const stopVeil = tween(backdrop, [{ opacity: 0 }, { opacity: 1 }], 170);
    const stopPanel = tween(
      panel,
      [
        { opacity: 0, transform: "translateY(14px) scale(.965)" },
        { opacity: 1, transform: "translateY(0) scale(1)" },
      ],
      fluentMotion.enter,
    );
    return () => {
      cancelAnimationFrame(frame);
      const panelStyle = getComputedStyle(panel),
        veilStyle = getComputedStyle(backdrop);
      const from = {
        opacity: panelStyle.opacity,
        transform: panelStyle.transform,
      };
      const veilOpacity = veilStyle.opacity;
      stopVeil();
      stopPanel();
      if (!painted || !canAnimate(panel)) return;
      const copy = backdrop.cloneNode(true) as HTMLDivElement;
      copy.classList.add("dialog-exit-copy");
      copy.setAttribute("aria-hidden", "true");
      copy.setAttribute("inert", "");
      copy.querySelectorAll("[id],[autofocus]").forEach((node) => {
        node.removeAttribute("id");
        node.removeAttribute("autofocus");
      });
      document.body.appendChild(copy);
      const child = copy.querySelector<HTMLElement>(".modal")!;
      child.removeAttribute("role");
      child.removeAttribute("aria-modal");
      tween(
        child,
        [from, { opacity: 0, transform: "translateY(8px) scale(.985)" }],
        fluentMotion.exit,
      );
      tween(
        copy,
        [{ opacity: veilOpacity }, { opacity: 0 }],
        fluentMotion.exit,
        () => copy.remove(),
      );
    };
  }, [root]);
}


// Long-press for touch screens (the Android app's way into selection mode). Mouse input is left
// alone: desktop keeps Ctrl/Shift+click. The click that follows a long-press is swallowed so the
// row's link doesn't open.
import type { Action } from "svelte/action";

const HOLD_MS = 400;
const MOVE_TOLERANCE = 12;
/** How long after a long-press its trailing click is still swallowed. */
const SWALLOW_MS = 700;

export const longpress: Action<HTMLElement, () => void> = (node, handler) => {
  let fire = handler;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let start = { x: 0, y: 0 };
  let fired = false;
  let swallowUntil = 0;

  const cancel = () => {
    if (timer) clearTimeout(timer);
    timer = null;
  };
  const down = (e: PointerEvent) => {
    if (e.pointerType === "mouse") return;
    fired = false;
    start = { x: e.clientX, y: e.clientY };
    cancel();
    timer = setTimeout(() => {
      timer = null;
      fired = true;
      swallowUntil = Date.now() + SWALLOW_MS;
      fire();
    }, HOLD_MS);
  };
  const move = (e: PointerEvent) => {
    if (timer && Math.hypot(e.clientX - start.x, e.clientY - start.y) > MOVE_TOLERANCE) cancel();
  };
  // The click after a long-press must not reach the row: it would toggle the chapter that was
  // just selected straight back off. iOS sometimes skips that click and sometimes sends it late,
  // so it is stopped at touchend and, failing that, swallowed for a short while by time.
  const click = (e: MouseEvent) => {
    if (!fired && Date.now() > swallowUntil) return;
    fired = false;
    swallowUntil = 0;
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  const touchend = (e: TouchEvent) => {
    cancel();
    if (fired) {
      e.preventDefault();
      fired = false;
      swallowUntil = Date.now() + SWALLOW_MS;
    }
  };
  // iOS shows its own link preview/menu on a long hold; the hold is ours here.
  const contextmenu = (e: Event) => {
    if (fired || timer) e.preventDefault();
  };

  node.style.setProperty("-webkit-touch-callout", "none");
  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", cancel);
  node.addEventListener("pointercancel", cancel);
  node.addEventListener("click", click, true);
  node.addEventListener("contextmenu", contextmenu);
  node.addEventListener("touchend", touchend, { passive: false });
  return {
    update(h) {
      fire = h;
    },
    destroy() {
      cancel();
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", cancel);
      node.removeEventListener("pointercancel", cancel);
      node.removeEventListener("click", click, true);
      node.removeEventListener("contextmenu", contextmenu);
      node.removeEventListener("touchend", touchend);
    },
  };
};

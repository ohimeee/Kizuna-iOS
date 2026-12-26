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
  let touch = false;
  let swallowUntil = 0;

  const cancel = () => {
    if (timer) clearTimeout(timer);
    timer = null;
  };
  const trigger = () => {
    cancel();
    fired = true;
    swallowUntil = Date.now() + SWALLOW_MS;
    fire();
  };
  const down = (e: PointerEvent) => {
    touch = e.pointerType !== "mouse";
    if (!touch) return;
    fired = false;
    start = { x: e.clientX, y: e.clientY };
    cancel();
    timer = setTimeout(trigger, HOLD_MS);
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
  // iOS shows its own link preview/menu on a long hold; the hold is ours here. Android fires
  // contextmenu at its own touch-and-hold delay (a system setting, often shorter than HOLD_MS) and
  // cancels the pointer first, so the timer never ran and the text got selected instead: treat
  // that contextmenu as the long-press (unless this hold already counted as one).
  const contextmenu = (e: Event) => {
    if (fired || timer) e.preventDefault();
    if (touch && !fired) {
      e.preventDefault();
      if (Date.now() > swallowUntil) trigger();
    }
  };
  const selectstart = (e: Event) => {
    if (touch) e.preventDefault();
  };

  node.style.setProperty("-webkit-touch-callout", "none");
  node.style.setProperty("-webkit-user-select", "none");
  node.style.setProperty("user-select", "none");
  node.addEventListener("selectstart", selectstart);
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
      node.removeEventListener("selectstart", selectstart);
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

// Dragging a bottom sheet down to close it, with the same rules as the manga reader's native sheets
// (ReaderSheets.kt, Panel). Phones only: on wide screens Dialog.svelte is a centred dialog.
// A drag may start anywhere on the sheet; while its content is scrolled down, the finger scrolls that.
import type { Action } from "svelte/action";
import { isIOS, isMobile } from "./platform";

/** Whether letting go closes the sheet: dragged a quarter of its height or flicked down, unless the
 *  finger was on its way back up. `speed` in px/s, down is positive. */
export function closesSheet(by: number, height: number, speed: number): boolean {
  if (by <= 0) return false;
  return speed > 1500 || (speed > -300 && by > height / 4);
}

const SLOP = 8; // px before a touch counts as a drag
/** iOS starts its own scroll (or bounce) after about 10 px and then can't be stopped, so a downward
 *  move is claimed before that. Not at the first pixel: that would swallow a shaky tap. */
const CLAIM = 5;
const SLIDE_MS = 200;
const FLICK_MS = 100;

export const sheetDrag: Action<HTMLElement, () => void> = (node, initial) => {
  let onClose = initial;
  if (!isMobile) return;

  const phone = window.matchMedia("(max-width: 600px)");
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  let tracking = false;
  let dragging = false;
  let closing: ReturnType<typeof setTimeout> | undefined;
  let startX = 0;
  let startY = 0;
  let by = 0;
  let recent: { y: number; t: number }[] = []; // the last FLICK_MS of the drag, for its speed

  const slide = (y: number, animate: boolean) => {
    node.style.transition = animate && !reduceMotion.matches ? `transform ${SLIDE_MS}ms cubic-bezier(0.2, 0, 0, 1)` : "none";
    node.style.transform = y ? `translateY(${y}px)` : "";
  };

  /** Touches that belong to what's under the finger: scrolled content, sliders, text boxes. */
  const taken = (target: EventTarget | null) => {
    for (let el = target as HTMLElement | null; el; el = el.parentElement) {
      if (el.scrollTop > 0 || el.matches('input[type="range"], textarea')) return true;
      if (el === node) break;
    }
    return false;
  };

  const start = (e: TouchEvent) => {
    if (closing !== undefined) return;
    if (e.touches.length !== 1) return void (dragging ? end() : (tracking = false));
    if (!phone.matches || taken(e.target)) return;
    tracking = true;
    dragging = false;
    by = 0;
    recent = [];
    startX = e.touches[0].clientX;
    startY = e.touches[0].clientY;
  };

  const move = (e: TouchEvent) => {
    if (!tracking) return;
    const { clientX, clientY } = e.touches[0];
    if (!dragging) {
      const dx = Math.abs(clientX - startX);
      const dy = clientY - startY;
      if (Math.abs(dy) < SLOP && dx < SLOP) {
        if (isIOS && dy >= CLAIM && dy > dx && e.cancelable) e.preventDefault();
        return;
      }
      // Sideways or upwards, or the browser is already scrolling: not a drag of the sheet.
      if (dy <= 0 || dx > dy || !e.cancelable) return void (tracking = false);
      dragging = true;
      startY = clientY; // from here, so the sheet doesn't jump by the slop
      node.style.animation = "none"; // the opening slide would win over the transform
    }
    if (e.cancelable) e.preventDefault();
    e.stopPropagation(); // not a pull to refresh of the page behind it
    recent = [...recent.filter((r) => e.timeStamp - r.t <= FLICK_MS), { y: clientY, t: e.timeStamp }];
    by = Math.max(0, clientY - startY);
    slide(by, false);
  };

  function end(e?: TouchEvent) {
    if (!tracking) return;
    tracking = false;
    if (!dragging) return;
    dragging = false;
    const [first, last] = [recent[0], recent[recent.length - 1]];
    // Held still before letting go: no flick.
    const held = !e || e.timeStamp - last.t > FLICK_MS || last.t === first.t;
    const speed = held ? 0 : ((last.y - first.y) / (last.t - first.t)) * 1000;
    if (e?.type === "touchcancel" || !closesSheet(by, node.offsetHeight, speed)) return slide(0, true);
    slide(node.offsetHeight, true);
    closing = setTimeout(() => {
      closing = undefined;
      onClose();
    }, reduceMotion.matches ? 0 : SLIDE_MS);
  }

  node.addEventListener("touchstart", start, { passive: true });
  node.addEventListener("touchmove", move, { passive: false });
  node.addEventListener("touchend", end);
  node.addEventListener("touchcancel", end);
  return {
    update(fn) {
      onClose = fn;
    },
    destroy() {
      clearTimeout(closing);
      node.removeEventListener("touchstart", start);
      node.removeEventListener("touchmove", move);
      node.removeEventListener("touchend", end);
      node.removeEventListener("touchcancel", end);
    },
  };
};

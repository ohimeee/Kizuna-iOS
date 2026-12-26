// Coming back to a page should land where you left it. SvelteKit restores window scroll on its
// own, but our pages scroll inside their own containers, so pages save their container's
// scrollTop in a snapshot and put it back with restoreScrollTop.

/** What the last navigation was, set by the layout's onNavigate before the new page mounts. */
export const navState = {
  /** The reader chapter we just left, when coming back from a reader. */
  fromChapterId: null as number | null,
};

/** Scrolls `el` to `top` once its content is tall enough (lists fill in after async loads).
 *  Gives up after `timeoutMs`, or as soon as the user touches or wheels the list. */
export function restoreScrollTop(el: HTMLElement | null | undefined, top: number, timeoutMs = 2500) {
  if (!el || !(top > 0)) return;
  const until = performance.now() + timeoutMs;
  let stopped = false;
  const stop = () => {
    stopped = true;
    el.removeEventListener("touchstart", stop);
    el.removeEventListener("wheel", stop);
  };
  el.addEventListener("touchstart", stop, { passive: true });
  el.addEventListener("wheel", stop, { passive: true });
  const step = () => {
    if (stopped) return;
    if (el.scrollHeight - el.clientHeight >= top - 1) {
      el.scrollTop = top;
      // A virtual list may render more rows after the jump and grow; check once more.
      requestAnimationFrame(() => {
        if (!stopped && Math.abs(el.scrollTop - top) > 2 && el.scrollHeight - el.clientHeight >= top - 1) el.scrollTop = top;
        stop();
      });
      return;
    }
    if (performance.now() > until) return stop();
    requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

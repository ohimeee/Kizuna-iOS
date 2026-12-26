// Turning the phone gives a scrolling reader another width, so everything above gets taller or
// shorter while the scroll offset stays: the page on screen became another one (page 5 turned into
// page 3), and in a webtoon often one that was never loaded, so it stayed black. This remembers which
// item (page, paragraph) is a third of the way down the screen, and how far into it, and puts that
// back under the same spot after the width changes.
import type { Action } from "svelte/action";

/** Which of `count` items, stacked top to bottom, reaches past `y`; the last one if none does. */
export function itemAt(count: number, bottomOf: (i: number) => number, y: number): number {
  let lo = 0;
  let hi = count - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (bottomOf(mid) > y) hi = mid;
    else lo = mid + 1;
  }
  return lo;
}

/** `selector`: the items inside the scroller, in reading order. */
export const keepPlace: Action<HTMLElement, string> = (node, selector) => {
  let place: { el: HTMLElement; into: number } | null = null;
  let width = node.clientWidth;
  let queued = false;

  const line = () => node.getBoundingClientRect().top + node.clientHeight / 3;
  const note = () => {
    queued = false;
    if (node.clientWidth !== width) return; // mid-turn: the observer below puts it right first
    const items = node.querySelectorAll<HTMLElement>(selector);
    if (!items.length || node.scrollTop <= 0) return void (place = null); // the very top stays the top
    const y = line();
    const el = items[itemAt(items.length, (i) => items[i].getBoundingClientRect().bottom, y)];
    const r = el.getBoundingClientRect();
    place = { el, into: r.height ? (y - r.top) / r.height : 0 };
  };
  const onScroll = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(note);
  };
  const turned = new ResizeObserver(() => {
    if (node.clientWidth === width) return;
    width = node.clientWidth;
    if (!place?.el.isConnected) return;
    const r = place.el.getBoundingClientRect();
    node.scrollTop += r.top + place.into * r.height - line();
    node.dispatchEvent(new Event("scroll")); // the reader works out its page again even if this moved nothing
  });

  node.addEventListener("scroll", onScroll, { passive: true });
  turned.observe(node);
  return {
    destroy() {
      node.removeEventListener("scroll", onScroll);
      turned.disconnect();
    },
  };
};

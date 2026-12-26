// Android: the order covers are fetched in. Chromium asks for pictures several screens ahead, and
// with big covers those took most of the speed away from the ones being looked at. Covers on screen
// go at once; the rest wait until those are in, nearest first, a few at a time.
const AHEAD = 6;

interface Job {
  el: Element;
  run: () => Promise<unknown>;
}

let waiting: Job[] = [];
let onScreen = 0;
let ahead = 0;
let listening = false;
let timer: ReturnType<typeof setTimeout> | undefined;

/** How far an element is outside the window, in px (0 = on screen). */
export function distance(top: number, bottom: number, height: number): number {
  return top > height ? top - height : bottom < 0 ? -bottom : 0;
}

function pump() {
  const jobs = waiting
    .filter((j) => j.el.isConnected) // the list was left or changed
    .map((j) => {
      const r = j.el.getBoundingClientRect();
      return { j, d: distance(r.top, r.bottom, innerHeight) };
    })
    .sort((a, b) => a.d - b.d);
  waiting = [];
  for (const { j, d } of jobs) {
    if (d === 0) {
      onScreen++;
      void j.run().finally(() => { onScreen--; pump(); });
    } else if (onScreen === 0 && ahead < AHEAD) {
      ahead++;
      void j.run().finally(() => { ahead--; pump(); });
    } else waiting.push(j);
  }
}

function soon() {
  if (!waiting.length || timer !== undefined) return;
  timer = setTimeout(() => {
    timer = undefined;
    pump();
  }, 60);
}

/** Runs `run` (which must not throw) when it's this cover's turn. A picture can still fail while its
 *  tile is being removed: there's no element then, and nothing to load. */
export function queueCover(el: Element | null | undefined, run: () => Promise<unknown>) {
  if (!el) return;
  if (!listening) {
    listening = true;
    document.addEventListener("scroll", soon, { passive: true, capture: true });
  }
  waiting.push({ el, run });
  soon();
}

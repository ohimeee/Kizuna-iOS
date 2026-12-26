// Pull to refresh (Android's swipe-down on a list): a touch that starts with everything under the
// finger scrolled to the top and drags down pulls a round refresh indicator after it; letting go
// past THRESHOLD runs onRefresh and keeps the indicator spinning until it settles. Touch only.
import type { Action } from "svelte/action";
import { ICONS } from "./components/icons";

const THRESHOLD = 72; // px of (damped) pull that triggers a refresh
const MAX_PULL = 120;
const DAMPING = 0.5;

export type PullRefreshOptions = { enabled?: boolean; onRefresh: () => Promise<unknown> };

export const pullRefresh: Action<HTMLElement, PullRefreshOptions> = (node, initial) => {
  let opts = initial;
  let startX = 0;
  let startY = 0;
  let tracking = false;
  let pulling = false;
  let busy = false;
  let pull = 0;

  const ind = document.createElement("div");
  ind.className = "pull-refresh";
  ind.setAttribute("aria-hidden", "true");
  ind.innerHTML = ICONS["refresh"] ?? "";
  Object.assign(ind.style, {
    position: "fixed",
    left: "50%",
    top: "calc(var(--safe-top, 0px) + 56px)",
    zIndex: "30",
    width: "40px",
    height: "40px",
    marginLeft: "-20px",
    display: "grid",
    placeItems: "center",
    borderRadius: "50%",
    background: "var(--surface-container-high)",
    color: "var(--primary)",
    boxShadow: "0 2px 6px rgb(0 0 0 / 0.3)",
    pointerEvents: "none",
    opacity: "0",
    transform: "translateY(-48px)",
  } satisfies Partial<CSSStyleDeclaration>);
  const svg = ind.querySelector("svg");
  if (svg) Object.assign(svg.style, { width: "24px", height: "24px", fill: "currentColor" });

  const show = (y: number, animate: boolean) => {
    ind.style.transition = animate ? "transform 200ms cubic-bezier(0.2, 0, 0, 1), opacity 200ms" : "none";
    ind.style.opacity = y > 0 ? String(Math.min(1, y / THRESHOLD)) : "0";
    ind.style.transform = `translateY(${y - 48}px) rotate(${(y / THRESHOLD) * 270}deg)`;
  };

  /** Whether anything between the touched element and node is scrolled down. */
  const scrolledDown = (target: EventTarget | null) => {
    for (let el = target as HTMLElement | null; el; el = el.parentElement) {
      if (el.scrollTop > 0) return true;
      if (el === node) break;
    }
    return false;
  };

  const start = (e: TouchEvent) => {
    if (busy || opts.enabled === false || e.touches.length !== 1 || scrolledDown(e.target)) return;
    tracking = true;
    pulling = false;
    pull = 0;
    startX = e.touches[0].clientX;
    startY = e.touches[0].clientY;
  };

  const move = (e: TouchEvent) => {
    if (!tracking) return;
    const dx = e.touches[0].clientX - startX;
    const dy = e.touches[0].clientY - startY;
    if (!pulling) {
      if (Math.abs(dy) < 8 && Math.abs(dx) < 8) return;
      // Sideways or upwards: a scroll or a swipe, not a pull.
      if (dy <= 0 || Math.abs(dx) > dy) return void (tracking = false);
      pulling = true;
    }
    if (e.cancelable) e.preventDefault(); // no overscroll glow under the indicator
    pull = Math.min(MAX_PULL, Math.max(0, dy * DAMPING));
    show(pull, false);
  };

  const end = async () => {
    if (!tracking) return;
    tracking = false;
    if (!pulling) return;
    pulling = false;
    if (pull < THRESHOLD) return show(0, true);
    busy = true;
    show(THRESHOLD, true);
    svg?.animate([{ transform: "rotate(0deg)" }, { transform: "rotate(360deg)" }], { duration: 800, iterations: Infinity });
    try {
      await opts.onRefresh();
    } finally {
      svg?.getAnimations().forEach((a) => a.cancel());
      busy = false;
      show(0, true);
    }
  };

  document.body.appendChild(ind);
  node.addEventListener("touchstart", start, { passive: true });
  node.addEventListener("touchmove", move, { passive: false });
  node.addEventListener("touchend", end);
  node.addEventListener("touchcancel", end);
  return {
    update(o) {
      opts = o;
    },
    destroy() {
      ind.remove();
      node.removeEventListener("touchstart", start);
      node.removeEventListener("touchmove", move);
      node.removeEventListener("touchend", end);
      node.removeEventListener("touchcancel", end);
    },
  };
};

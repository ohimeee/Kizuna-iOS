// Pull past the start or end of a chapter for the previous or next one: one feel for both readers,
// from the old app's novel reader (docs/novel-reader-ui-notes.md, "Chapter switching"). Two-phase
// rubber band: easy for the first PULL_SOFT px, noticeably stiffer up to PULL_HARD, and reaching
// PULL_HARD *is* the confirmation (no release step). Only a finger on the screen pulls: momentum
// from a fling never does.

/** Resisted px where the pull gets stiffer and the hint says "keep pulling". */
export const PULL_SOFT = 40;
/** Resisted px that switches the chapter. */
export const PULL_HARD = 70;

const EASY = 0.5; // resisted px per px of finger travel, first phase
const STIFF = 0.25; // second phase
const NONE_MAX = 36; // no chapter that way: a short, stiff band and nothing happens

/** Finger travel (px, ≥ 0) → how far the page follows it. */
export function pullDistance(travel: number, hasTarget: boolean): number {
  const t = Math.max(0, travel);
  if (!hasTarget) return Math.min(t * 0.2, NONE_MAX);
  const easyTravel = PULL_SOFT / EASY;
  if (t <= easyTravel) return t * EASY;
  return Math.min(PULL_HARD, PULL_SOFT + (t - easyTravel) * STIFF);
}

/** Whether a pull that far switches the chapter. */
export const pullCommits = (px: number, hasTarget: boolean) => hasTarget && px >= PULL_HARD - 0.01;

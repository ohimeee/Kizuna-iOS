// Covers that failed can try again once something changed that may fix them (a manga extension
// was just installed, e.g. while moving in from the old app). CoverCard watches `epoch`.
export const coverRetry = $state({ epoch: 0 });

export function retryFailedCovers() {
  coverRetry.epoch++;
}

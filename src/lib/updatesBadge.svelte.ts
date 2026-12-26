// The Updates tab's badge: how many chapters on the Updates screen are unread. Refreshed after
// each navigation and when the app comes back to the front (a background update may have run).
import { invoke } from "@tauri-apps/api/core";

let count = $state(0);
let pending = false;

export const updatesBadge = {
  get count() {
    return count;
  },
  refresh() {
    if (pending) return;
    pending = true;
    invoke<number>("updates_unread_count")
      .then((n) => (count = n))
      .catch(() => {})
      .finally(() => (pending = false));
  },
};

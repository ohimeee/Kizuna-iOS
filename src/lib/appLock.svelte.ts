// App lock (More -> Security, Android): the app opens locked and locks again when it comes back
// after `appLockAfter` minutes in the background (0 = every time). Unlocking asks for the
// fingerprint / face or the phone's screen lock.
import { invoke } from "@tauri-apps/api/core";
import { settings } from "./settings.svelte";

class AppLockStore {
  locked = $state(false);
  /** The system prompt is up: its own pause/resume mustn't lock again. */
  private authenticating = false;
  private hiddenAt = 0;
  /** The native manga reader is in front: this page is hidden but the app is in use. The reader
   *  keeps the time itself and closes with "locked" when the lock is due. */
  private nativeReader = false;

  /** At startup, once settings are loaded. */
  start() {
    if (settings.values.appLock) this.locked = true;
  }

  onHidden() {
    if (!this.authenticating && !this.nativeReader) this.hiddenAt = Date.now();
  }

  nativeReaderOpened() {
    this.nativeReader = true;
  }

  nativeReaderClosed(lock: boolean) {
    this.nativeReader = false;
    this.hiddenAt = 0;
    if (lock && settings.values.appLock) this.locked = true;
  }

  onVisible() {
    if (this.nativeReader) return;
    const after = settings.values.appLockAfter;
    if (!settings.values.appLock || this.authenticating || !this.hiddenAt) return;
    if (Date.now() - this.hiddenAt >= after * 60_000) this.locked = true;
    this.hiddenAt = 0;
  }

  /** Shows the system prompt; true when the user confirmed. */
  async authenticate(): Promise<boolean> {
    if (this.authenticating) return false;
    this.authenticating = true;
    try {
      return await invoke<boolean>("app_lock_authenticate");
    } catch (e) {
      console.error("App lock prompt failed", e);
      return false;
    } finally {
      // The prompt's activity may report "visible" a moment after it closes.
      setTimeout(() => (this.authenticating = false), 800);
    }
  }

  async unlock() {
    if (await this.authenticate()) this.locked = false;
  }
}

export const appLock = new AppLockStore();

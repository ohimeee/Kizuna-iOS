// The web side of the app log (src-tauri/src/applog.rs): uncaught errors, rejected promises,
// console.error and failure toasts are written to the log file on every platform, so More ->
// Data and storage -> Share logs has them even in ship builds (where ErrorLog's banner is off).
// With "Verbose logging" on, console.warn and page changes are written too.
import { invoke } from "@tauri-apps/api/core";
import { settings } from "./settings.svelte";

type Level = "error" | "warn" | "info";

export function log(level: Level, text: string) {
  if (level === "info" && !settings.values.verboseLogging) return;
  // Caught here, so a failing call can't come back as an unhandled rejection and log again.
  invoke("log_append", { level, text: text.slice(0, 4000) }).catch(() => {});
}

function describe(v: unknown): string {
  if (v instanceof Error) return `${v.name}: ${v.message}${v.stack ? `\n${v.stack}` : ""}`;
  if (typeof v === "string") return v;
  try {
    return JSON.stringify(v);
  } catch {
    return String(v);
  }
}

/** Failure toasts ("Couldn't …", "… failed") are the errors people actually see. */
const FAILURE = /^(couldn['’]t|can['’]t|failed|error)\b|\bfailed\b/i;
export function logToast(text: string) {
  if (FAILURE.test(text)) log("warn", `toast: ${text}`);
}

let installed = false;
export function installAppLog() {
  if (installed || typeof window === "undefined") return;
  installed = true;
  window.addEventListener("error", (e) => log("error", describe(e.error ?? e.message)));
  window.addEventListener("unhandledrejection", (e) => log("error", `Unhandled: ${describe(e.reason)}`));
  const origError = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    log("error", args.map(describe).join(" "));
    origError(...args);
  };
  const origWarn = console.warn.bind(console);
  console.warn = (...args: unknown[]) => {
    if (settings.values.verboseLogging) log("warn", args.map(describe).join(" "));
    origWarn(...args);
  };
}

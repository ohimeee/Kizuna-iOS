// What to say after a library update. Android: what was found, and separately which sites had
// problems, in readable words. The full errors are in the app log (src-tauri/src/errors.rs).
import { updateSummary, type LibraryUpdateResult, type UpdateFailure } from "./api";

export interface Message { text: string; ms?: number }

const titles = (n: number) => `${n} title${n === 1 ? "" : "s"}`;

const REASON: Record<UpdateFailure["kind"], string> = {
  down: "is down right now",
  noAnswer: "isn't answering right now",
  offline: "can't be reached",
  notInstalled: "isn't installed",
  check: "asks for a check: open it in Browse",
  other: "had a problem",
};

/** "NovelFire is down right now. 2 titles weren't checked." */
export function failureText(failures: UpdateFailure[]): string {
  const missed = `${titles(failures.length)} ${failures.length === 1 ? "wasn't" : "weren't"} checked`;
  // Several sites at once that can't even be looked up: it's the phone, not the sites.
  const ids = new Set(failures.map((f) => f.sourceId));
  if (ids.size > 1 && failures.every((f) => f.kind === "offline")) return `You seem to be offline. ${missed}.`;

  const bySource = new Map<string, { name: string; kind: UpdateFailure["kind"]; count: number }>();
  for (const f of failures) {
    const s = bySource.get(f.sourceId);
    if (s) s.count++;
    else bySource.set(f.sourceId, { name: f.sourceName ?? "A source", kind: f.kind, count: 1 });
  }
  const list = [...bySource.values()].sort((a, b) => b.count - a.count);
  const says = list.slice(0, 2).map((s) => `${s.name} ${REASON[s.kind]}`);
  const more = list.length - says.length;
  if (more > 0) return `${missed}: ${says.join(", ")}, and ${more} more source${more === 1 ? "" : "s"} had problems.`;
  return `${says.join(", and ")}. ${missed}.`;
}

export function updateMessages(r: LibraryUpdateResult, android: boolean): Message[] {
  if (!android) {
    const out: Message[] = [{ text: updateSummary(r) }];
    if (r.errors.length) out.push({ text: `${r.errors.length} failed: ${r.errors[0]}`, ms: 8000 });
    return out;
  }
  if (!r.failures.length) return [{ text: updateSummary(r) }];
  const failed = failureText(r.failures);
  // Nothing was checked: "No new chapters" would be a guess.
  if (!r.newChapters && r.failures.length >= r.checked) return [{ text: failed, ms: 8000 }];
  return [{ text: updateSummary(r), ms: 8000 }, { text: failed, ms: 8000 }];
}

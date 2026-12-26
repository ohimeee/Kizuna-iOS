// Importing a phone backup (More -> Library and the onboarding share it). The file picker,
// the import itself and the summary it leaves for <BackupImportDialog>.
import { toast } from "$lib/components/Toasts.svelte";
import { api, errorText, type BackupImportResult } from "./api";
import { settings } from "./settings.svelte";
import { listen } from "@tauri-apps/api/event";
import { isIOS, isMobile } from "./platform";

class BackupImportStore {
  importing = $state(false);
  result = $state<BackupImportResult | null>(null);
  reposAdded = $state(0);
  dialogOpen = $state(false);
  /** Android: titles restored so far; null while the backup is being read. */
  progress = $state<{ done: number; total: number } | null>(null);
  progressOpen = $state(false);

  /** Opens the file picker; must run from a click. */
  pick() {
    if (this.importing) return;
    const input = document.createElement("input");
    input.type = "file";
    // iOS and Android map `accept` to known file types and grey out the rest, and .tachibk isn't
    // one; there, allow any file (the import itself rejects anything that isn't a backup).
    if (!isMobile) input.accept = ".tachibk,.proto.gz,.gz";
    input.onchange = () => {
      const file = input.files?.[0];
      if (file) this.run(file);
    };
    input.click();
  }

  private async run(file: File) {
    await this.runBytes(new Uint8Array(await file.arrayBuffer()));
  }

  /** Imports a backup's bytes (a picked file, or an automatic backup being restored). */
  async runBytes(bytes: Uint8Array) {
    if (this.importing) return;
    this.importing = true;
    let stop: (() => void) | undefined;
    try {
      if (!isIOS) {
        this.progress = null;
        this.progressOpen = true;
        stop = await listen<{ done: number; total: number }>("backup-import-progress", (e) => (this.progress = e.payload));
      }
      const result = await api.backupImport(bytes);
      const known = new Set(settings.values.mangaRepos);
      const fresh = [...new Set(result.repos.map((r) => r.trim()))].filter((r) => r && !known.has(r));
      if (fresh.length) settings.set("mangaRepos", [...settings.values.mangaRepos, ...fresh]);
      this.reposAdded = fresh.length;
      // A restore asks for its sources again, also ones removed from "Sources to install" before.
      if (!isIOS && settings.values.dismissedSources.length) settings.set("dismissedSources", []);
      this.result = result;
      this.dialogOpen = true;
    } catch (err) {
      toast(`Couldn't import: ${errorText(err)}`);
    } finally {
      stop?.();
      this.progressOpen = false;
      this.importing = false;
    }
  }
}

export const backupImport = new BackupImportStore();

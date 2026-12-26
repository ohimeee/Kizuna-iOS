// Creating a backup (More -> Library): a .tachibk that restores here and in the old Android app.
// Desktop asks where to save it first; Android builds it, then shows the system "Save to…" picker.
import { save } from "@tauri-apps/plugin-dialog";
import { toast } from "$lib/components/Toasts.svelte";
import { api, errorText } from "./api";
import { isAndroid } from "./platform";

class BackupCreateStore {
  creating = $state(false);

  async run() {
    if (this.creating) return;
    this.creating = true;
    try {
      let path: string | undefined;
      if (!isAndroid) {
        const chosen = await save({
          defaultPath: await api.backupFileName(),
          filters: [{ name: "Kizuna backup", extensions: ["tachibk"] }],
        });
        if (!chosen) return;
        path = chosen;
      }
      const r = await api.backupCreate(path);
      if (!r.saved) return;
      const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;
      toast(`Backup saved: ${plural(r.entries, "entry")}, ${plural(r.chapters, "chapter")}`.replace("entrys", "entries"));
      if (r.skipped) toast(`${plural(r.skipped, "entry")} from web-only sources weren't included`.replace("entrys", "entries"), undefined, 8000);
    } catch (err) {
      toast(`Couldn't create the backup: ${errorText(err)}`);
    } finally {
      this.creating = false;
    }
  }
}

/** Library list as a CSV (a spreadsheet of titles), for keeping track outside Kizuna. */
class LibraryExportStore {
  exporting = $state(false);

  async run() {
    if (this.exporting) return;
    this.exporting = true;
    try {
      let path: string | undefined;
      if (!isAndroid) {
        const chosen = await save({ defaultPath: await api.libraryExportFileName(), filters: [{ name: "CSV", extensions: ["csv"] }] });
        if (!chosen) return;
        path = chosen;
      }
      if (await api.libraryExport(path)) toast("Library list saved");
    } catch (err) {
      toast(`Couldn't export the library: ${errorText(err)}`);
    } finally {
      this.exporting = false;
    }
  }
}

export const libraryExport = new LibraryExportStore();

export const backupCreate = new BackupCreateStore();

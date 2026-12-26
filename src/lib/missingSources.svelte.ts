// The sources library titles need that aren't installed (Browse -> "Sources to install").
// Worked out from the library, so it's there after a restore's summary is closed and after a
// restart, until each one is installed or dismissed.
import { toast } from "$lib/components/Toasts.svelte";
import { api, errorText, type IndexEntry, type MissingSource } from "./api";
import { hasMihon } from "./platform";
import { mangaApi, type InstalledExtension, type RepoExtension } from "./manga";
import { settings } from "./settings.svelte";
import { sources } from "./sources.svelte";

/** What can be done about a missing source. */
export type Offer =
  /** One of Kizuna's own sources: the novel ones, and on iOS the manga ones. */
  | { type: "novel"; entry: IndexEntry }
  | { type: "manga"; entry: RepoExtension }
  /** Its extension is installed but not loaded (untrusted, or it failed): see Extensions. */
  | { type: "installed" }
  /** No added repo has it. */
  | { type: "none" }
  /** iOS: it's a Mihon extension's, and those don't run there. */
  | { type: "unavailable" }
  /** The source list or repos couldn't be loaded. */
  | { type: "unknown" };

class MissingSourcesStore {
  all = $state<MissingSource[]>([]);
  offers = $state<Record<string, Offer>>({});
  looking = $state(false);
  busy = $state<Record<string, boolean>>({});
  #run = 0;

  of(kind: MissingSource["kind"]): MissingSource[] {
    return this.shown.filter((m) => m.kind === kind);
  }

  get shown(): MissingSource[] {
    const hidden = new Set(settings.values.dismissedSources);
    return this.all.filter((m) => !hidden.has(m.id));
  }

  /** Reloads the list, then looks up where each source can be installed from. */
  async refresh() {
    const run = ++this.#run;
    try {
      const all = await api.sourcesMissing();
      if (run !== this.#run) return;
      this.all = all;
    } catch (e) {
      console.error("listing missing sources", e);
      return;
    }
    const want = this.shown.filter((m) => !this.offers[m.id] || this.offers[m.id].type !== m.kind);
    if (!want.length) {
      this.looking = false;
      return;
    }
    this.looking = true;
    const novels = want.filter((m) => m.kind === "novel");
    const manga = want.filter((m) => m.kind === "manga");
    const found: Record<string, Offer> = {};
    await Promise.all(hasMihon ? [this.#findOwn(novels, found), this.#findManga(manga, found)] : [this.#findOwn(want, found)]);
    if (run !== this.#run) return;
    this.offers = { ...this.offers, ...found };
    this.looking = false;
  }

  /** Looks in Kizuna's own source list: novels, and on iOS manga too. */
  async #findOwn(want: MissingSource[], found: Record<string, Offer>) {
    if (!want.length) return;
    const index = await api.sourcesIndex().catch(() => null);
    for (const m of want) {
      const entry = index?.find((e) => e.sourceId === m.id);
      found[m.id] = entry ? { type: "novel", entry } : { type: !index ? "unknown" : m.kind === "manga" ? "unavailable" : "none" };
    }
  }

  async #findManga(want: MissingSource[], found: Record<string, Offer>) {
    if (!want.length) return;
    const repos = settings.values.mangaRepos;
    const [listing, installed] = await Promise.all([
      repos.length ? mangaApi.repoList(repos).catch(() => null) : { extensions: [], errors: [] },
      mangaApi.extensions().catch((): InstalledExtension[] => []),
    ]);
    const have = new Set(installed.map((e) => e.pkgName));
    for (const m of want) {
      const entry = listing?.extensions.find((e) => e.sources.some((s) => s.id === m.id));
      if (entry) found[m.id] = have.has(entry.pkg) ? { type: "installed" } : { type: "manga", entry };
      // A repo that didn't load may be the one that has it.
      else found[m.id] = { type: listing && !listing.errors.length ? "none" : "unknown" };
    }
  }

  async install(m: MissingSource) {
    const offer = this.offers[m.id];
    if (this.busy[m.id] || !offer) return;
    this.busy[m.id] = true;
    try {
      if (offer.type === "novel") {
        await api.sourceInstall(offer.entry);
        await sources.refresh();
        toast(`Installed ${m.name}`);
      } else if (offer.type === "manga") {
        const ext = await mangaApi.install(offer.entry);
        if (ext.trusted === false) {
          this.offers[m.id] = { type: "installed" };
          toast(`Installed ${m.name}, but it isn't signed by its repo's key, so it isn't loaded. Check it in Extensions.`, undefined, 9000);
        } else toast(`Installed ${m.name}`);
      }
      await this.refresh();
    } catch (e) {
      toast(`Couldn't install ${m.name}: ${errorText(e)}`, undefined, 8000);
    } finally {
      this.busy[m.id] = false;
    }
  }

  dismiss(m: MissingSource) {
    settings.set("dismissedSources", [...settings.values.dismissedSources, m.id]);
    toast(`${m.name} removed from this list`, {
      label: "Undo",
      run: () => settings.set("dismissedSources", settings.values.dismissedSources.filter((id) => id !== m.id)),
    });
  }
}

export const missingSources = new MissingSourcesStore();

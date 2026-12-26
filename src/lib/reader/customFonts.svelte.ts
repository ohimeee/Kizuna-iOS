// Fonts the user added to the novel reader (files in <app data>/fonts, src-tauri/src/fonts.rs).
// The `fontFamily` setting holds "custom:<file>" for one of them.
import { api } from "$lib/api";
import { CUSTOM_FONT, customFontFile, fontName } from "./fontNames";

const loading = new Map<string, Promise<void>>();

/** The CSS font family a font file is registered under. */
const family = (file: string) => `Kizuna ${file.replace(/["\\]/g, "")}`;

/** For `font-family`; falls back to the app's font while (or if) the file isn't there. */
export const customFontCss = (file: string) => `"${family(file)}", var(--font-ui)`;

async function register(file: string, bytes: ArrayBuffer) {
  const face = new FontFace(family(file), bytes);
  await face.load(); // rejects when the file is damaged
  document.fonts.add(face);
}

/** Makes a font file usable on the page. */
function load(file: string): Promise<void> {
  let p = loading.get(file);
  if (!p) {
    p = api.readerFontRead(file).then((bytes) => register(file, bytes));
    p.catch(() => loading.delete(file));
    loading.set(file, p);
  }
  return p;
}

/** Loads the font a `fontFamily` setting names, if it's a custom one. Never fails, and waits at
 *  most a second: text in the fallback font beats no text. */
export function fontReady(setting: string): Promise<unknown> {
  const file = customFontFile(setting);
  if (!file) return Promise.resolve();
  const loaded = load(file).catch((e) => console.error("loading the reader font", file, e));
  return Promise.race([loaded, new Promise((r) => setTimeout(r, 1000))]);
}

class CustomFonts {
  files = $state<string[]>([]);

  /** Reads the list and loads each font, so its button is drawn in it. */
  async refresh() {
    this.files = await api.readerFontsList();
    for (const f of this.files) load(f).catch((e) => console.error("loading the reader font", f, e));
  }

  /** Adds a picked file; returns the setting that uses it. */
  async add(file: File): Promise<string> {
    const bytes = await file.arrayBuffer();
    try {
      await new FontFace("Kizuna check", bytes.slice(0)).load();
    } catch {
      throw `${file.name} isn't a font Kizuna can use. Pick a TTF, OTF, WOFF or WOFF2 file.`;
    }
    const saved = await api.readerFontAdd(file.name, bytes);
    this.forget(saved); // the same name again replaces the old font
    await this.refresh();
    return CUSTOM_FONT + saved;
  }

  async remove(file: string) {
    await api.readerFontRemove(file);
    this.forget(file);
    await this.refresh();
  }

  private forget(file: string) {
    loading.delete(file);
    for (const f of [...document.fonts]) if (f.family.replace(/"/g, "") === family(file)) document.fonts.delete(f);
  }
}

export const customFonts = new CustomFonts();
export { customFontFile, fontName };

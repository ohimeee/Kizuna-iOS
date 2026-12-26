export const CUSTOM_FONT = "custom:";

/** The font file a `fontFamily` setting names, or null for a built-in font. */
export const customFontFile = (setting: string) => (setting.startsWith(CUSTOM_FONT) ? setting.slice(CUSTOM_FONT.length) : null);

/** A font file's name for its button: "OpenDyslexic-Regular.otf" -> "OpenDyslexic". */
export function fontName(file: string): string {
  const stem = file.replace(/\.[^.]+$/, "");
  return stem.replace(/[-_ ]?(regular|variablefont.*)$/i, "").replace(/[-_]+/g, " ").trim() || stem;
}

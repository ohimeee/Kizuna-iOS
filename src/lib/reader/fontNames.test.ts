import { describe, expect, it } from "vitest";
import { customFontFile, fontName } from "./fontNames";

describe("custom font names", () => {
  it("reads the setting", () => {
    expect(customFontFile("custom:My Font.ttf")).toBe("My Font.ttf");
    expect(customFontFile("lora")).toBe(null);
  });

  it("makes a readable label", () => {
    expect(fontName("OpenDyslexic-Regular.otf")).toBe("OpenDyslexic");
    expect(fontName("Comic_Neue-Bold.ttf")).toBe("Comic Neue Bold");
    expect(fontName("Literata-VariableFont_opsz-wght.ttf")).toBe("Literata");
    expect(fontName("Regular.ttf")).toBe("Regular");
  });
});

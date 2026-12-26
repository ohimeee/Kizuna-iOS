import { describe, expect, it } from "vitest";
import { pickApk } from "./updater.svelte";

const asset = (name: string) => ({ name, browser_download_url: `https://github.com/ohimeee/Kizuna/releases/download/v0.5.0/${name}` });

describe("pickApk", () => {
  const assets = [asset("kizuna-beta-0.5.0-arm64.apk"), asset("kizuna-beta-0.5.0-x86_64.apk"), asset("notes.txt")];

  it("picks the APK for the CPU", () => {
    expect(pickApk(assets, "aarch64")).toContain("arm64.apk");
    expect(pickApk(assets, "x86_64")).toContain("x86_64.apk");
  });

  it("picks the published release names", () => {
    const assets = [asset("Kizuna-arm64-v8a-release.apk"), asset("Kizuna-x86_64-release.apk"), asset("Kizuna-universal-release.apk")];
    expect(pickApk(assets, "aarch64")).toContain("Kizuna-arm64-v8a-release.apk");
    expect(pickApk(assets, "x86_64")).toContain("Kizuna-x86_64-release.apk");
  });

  it("falls back to a universal APK, else nothing", () => {
    expect(pickApk([asset("kizuna-beta-0.5.0-universal.apk")], "aarch64")).toContain("universal.apk");
    expect(pickApk([asset("kizuna-beta-0.5.0-x86_64.apk")], "aarch64")).toBeNull();
    expect(pickApk([], "aarch64")).toBeNull();
  });
});

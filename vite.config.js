import { defineConfig } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// Android's WebView keeps :hover on the last thing tapped, so its tint stayed there until the next
// tap (some phones even report a mouse, so `@media (hover: none)` doesn't help). On Android the same
// rules apply only while the finger is down; everywhere else they're unchanged.
const androidHover = {
  postcssPlugin: "android-hover",
  /** @param {any} root */
  Once(root) {
    // Svelte drops selectors it can't find in the component unless they're marked global.
    const svelte = /\.svelte/.test(root.source?.input.file ?? "");
    const on = (/** @type {string} */ html) => (svelte ? `:global(:where(${html}))` : `:where(${html})`);
    root.walkRules(/:hover/, (/** @type {any} */ rule) => {
      // A component's styles come by twice: before Svelte and in the bundle.
      if (rule.selector.includes("html:not(.android)")) return;
      const hovers = rule.selectors.filter((/** @type {string} */ s) => s.includes(":hover"));
      const rest = rule.selectors.filter((/** @type {string} */ s) => !s.includes(":hover"));
      const touchReset = rule.parent?.type === "atrule" && /hover:\s*none/.test(rule.parent.params);
      const tint = rule.nodes.every((/** @type {any} */ d) => d.type !== "decl" || ["background", "background-color", "filter"].includes(d.prop));
      if (tint && !touchReset) rule.after(rule.clone({ selectors: hovers.map((/** @type {string} */ s) => `${on("html.android")} ${s.replaceAll(":hover", ":active")}`) }));
      rule.selectors = [...rest, ...hovers.map((/** @type {string} */ s) => `${on("html:not(.android)")} ${s}`)];
    });
  },
};

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [sveltekit()],
  css: { postcss: { plugins: [androidHover] } },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
}));

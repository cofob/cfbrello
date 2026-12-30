import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { getThemeScript } from "@cofob2/design-system-css";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig, type Plugin } from "vite";

/** Emits the theme script, which must run before the first paint, and the service worker with its list of files. */
const extraFiles: Plugin = {
  name: "extra-files",
  configureServer(server) {
    server.middlewares.use("/theme.js", (_request, response) => {
      response.setHeader("content-type", "text/javascript").end(getThemeScript());
    });
  },
  generateBundle(_options, bundle) {
    this.emitFile({ type: "asset", fileName: "theme.js", source: getThemeScript() });
    const files = Object.keys(bundle).filter((name) => name.startsWith("assets/"));
    const version = createHash("sha256").update(files.join()).digest("hex").slice(0, 12);
    const source = readFileSync("src/sw.js", "utf8")
      .replace("__VERSION__", version)
      .replace("__FILES__", JSON.stringify(files.map((name) => `/${name}`)));
    this.emitFile({ type: "asset", fileName: "sw.js", source });
  },
};

const backend = "http://127.0.0.1:8080";

export default defineConfig({
  plugins: [svelte(), extraFiles],
  build: { target: "es2023", chunkSizeWarningLimit: 1500 },
  server: { proxy: { "/api": backend, "/auth": backend, "/oauth": backend } },
});

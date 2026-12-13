import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// The web's builds start from their own main: the app's window never carries any of them. Each is a folder of
// the site: the web version under /app/, the demo under /demo/.
// The demo is open to anyone with its address, and to no search engine (also `_headers`).
type Site = { base: string; main: string; head?: string };
const SITES: Record<string, Site | undefined> = {
  web: { base: "/app/", main: "/src/web/main.ts" },
  demo: { base: "/demo/", main: "/src/demo/main.ts", head: '<meta name="robots" content="noindex" />' },
};

const mainOf = ({ main, head }: Site): Plugin => ({
  name: "site-main",
  transformIndexHtml: {
    order: "pre",
    handler: (html) => html.replace("/src/main.ts", main).replace("<head>", head ? `<head>\n    ${head}` : "<head>"),
  },
});

export default defineConfig(({ mode }) => {
  const site = SITES[mode];
  return {
    plugins: [svelte(), site && mainOf(site)],
    ...(site && { base: site.base, build: { outDir: `../target/web-site${site.base}`, emptyOutDir: true } }),
    clearScreen: false,
    server: { port: 5173, strictPort: true },
  };
});

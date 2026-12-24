import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";

const PREFIX = "learn-ielts-shell-";
const FILE = "sw.js";

/** Every file the app may ask for, so that no lazy page is missing without a network. */
export function precacheList(emitted: readonly string[], publicFiles: readonly string[]): string[] {
  return [...emitted, ...publicFiles]
    .filter((file) => file !== FILE && !file.endsWith(".map"))
    .map((file) => `/${file}`)
    .sort();
}

const filesUnder = (root: string): string[] =>
  root === ""
    ? []
    : readdirSync(root, { recursive: true, encoding: "utf8" }).filter((name) =>
        statSync(join(root, name)).isFile(),
      );

/** Builds `sw.js` with the list of built files in it. */
export function serviceWorker(): Plugin {
  let publicDir = "";
  return {
    name: "learn-ielts-service-worker",
    apply: "build",
    configResolved(config) {
      publicDir = config.publicDir;
    },
    buildStart() {
      this.emitFile({
        type: "chunk",
        id: fileURLToPath(new URL("./worker.ts", import.meta.url)),
        fileName: FILE,
      });
    },
    generateBundle: {
      // After the HTML is in the bundle.
      order: "post",
      handler(_, bundle) {
        const publicFiles = filesUnder(publicDir);
        const files = precacheList(Object.keys(bundle), publicFiles);
        const hash = createHash("sha256").update(JSON.stringify(files));
        const page = bundle["index.html"];
        if (page?.type === "asset") {
          hash.update(page.source);
        }
        for (const name of publicFiles) {
          hash.update(readFileSync(join(publicDir, name)));
        }
        const worker = bundle[FILE];
        if (worker?.type !== "chunk") {
          this.error("The service worker was not built.");
        }
        const shell = {
          cache: `${PREFIX}${hash.digest("hex").slice(0, 16)}`,
          prefix: PREFIX,
          files,
        };
        worker.code = `self.SHELL = ${JSON.stringify(shell)};\n${worker.code}`;
      },
    },
  };
}

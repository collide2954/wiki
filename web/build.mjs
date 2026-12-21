// Builds the editor bundle (D6) into dist/: the script, the Loro module and
// a gzip copy of each, which the server sends to browsers that accept it.
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";
import { build } from "esbuild";

/**
 * One copy of Loro: the build for browsers that loads its module from the
 * address that the page gives. The unit tests use the build for Node.
 */
const webLoro = {
  name: "web-loro",
  setup(b) {
    b.onResolve({ filter: /^loro-crdt$/ }, () => ({
      path: fileURLToPath(import.meta.resolve("loro-crdt/web")),
    }));
  },
};

mkdirSync("dist", { recursive: true });
await build({
  entryPoints: ["src/main.ts"],
  outfile: "dist/editor.js",
  bundle: true,
  format: "esm",
  minify: true,
  target: "es2023",
  plugins: [webLoro],
  legalComments: "external",
});
// D709: the small script of titles as you type, for every page.
await build({
  entryPoints: ["src/titles-main.ts"],
  outfile: "dist/titles.js",
  bundle: true,
  format: "esm",
  minify: true,
  target: "es2023",
});
copyFileSync("node_modules/loro-crdt/web/loro_wasm_bg.wasm", "dist/loro.wasm");
for (const file of ["editor.js", "loro.wasm", "titles.js"]) {
  writeFileSync(`dist/${file}.gz`, gzipSync(readFileSync(`dist/${file}`), { level: 9 }));
}

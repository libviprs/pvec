import { readFile } from "node:fs/promises";
import { WASI } from "node:wasi";

const [file, ...args] = process.argv.slice(2);
const root = process.env.PVEC_ROOT ?? "/work";
const wasi = new WASI({
  version: "preview1",
  args: [file, ...args],
  env: Object.fromEntries(Object.entries(process.env).filter(([k]) => k.startsWith("PVEC_"))),
  preopens: { [root]: root },
});
const { instance } = await WebAssembly.instantiate(await readFile(file), wasi.getImportObject());
process.exitCode = wasi.start(instance);
if (process.env.PVEC_WASM_PAGES) console.error(`wasm_pages=${instance.exports.memory.buffer.byteLength / 65536}`);

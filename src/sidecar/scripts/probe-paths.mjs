// TEMPORARY probe (carrick#5768 L8f step 0). Never merged.
import { mkdtempSync, mkdirSync, writeFileSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createRequire } from "node:module";
import { LAYOUTS, engineLayout, runFiles } from "./test-files.mjs";

process.env.PATHTRACE = "1";
const layout = await engineLayout("carrick-probe-", LAYOUTS["ts7-layer-1"]);
const top = mkdtempSync(join(tmpdir(), "carrick-probe-fx-"));
mkdirSync(join(top, "src"));
writeFileSync(join(top, "tsconfig.json"), JSON.stringify({ compilerOptions: { strict: true, declaration: true, module: "esnext", moduleResolution: "bundler", target: "es2022" }, include: ["src"] }));
writeFileSync(join(top, "src", "a.ts"), "import { b } from './b';\nexport const a = { b };\n");
writeFileSync(join(top, "src", "b.ts"), "export const b = 1;\n");
const show = (label, ts) => {
  const sys = ts.sys;
  console.log(`--- ${label} version=${ts.version}`);
  console.log("tmp (os.tmpdir-based):", top);
  console.log("sys.realpath(top):", sys.realpath(top));
  console.log("sys.resolvePath(top\\src\\a.ts):", sys.resolvePath(join(top, "src", "a.ts")));
  console.log("sys.getCurrentDirectory():", sys.getCurrentDirectory());
  console.log("sys.getDirectories(top):", JSON.stringify(sys.getDirectories(top)));
  const cfg = ts.readConfigFile(join(top, "tsconfig.json"), sys.readFile);
  const parsed = ts.parseJsonConfigFileContent(cfg.config, sys, top);
  console.log("parsed.fileNames:", JSON.stringify(parsed.fileNames));
  console.log("parsed.options.configFilePath:", parsed.options.configFilePath);
  const rootNames = [join(top, "src", "a.ts")]; // as the engine sends it: host form
  const program = ts.createProgram(rootNames, parsed.options);
  console.log("rootNames sent:", JSON.stringify(rootNames));
  console.log("program.getSourceFiles():", JSON.stringify(program.getSourceFiles().map((f) => f.fileName).filter((n) => !/lib\./.test(n))));
  const written = [];
  try { program.emit(undefined, (name) => written.push(name), undefined, true); } catch (e) { console.log("emit threw:", e.message); }
  try { const sf = program.getSourceFiles().find((f) => /a\.ts$/.test(f.fileName)); program.emit(sf, (name) => written.push(name), undefined, true); } catch (e) { console.log("emit(sf) threw:", e.message); }
  console.log("emit writeFile names:", JSON.stringify(written));
};
try {
  const real = createRequire(join(process.cwd(), "package.json"))("typescript");
  show("today (TypeScript 6)", real);
  const layered = createRequire(join(layout.dir, "package.json"))("typescript");
  show("compiler layer", layered);
} catch (e) { console.log("probe threw:", e?.stack ?? e); }
const failed = await runFiles(["dist/test/capture-v2-forms.test.js", "dist/test/capture-v2-value-symbol-anchor.test.js"], { cwd: layout.dir, jobs: 2 });
console.log("failed:", failed);
layout.remove();

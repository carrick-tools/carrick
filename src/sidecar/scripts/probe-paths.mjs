// TEMPORARY probe (carrick#5768 L8f). Never merged.
import { LAYOUTS, engineLayout, runFiles } from "./test-files.mjs";
process.env.PATHTRACE = "1";
const layout = await engineLayout("carrick-probe-", LAYOUTS["ts7-layer-1"]);
const failed = await runFiles(
  ["module-format-package-json-cache", "position-rows-unbuilt-bundled-workspace", "position-rows-unbuilt-workspace"].map((n) => `dist/test/${n}.test.js`),
  { cwd: layout.dir, jobs: 1 }
);
console.log("failed:", failed);
try { layout.remove(); } catch {}

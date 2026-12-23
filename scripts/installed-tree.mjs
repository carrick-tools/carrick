#!/usr/bin/env node
// What an install of a carrick package holds (L9): fails when TypeScript 6 or
// ts-morph is in it, and prints its size and its ten largest packages.
//
//   node scripts/installed-tree.mjs <node_modules> [--no-typescript-7]
//
// The engine ships as one bundle with the compiler layer as its `typescript`,
// so no TypeScript 6 package (`typescript@6`, `ts-morph`, `@ts-morph/*`) may be
// installed with either package. `--no-typescript-7` also refuses TypeScript 7
// (`typescript@7`, `@typescript/typescript-*`): the cloud package's compiler is
// tsrs. Every folder under the install is read, nested and pnpm's store too.
// Node builtins only: it runs beside a bare install.

import fs from "node:fs";
import path from "node:path";

const [root, ...flags] = process.argv.slice(2);
if (!root || !fs.existsSync(root)) {
  process.stderr.write("usage: installed-tree.mjs <node_modules> [--no-typescript-7]\n");
  process.exit(2);
}
const noSeven = flags.includes("--no-typescript-7");

/** Bytes under `dir`, links not followed. */
function bytesUnder(dir) {
  let total = 0;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) total += bytesUnder(full);
    else if (entry.isFile()) total += fs.statSync(full).size;
  }
  return total;
}

/** Every package folder in a `node_modules`, scoped ones and pnpm's store included. */
function packagesIn(modules) {
  const found = [];
  for (const entry of fs.readdirSync(modules, { withFileTypes: true })) {
    const full = path.join(modules, entry.name);
    if (!entry.isDirectory()) continue;
    if (entry.name === ".pnpm") {
      for (const stored of fs.readdirSync(full, { withFileTypes: true })) {
        const inner = path.join(full, stored.name, "node_modules");
        if (stored.isDirectory() && fs.existsSync(inner)) found.push(...packagesIn(inner));
      }
    } else if (entry.name.startsWith("@")) {
      for (const scoped of fs.readdirSync(full, { withFileTypes: true })) {
        if (scoped.isDirectory()) found.push(path.join(full, scoped.name));
      }
    } else if (!entry.name.startsWith(".")) {
      found.push(full);
    }
  }
  return found.flatMap((dir) => {
    const nested = path.join(dir, "node_modules");
    return [dir, ...(fs.existsSync(nested) ? packagesIn(nested) : [])];
  });
}

const refused = [];
const sizes = [];
for (const dir of packagesIn(root)) {
  let manifest;
  try {
    manifest = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
  } catch {
    continue;
  }
  const { name = "", version = "" } = manifest;
  const six = (name === "typescript" && /^6\./.test(version)) || name === "ts-morph" || name.startsWith("@ts-morph/");
  const seven = (name === "typescript" && /^7\./.test(version)) || name.startsWith("@typescript/typescript-");
  if (six || (noSeven && seven)) refused.push(`${name}@${version} at ${path.relative(root, dir)}`);
  // A nested package is counted in its own row, not its parent's.
  const own = bytesUnder(dir) - (fs.existsSync(path.join(dir, "node_modules")) ? bytesUnder(path.join(dir, "node_modules")) : 0);
  sizes.push({ name: `${name}@${version}`, bytes: own });
}

const mb = (bytes) => (bytes / 1e6).toFixed(1);
const total = bytesUnder(root);
process.stdout.write(`installed: ${mb(total)} MB in ${sizes.length} packages\n`);
for (const { name, bytes } of sizes.sort((a, b) => b.bytes - a.bytes).slice(0, 10)) {
  process.stdout.write(`  ${mb(bytes).padStart(7)} MB  ${name}\n`);
}
if (refused.length > 0) {
  process.stderr.write(`installed with the package, and must not be:\n  ${refused.join("\n  ")}\n`);
  process.exit(1);
}
process.stdout.write(noSeven ? "no TypeScript 6 and no TypeScript 7 installed\n" : "no TypeScript 6 installed\n");

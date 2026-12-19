#!/usr/bin/env node
// Copy the built type sidecar into this package, so publishing it is one step.
//
// The sidecar is the reason a scanned repo's types are real types instead of
// `any`, and until now shipping it meant an `npm ci` inside the release
// tarball on every run (action.yml). Here its two dependencies are this
// package's dependencies, so npm installs them once with everything else and
// the copy under `sidecar/` needs no install of its own.
//
// It runs from `prepack`, which means `npm publish` and `npm pack` cannot
// produce a tarball without it: a package that shipped no sidecar would scan
// and index every endpoint with no request or response type, and nothing about
// the result would say so.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { copySidecar } from "./copy-sidecar.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const packageRoot = path.join(here, "..");
const source = path.join(packageRoot, "..", "..", "src", "sidecar");
const target = path.join(packageRoot, "sidecar");
// Nothing installs inside sidecar/, so copySidecar refuses a build that imports
// a package this one does not declare.
const carrying = JSON.parse(fs.readFileSync(path.join(packageRoot, "package.json"), "utf8"));
try {
  copySidecar({
    source,
    target,
    dependencies: carrying.dependencies,
    declaredIn: "npm/carrick/package.json",
  });
} catch (error) {
  process.stderr.write(`${error.message}\n`);
  process.exit(1);
}

// The Claude Code plugin is three manifests naming this CLI's commands. It
// ships here so `--plugin-dir` names a directory an npm install actually has;
// the copy is gitignored and plugin/ stays the source.
const plugin = path.join(packageRoot, "plugin");
fs.rmSync(plugin, { recursive: true, force: true });
fs.mkdirSync(plugin, { recursive: true });
for (const entry of [".claude-plugin", ".lsp.json", "hooks"]) {
  fs.cpSync(path.join(packageRoot, "..", "..", "plugin", entry), path.join(plugin, entry), {
    recursive: true,
  });
}

// The licence travels with the tarball. npm only picks up a LICENSE file that
// sits in the package directory, and this one is the repo's.
fs.copyFileSync(path.join(packageRoot, "..", "..", "LICENSE.md"), path.join(packageRoot, "LICENSE.md"));

process.stdout.write(`bundled the sidecar into ${path.relative(packageRoot, target)}\n`);

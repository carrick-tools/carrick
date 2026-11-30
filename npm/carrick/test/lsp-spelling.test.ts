// Path spelling (carrick#925) and range width (carrick#922) on the lens and the
// definition, the two surfaces that had neither.
//
// The workspace is opened through a symlink and the index states a counterpart
// through the resolved path, which is what a macOS temp dir does to every
// editor session. The root is deliberately NOT resolved here: that is how
// carrick#924 sidestepped the bug.

import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { LspClient } from "./lsp-client.ts";
import { fakeEnv, makeWorkspace } from "./helpers.ts";
import { toCodeLenses } from "../src/lens.ts";
import { definitionsAt } from "../src/definition.ts";
import { toDiagnostics } from "../src/diagnostics.ts";
import type { CheckResult } from "../src/contract.ts";

function workspace(): { link: string; real: string; outside: string } {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "carrick-spelling-"));
  const real = path.join(base, "real");
  const outside = path.join(base, "outside");
  fs.mkdirSync(path.join(real, "svc-b/src"), { recursive: true });
  fs.mkdirSync(path.join(outside, "src"), { recursive: true });
  fs.writeFileSync(path.join(real, "svc-b/src/client.ts"), "x\n    await fetch(url);\n");
  fs.writeFileSync(path.join(outside, "src/other.ts"), "x\n  call();\n");
  const link = path.join(base, "link");
  fs.symlinkSync(real, link);
  // The index states the resolved spelling.
  return { link, real: fs.realpathSync(real), outside: fs.realpathSync(outside) };
}

function payload(real: string, outside: string): CheckResult {
  return {
    schema: "carrick.check/0",
    file: "svc-a/src/routes.ts",
    service: "svc-a",
    items: [
      {
        kind: "route",
        method: "GET",
        path: "/x",
        line: 2,
        col: 1,
        source: "fact",
        verdict: { state: "resolved", result: "method_mismatch" },
        counterparts: [
          { role: "consumer", service: "svc-b", repo: path.join(real, "svc-b"), file: "src/client.ts", line: 2 },
          { role: "consumer", service: "svc-c", repo: outside, file: "src/other.ts", line: 2 },
        ],
      },
    ],
  } as CheckResult;
}

const lineText = (file: string, line: number): string | null => {
  try {
    return fs.readFileSync(file, "utf8").split("\n")[line - 1] ?? null;
  } catch {
    return null;
  }
};

test("carrick#925: a mirrored diagnostic is keyed by the spelling the client opened", () => {
  const { link, real, outside } = workspace();
  const byFile = toDiagnostics(payload(real, outside), link, "svc-a/src/routes.ts", {});
  assert.ok(byFile.has(path.join(link, "svc-b/src/client.ts")), [...byFile.keys()].join(", "));
  assert.ok(!byFile.has(path.join(real, "svc-b/src/client.ts")));
  // Truly outside the workspace: left alone.
  assert.ok(byFile.has(path.join(outside, "src/other.ts")));
});

test("carrick#925: lens and definition paths come back in the client's spelling", () => {
  const { link, real, outside } = workspace();
  const result = payload(real, outside);
  const lens = toCodeLenses(result, { root: link });
  const sites = (lens[0]?.command?.arguments?.[0] as { sites: Array<{ path: string | null }> }).sites;
  assert.equal(sites[0]?.path, path.join(link, "svc-b/src/client.ts"));
  assert.equal(sites[1]?.path, path.join(outside, "src/other.ts"));
  const defs = definitionsAt(result, { line: 1, character: 0 }, { root: link });
  assert.equal(fileURLToPath(defs[0]?.uri ?? ""), path.join(link, "svc-b/src/client.ts"));
  assert.equal(fileURLToPath(defs[1]?.uri ?? ""), path.join(outside, "src/other.ts"));
});

test("carrick#922: the lens spans the row's line text", () => {
  const { link, real, outside } = workspace();
  const file = path.join(link, "svc-b/src/client.ts");
  const result = payload(real, outside);
  // Line 2 of the checked file stands in for the row's line.
  const lens = toCodeLenses(result, { root: link, file, lineText });
  assert.deepEqual(lens[0]?.range, {
    start: { line: 1, character: 4 },
    end: { line: 1, character: "    await fetch(url);".length },
  });
});

test("carrick#925: through the server, a symlinked workspace gets its mirrored rows under the client's spelling", async (t) => {
  // makeWorkspace resolves its root (the carrick#924 sidestep); the client here
  // opens it through a symlink and the fake CLI answers with the resolved path.
  const workspace = makeWorkspace();
  const link = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "carrick-link-")), "ws");
  fs.symlinkSync(workspace.root, link);
  const client = new LspClient({ env: fakeEnv() });
  t.after(() => {
    client.stop();
    workspace.cleanup();
    fs.rmSync(path.dirname(link), { recursive: true, force: true });
  });

  await client.initialize(link);
  const opened = path.join(link, "user-service/src/routes/users.ts");
  client.open(opened);
  await client.waitFor(() => client.publishes.length >= 3, "diagnostics");
  const uris = client.publishes.map((publish) => publish.uri);
  const mirrored = pathToFileURL(path.join(link, "order-service/src/clients/users.ts")).toString();
  assert.ok(uris.includes(mirrored), uris.join(", "));
  assert.ok(!uris.some((uri) => uri.startsWith(pathToFileURL(workspace.root).toString())), uris.join(", "));

  const lensId = client.request("textDocument/codeLens", { textDocument: { uri: pathToFileURL(opened).toString() } });
  await client.waitFor(() => client.responses.has(lensId), "lens");
  const lenses = client.responses.get(lensId) as Array<{
    command: { arguments: Array<{ sites: Array<{ path: string | null }> }> };
  }>;
  const paths = lenses.flatMap((lens) => lens.command.arguments[0]?.sites.map((site) => site.path) ?? []);
  assert.ok(paths.includes(path.join(link, "order-service/src/clients/users.ts")), paths.join(", "));
  assert.ok(!paths.some((p) => p?.startsWith(workspace.root)), paths.join(", "));
});

test("carrick#922: the definition target spans the counterpart's line text", () => {
  const { link, real, outside } = workspace();
  const defs = definitionsAt(payload(real, outside), { line: 1, character: 0 }, { root: link, lineText });
  assert.deepEqual(defs[0]?.range, {
    start: { line: 1, character: 4 },
    end: { line: 1, character: "    await fetch(url);".length },
  });
});

test("carrick#925: a callers lens site comes back in the client's spelling", () => {
  const { link, real } = workspace();
  const result = {
    schema: "carrick.check/0",
    file: "svc-a/src/routes.ts",
    repo: real,
    service: "svc-a",
    items: [],
    uses: {
      functions: [
        {
          name: "readWidget",
          line: 1,
          callers_total: 1,
          callers: [{ service: "svc-b", file: "svc-b/src/client.ts", line: 2, function: "load" }],
        },
      ],
      types: [],
    },
  } as unknown as CheckResult;
  const lens = toCodeLenses(result, { root: link });
  assert.equal(lens.length, 1);
  const sites = (lens[0]?.command?.arguments?.[0] as { sites: Array<{ path: string | null }> }).sites;
  assert.equal(sites[0]?.path, path.join(link, "svc-b/src/client.ts"));
});

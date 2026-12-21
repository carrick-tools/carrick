// Node test reporter for scripts/test-ci.mjs: one JSON line per failed test,
// `{file, name}`, written to the destination the runner names. Suites are left
// out (a suite fails only because a test under it did); a file that fails as a
// whole (crash, timeout) is reported under the file's own name.
export default async function* reporter(source) {
  for await (const event of source) {
    if (event.type !== "test:fail") continue;
    const { file, name, details } = event.data;
    if (details?.type === "suite") continue;
    yield `${JSON.stringify({ file: file ?? "", name })}\n`;
  }
}

// Tool names the hooks compare a payload against.
//
// Claude Code names its tools `Write`, `Edit`, `Read`, `Bash`; Devin, which
// reads the same `.claude/settings*.json`, calls them `write`, `edit`, `read`,
// `exec`. The matchers in `init/settings.ts` select both spellings, and this
// is the one place a hook asks whether a call was a whole-file write, so a
// third host's spelling is one more line here.

/** Whether the payload's `tool_name` is a whole-file write (`Write`, Devin's `write`). */
export function isWriteTool(name: unknown): boolean {
  return name === "Write" || name === "write";
}

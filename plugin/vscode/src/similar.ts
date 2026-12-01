// "Find similar functions" (carrick#5273): what the command shows for the
// server's `carrick/similar` answer. No `vscode` import: the extension and its
// test both read this module.

/**
 * Every string a person reads from this command, in one place. The command
 * title is also written in package.json `contributes.commands`, which cannot
 * read this file; a test keeps the two equal.
 */
export const WORDS = {
  commandTitle: "Carrick: Find Similar Functions",
  pickerPlaceholder: "Filter similar functions",
  alreadyIndexed: "This function is already indexed. Only functions written since the last index are compared.",
  noneFound: "No similar functions found.",
  unsaved: "Save the file first. Carrick reads the file on disk.",
  /** The server does not know the request at all. */
  olderServer: "This command needs a newer carrick package. Run npm install -g carrick.",
  /** The server knows it and has no answer: no index, out of time, or the index is being rebuilt. */
  unavailable: "Carrick cannot look up similar functions right now. Try again later.",
} as const;

/** One candidate as the server sends it (`npm/carrick/src/similar.ts`). */
export type SimilarRow = {
  name: string;
  repo: string;
  file: string;
  line: number;
  signature?: string;
  intent?: string;
  /** Absolute, and on this disk; absent when this machine does not hold the file. */
  path?: string;
};

export type SimilarAnswer = {
  function: { name: string; line: number } | null;
  similar: SimilarRow[];
  reason?: "not_new" | "none" | "unsaved" | "unavailable";
};

/** The one message for an answer with nothing to list, or null when there are rows to show. */
export function messageFor(answer: SimilarAnswer): string | null {
  switch (answer.reason) {
    case "not_new":
      return WORDS.alreadyIndexed;
    case "none":
      return WORDS.noneFound;
    case "unsaved":
      return WORDS.unsaved;
    case "unavailable":
      return WORDS.unavailable;
    default:
      return answer.similar.length === 0 ? WORDS.noneFound : null;
  }
}

export type SimilarItem = { label: string; description: string; detail?: string; row: SimilarRow };

/**
 * The picker's rows: label the name and signature, description the path under
 * the workspace (the repo's folder name first when the file is in another
 * repo or not on this disk), detail the intent sentence. `inWorkspace` returns
 * the workspace-relative path of a file, or null when it is outside it.
 */
export function similarRows(rows: readonly SimilarRow[], inWorkspace: (absolute: string) => string | null): SimilarItem[] {
  return rows.map((row) => {
    const local = row.path ? inWorkspace(row.path) : null;
    const where = local ?? `${row.repo}/${row.file}`;
    return {
      label: `${row.name}${row.signature ?? ""}`,
      description: `${where}:${row.line}`,
      ...(row.intent ? { detail: row.intent } : {}),
      row,
    };
  });
}

// The scene list of the editor screenshot run: one entry per thing a developer
// sees in the editor, as data. It is the description of the editor surface, so
// an entry with `check: "none"` is a gap, listed so a missing row never reads as
// covered. `run.ts` runs every other entry and writes `.shots/index.md`; the
// agent that runs a batch of editor changes reads every shot.
//
// Plain data with erasable syntax only: `run.ts` (Node's type stripping) and the
// extension-host suite (compiled by tsc) both import it.

/** Every protocol Carrick is in scope for. A scene or a gap names exactly one. */
export const PROTOCOLS = ["http", "graphql", "socket", "pubsub", "queue", "rpc"] as const;
export type Protocol = (typeof PROTOCOLS)[number];

/**
 * Where the answer comes from.
 *  - engine: the real compiler engine, held by the daemon, over a fact file built offline.
 *  - fake: the fake CLI answering a checked-in fixture (what `npm run test:editor` uses).
 *  - none: not shot. A gap in the editor surface.
 */
export type Check = "engine" | "fake" | "none";

/** What the host suite does for the scene. */
export type Kind =
  | "break" // edit, save, wait for the Error row, shoot with the hover, undo, save, shoot again
  | "last-check" // click the status bar item: the file's routes, checked or not and why
  | "status-bar" // the status bar item and its tooltip after a file is opened
  | "callers" // the callers lens, then the list its click opens
  | "similar"; // carrick.findSimilar at a position

export type Edit = {
  /** The file the edit is made in, from the workspace root. */
  file: string;
  /** The exact text replaced, which must occur once. */
  from: string;
  to: string;
};

export type Scene = {
  id: string;
  protocol: Protocol;
  /** One plain sentence: what the developer sees. */
  sees: string;
  check: Check;
  kind?: Kind;
  /** The workspace the scene runs in. Scenes with the same workspace share one editor launch. */
  workspace?: "engine" | "stored-mismatch" | "stored-uses" | "stored-similar";
  /** The file the scene opens, from the workspace root. */
  open?: string;
  edit?: Edit;
  /** Files shown beside the opened one, from the workspace root (the edited file is the one in focus). */
  alongside?: string[];
  /** Where the break row is looked for, when it is not in the edited file. */
  rowsIn?: string;
  /** `similar` only: the 0-based line the cursor goes to; `dirty` types into the buffer first, without saving. */
  cursorLine?: number;
  dirty?: boolean;
  /** What the run waits for before it shoots (plain words; the suite polls for it with a timeout). */
  waits: string;
  /** Why a `check: "none"` entry has no run. */
  gap?: string;
};

const ROUTES = "src/bp-routes.ts";

export const SCENES: Scene[] = [
  {
    id: "http-reply-break",
    protocol: "http",
    sees: "A reply that no longer matches what its caller reads shows as an Error on the route, with the cause line, and the hover says which caller reads it.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    open: ROUTES,
    edit: { file: ROUTES, from: "    total,\n  });", to: "    total: String(total),\n  });" },
    waits: "the Error row on the route after a save",
  },
  {
    id: "http-value-rewrite",
    protocol: "http",
    sees: "A reply value rewritten one line above the send (the same break through a variable) shows as an Error on the send, and clears after undo and save.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    open: ROUTES,
    edit: { file: ROUTES, from: "const total = httpTotal(req.params.id);", to: "const total = httpTotal(req.params.id).toString();" },
    waits: "the Error row on the send after a save",
  },
  {
    id: "http-two-files",
    protocol: "http",
    sees: "A helper edit shows its Error on the route in the other file, with the route and its caller open side by side.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    // Opened on the route, which the engine counts; the edit is made in the helper.
    open: ROUTES,
    edit: { file: "src/bp-http-total.ts", from: "): number {\n  return id.length * 2;", to: "): string {\n  return String(id.length * 2);" },
    alongside: [ROUTES, "src/bp-web-client.ts"],
    rowsIn: ROUTES,
    waits: "the Error row on the route after a save of the helper",
  },
  {
    id: "http-request-body",
    protocol: "http",
    sees: "A route that starts requiring a body field its callers do not send shows an Error on the route, naming the field and what the caller sends.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    open: "src/request-schemas.ts",
    edit: {
      file: "src/request-schemas.ts",
      from: "z.object({ a: z.string(), n: z.number().optional() })",
      to: "z.object({ a: z.string(), n: z.number().optional(), m: z.string() })",
    },
    waits: "the Error row on the route after a save",
  },
  {
    id: "http-last-check-narrowed",
    protocol: "http",
    sees: "The last-check list names a route checked on fewer properties, because its reply already differed from its caller's type.",
    check: "engine",
    kind: "last-check",
    workspace: "engine",
    open: "src/narrow-sends.ts",
    waits: "the status bar item to count the file's routes",
  },
  {
    id: "http-last-check-broken",
    protocol: "http",
    sees: "After a breaking save the last-check list marks the broken route with an error mark and lists it first.",
    check: "engine",
    kind: "last-check",
    workspace: "engine",
    open: ROUTES,
    edit: { file: ROUTES, from: "    total,\n  });", to: "    total: String(total),\n  });" },
    waits: "the Error row on the route after a save, then the status bar item",
  },
  {
    id: "http-status-checked",
    protocol: "http",
    sees: "The status bar item counts the routes checked of the routes in the file.",
    check: "engine",
    kind: "status-bar",
    workspace: "engine",
    open: ROUTES,
    waits: "the status bar item to carry a checked count",
  },
  {
    id: "http-status-not-checked",
    protocol: "http",
    sees: "The status bar item for a file with a route the engine did not check shows fewer checked than routes, and the list gives the reason.",
    check: "engine",
    kind: "status-bar",
    workspace: "engine",
    open: "src/narrow-sends.ts",
    waits: "the status bar item to carry a checked count",
  },
  {
    id: "graphql-field-break",
    protocol: "graphql",
    sees: "A resolver field that stops matching the query that reads it shows as an Error on the field.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    open: "src/bp-resolvers.ts",
    edit: { file: "src/bp-resolvers.ts", from: "        id: args.id,", to: "        id: args.id || undefined," },
    waits: "the Error row on the field after a save",
  },
  {
    id: "socket-emit-break",
    protocol: "socket",
    sees: "An emit whose payload no longer matches the listener's type shows as an Error at the emit.",
    check: "engine",
    kind: "break",
    workspace: "engine",
    open: "src/bp-notify.ts",
    edit: { file: "src/bp-notify.ts", from: "    status,\n  });", to: "    status: status.length,\n  });" },
    waits: "the Error row on the emit after a save",
  },
  {
    id: "callers-lens",
    protocol: "http",
    sees: "A lens above a function that code in other services uses says how many callers, and a click lists them.",
    check: "fake",
    kind: "callers",
    workspace: "stored-uses",
    open: "user-service/src/routes/users.ts",
    waits: "the callers lens on its line",
  },
  {
    id: "similar-match",
    protocol: "http",
    sees: "Find Similar Functions on a new function lists the existing functions it may already be.",
    check: "fake",
    kind: "similar",
    workspace: "stored-similar",
    open: "user-service/src/routes/users.ts",
    cursorLine: 13,
    waits: "the picker with its candidates",
  },
  {
    id: "similar-none",
    protocol: "http",
    sees: "Find Similar Functions on a new function with no candidate says none was found.",
    check: "fake",
    kind: "similar",
    workspace: "stored-similar",
    open: "user-service/src/routes/users.ts",
    cursorLine: 33,
    waits: "the message",
  },
  {
    id: "similar-unsaved",
    protocol: "http",
    sees: "Find Similar Functions in a file with unsaved changes says to save first.",
    check: "fake",
    kind: "similar",
    workspace: "stored-similar",
    open: "user-service/src/routes/users.ts",
    cursorLine: 13,
    dirty: true,
    waits: "the message",
  },
  // Gaps: the editor shows nothing for these today, so there is no run. Listed so a missing row never reads as covered.
  {
    id: "pubsub-gap",
    protocol: "pubsub",
    sees: "Nothing: a publish whose payload stops matching its subscriber shows no row in the editor.",
    check: "none",
    waits: "-",
    gap: "The held check arms HTTP, GraphQL resolver and socket emit rows only.",
  },
  {
    id: "queue-gap",
    protocol: "queue",
    sees: "Nothing: a job payload that stops matching its worker shows no row in the editor.",
    check: "none",
    waits: "-",
    gap: "Queue rows are not armed by the held check.",
  },
  {
    id: "rpc-router-gap",
    protocol: "rpc",
    sees: "Nothing: an RPC procedure whose output stops matching its caller shows no row in the editor.",
    check: "none",
    waits: "-",
    gap: "RPC router procedures are not armed by the held check.",
  },
  {
    id: "graphql-query-side-gap",
    protocol: "graphql",
    sees: "Nothing: editing the query a client sends shows no row; only the resolver side is checked.",
    check: "none",
    waits: "-",
    gap: "The held check arms the resolver's return value, not the query document.",
  },
  {
    id: "socket-listener-side-gap",
    protocol: "socket",
    sees: "Nothing: editing a listener's payload type shows no row; only the emit side is checked.",
    check: "none",
    waits: "-",
    gap: "The held check arms the emit's payload, not the listener's parameter type.",
  },
];

// carrick#5745 (L7): the held runtime parses text through the compiler that is already running. `anchor.ts` and
// `narrow.ts` need a syntax tree of a text (a re-anchor, a stated type's keys) and the customer package ships only
// TypeScript 7, whose npm package has no parser that runs in Node. The engine's own process answers one: an API session
// on its language server (`custom/initializeAPISession`), read with the async client. No second process.
//
// The session opens on the first parse and stays. A new engine (the service started again) is a new parser, so a
// session never outlives its process. A compiler that is gone, or an engine that gives no session, answers `null`:
// a refusal with a reason of its own, never a guess.

import path from "node:path";
import { API } from "typescript-native/async";
import type { SourceFile } from "typescript-native/ast";
import type { Engine } from "./engine.ts";

export type { SourceFile };

/** A parse of one text, or null when the compiler cannot answer. */
export interface Parser {
  parse(file: string, text: string): Promise<SourceFile | null>;
}

/** The parser of one engine. */
export class HeldParser implements Parser {
  private session: Promise<API<true> | null> | null = null;

  private readonly engine: Engine;

  constructor(engine: Engine) {
    this.engine = engine;
  }

  private open(): Promise<API<true> | null> {
    this.session ??= (async () => {
      const pipe = (await this.engine.apiPipe?.()) ?? null;
      if (pipe === null) return null;
      try {
        return await API.fromLSPConnection({ pipe });
      } catch {
        return null;
      }
    })();
    const opened = this.session;
    // A session that did not open is tried again by the next parse (the compiler may be starting); one that opened stays.
    void opened.then((api) => {
      if (api === null && this.session === opened) this.session = null;
    });
    return opened;
  }

  async parse(file: string, text: string): Promise<SourceFile | null> {
    const api = await this.open();
    if (api === null) return null;
    try {
      const retained = await api.createSourceFile(path.resolve(file), text, {});
      const sf = retained.sourceFile;
      // The tree is decoded whole: the remote handle is not needed to read it, so it is released now.
      await retained.dispose();
      return sf;
    } catch {
      // The process went away under the session: the next parse tries a new one.
      this.session = null;
      return null;
    }
  }

  /** Does not wait for the compiler: one that hangs would never answer, and the engine's own close, which comes next, ends it. */
  close(): void {
    const opened = this.session;
    this.session = null;
    void opened?.then((api) => api?.close()).catch(() => undefined);
  }
}

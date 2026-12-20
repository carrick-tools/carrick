/**
 * `ts.transform` and the visitors it runs, as TypeScript 6 answers them for
 * what the engine uses: a transformer gets a context, `visitEachChild` and
 * `visitNode` replace or drop nodes, and the result lists what the
 * transformers returned.
 *
 * TypeScript 7 has the visitors but no `transform`, and its `visitEachChild`
 * takes no context. The part of TypeScript 6's context that serves an emit (a
 * lexical environment, hoisting, helpers, substitution, the emit resolver and
 * host) has no meaning where the layer's printer prints, so asking for it
 * throws (`NotAnswered`) instead of answering something else. So does a
 * visitor that hands back a list, and each argument the two visitors take in
 * TypeScript 6 and not in TypeScript 7.
 */

import { NotAnswered, ts } from './syntax.js';

const { visitEachChild, visitNode, visitNodes } = ts;

const refuse = (what: string): never => {
  throw new NotAnswered(`the compiler layer does not answer ${what}`);
};

/** What a visitor may give back: a node, or nothing for a dropped one. TypeScript 6 also takes a list, which TypeScript 7's visitors would put into the tree as it is. */
const single = (visitor: (node: any) => any, what: string) => (node: any) => {
  const visited = visitor(node);
  if (Array.isArray(visited)) refuse(`${what} when its visitor returns a list`);
  return visited;
};

ts.visitEachChild = (node: any, visitor: (node: any) => any, _context?: unknown, nodesVisitor?: unknown, tokenVisitor?: unknown) => {
  if (nodesVisitor !== undefined || tokenVisitor !== undefined) refuse('ts.visitEachChild with a nodes visitor or a token visitor');
  return visitEachChild(node, single(visitor, 'ts.visitEachChild'));
};
// TypeScript 6 checks `test` only in a debug build; the layer's visitors, TypeScript 7's, never take it.
ts.visitNode = (node: any, visitor: (node: any) => any, _test?: (node: any) => boolean, lift?: unknown) => {
  if (lift !== undefined) refuse('ts.visitNode with lift');
  return visitNode(node, single(visitor, 'ts.visitNode'));
};
ts.visitNodes = (nodes: any, visitor: (node: any) => any, test?: unknown, start?: number, count?: number) => {
  if (test !== undefined || start !== undefined || count !== undefined) refuse('ts.visitNodes with a test, a start or a count');
  return visitNodes(nodes, single(visitor, 'ts.visitNodes'));
};

enum State {
  Initialized,
  Completed,
  Disposed,
}

ts.transform = (source: any, transformers: ((context: any) => (node: any) => any)[], compilerOptions?: any) => {
  const nodes: any[] = Array.isArray(source) ? source : [source];
  let state = State.Initialized;
  const diagnostics: any[] = [];
  const live = (what: string) => {
    if (state !== State.Initialized) throw new Error(`Cannot ${what} after the transformation has completed.`);
  };
  const emit = (what: string) => () => refuse(`${what} of a transformation context`);
  const context: any = {
    factory: ts.factory,
    getCompilerOptions: () => compilerOptions ?? {},
    addDiagnostic: (diagnostic: any) => {
      live('add a diagnostic');
      diagnostics.push(diagnostic);
    },
    getEmitResolver: emit('the emit resolver'),
    getEmitHost: emit('the emit host'),
    getEmitHelperFactory: emit('the emit helper factory'),
    startLexicalEnvironment: emit('the lexical environment'),
    suspendLexicalEnvironment: emit('the lexical environment'),
    resumeLexicalEnvironment: emit('the lexical environment'),
    endLexicalEnvironment: emit('the lexical environment'),
    setLexicalEnvironmentFlags: emit('the lexical environment'),
    getLexicalEnvironmentFlags: emit('the lexical environment'),
    hoistVariableDeclaration: emit('hoisting'),
    hoistFunctionDeclaration: emit('hoisting'),
    addInitializationStatement: emit('hoisting'),
    startBlockScope: emit('block scopes'),
    endBlockScope: emit('block scopes'),
    addBlockScopedVariable: emit('block scopes'),
    requestEmitHelper: emit('emit helpers'),
    readEmitHelpers: emit('emit helpers'),
    enableSubstitution: emit('substitution'),
    isSubstitutionEnabled: emit('substitution'),
    enableEmitNotification: emit('emit notification'),
    isEmitNotificationEnabled: emit('emit notification'),
  };
  // The layer's printer does not call these back, so a transformer that sets one is not honoured.
  for (const hook of ['onSubstituteNode', 'onEmitNode']) {
    Object.defineProperty(context, hook, { get: emit(hook), set: emit(hook) });
  }
  const transformations = transformers.map((transformer) => transformer(context));
  const transformed = nodes.map((node) => transformations.reduce((current, transformation) => transformation(current), node));
  state = State.Completed;
  return {
    transformed,
    diagnostics,
    substituteNode: (_hint: number, node: any) => {
      if (state === State.Disposed) throw new Error('Cannot substitute a node after the transformation has been disposed.');
      return node;
    },
    emitNodeWithNotification: (hint: number, node: any, emitCallback: (hint: number, node: any) => void) => {
      if (state === State.Disposed) throw new Error('Cannot emit a node after the transformation has been disposed.');
      if (node) emitCallback(hint, node);
    },
    isEmitNotificationEnabled: () => false,
    dispose: () => void (state = State.Disposed),
  };
};

/**
 * The compiler layer: the `typescript` package, answered by the native
 * compiler the package installed (TypeScript 7 on a customer's machine, tsrs
 * in Carrick's cloud), under an engine whose source does not know it.
 *
 * Nothing imports this by name. A build puts it in place of `typescript`, and
 * of the copy inside `@ts-morph/common` (`lister/ts7-bundle.mjs` for the
 * customer's bundle, `scripts/test-files.mjs` for the tests). The engine as it ships
 * today does not.
 */

import { lacking } from './checker.js';
import './implementations.js';
import './language-service.js';
import './modules.js';
import './printer.js';
import './program.js';
import './transform.js';
import { asked, version } from './session.js';
import { ts } from './syntax.js';

process.on('exit', () => {
  if (asked.starts === 0) return;
  console.error(
    `[sidecar] compiler layer: ${version}, ${asked.starts} start(s), ${asked.requests} request(s), ${asked.refused} refused` +
      (lacking.size > 0 ? `, not answered: ${[...lacking].sort().join(' ')}` : '')
  );
});

export default ts;

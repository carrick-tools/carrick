import mk from '@fixture/mk';
import { shared, options, API } from './config';

const defaults = { timeout: 1 };
const spread = mk.create({ ...defaults, baseURL: import.meta.env.VITE_API_URL });
const spreadImported = mk.create({ ...shared, baseURL: import.meta.env.VITE_API_URL });
const spreadOnly = mk.create({ ...options });
const imported = mk.create(options);
const plain = mk.create({ baseURL: process.env.API_URL });
const importedValue = mk.create({ baseURL: API });
const fallback = mk.create({ baseURL: process.env.API_URL ?? 'http://localhost:3000' });
const conditional = mk.create({ baseURL: process.env.CI ? 'https://a.test' : 'https://b.test' });
const none = mk.create();
const noKey = mk.create({ ...defaults, timeout: 2 });
const noKeyImported = mk.create({ ...shared });
const noKeyOptions = mk.create(shared);
const relative = mk.create({ baseURL: '/' });
const literal = mk.create({ ...defaults, baseURL: 'https://m.test' });

export {
  spread,
  spreadImported,
  spreadOnly,
  imported,
  plain,
  importedValue,
  fallback,
  conditional,
  none,
  noKey,
  noKeyImported,
  noKeyOptions,
  relative,
  literal,
};

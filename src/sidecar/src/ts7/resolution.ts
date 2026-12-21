/**
 * The one rule by which the layer finds the file a module name means: what
 * TypeScript 6's resolver does, over the host it is given.
 *
 * It is written out here, and not asked of the native compiler, for two
 * reasons. TypeScript 7 dropped `node10`, `classic` and `baseUrl`, which
 * projects still use. And the engine resolves over hosts that are not the
 * disk: a checkout it may read nothing outside of, a referenced project's
 * unbuilt output, a Deno cache laid out as `node_modules`. The native resolver
 * reads a host only through its process's one set of file callbacks, and the
 * reads of the program it is building arrive between those of the lookup, with
 * nothing to tell them apart.
 *
 * `test/ts7-layer-modules.test.ts` holds it to TypeScript 6's answers.
 */

import * as path from 'node:path';
import { normalized } from './paths.js';
import { ts } from './syntax.js';

const { posix } = path;

// ---- what a lookup may find, and what it may use

/** The kinds of file a lookup takes (TypeScript 6's `Extensions`). */
const TS = 1, JS = 2, DTS = 4, JSON_FILE = 8;
/** What the resolution kind supports (its `NodeResolutionFeatures`). */
const IMPORTS = 2, SELF_NAME = 4, EXPORTS = 8, PATTERN_TRAILERS = 16, ESM = 32, IMPORTS_ROOT = 64;
const NODE16 = IMPORTS | SELF_NAME | EXPORTS | PATTERN_TRAILERS;
const ALL = NODE16 | IMPORTS_ROOT;

interface PackageInfo {
  dir: string;
  json: any;
  text: string;
}
interface Found {
  path: string;
  ext: string;
  viaTs?: boolean;
  packageId?: any;
  original?: string;
}
/** Undefined: go on looking. `found: undefined`: the name means nothing, and looking ends. */
type Search = { found: Found | undefined } | undefined;
const search = (found: Found | undefined): Search => (found ? { found } : undefined);

interface State {
  options: any;
  host: any;
  packages: Map<string, PackageInfo | undefined> | undefined;
  features: number;
  conditions: readonly string[];
  /** The folder that asks, for the guess of where its sources are. */
  asking: string;
  /** The name is a tsconfig's `extends`. */
  config?: boolean;
  fromPackageField?: boolean;
}

// ---- options a lookup reads, with TypeScript 6's defaults

export const targetOf = (options: any): number => options.target || 12;
export const moduleOf = (options: any): number => {
  if (typeof options.module === 'number') return options.module;
  const target = targetOf(options);
  return target === 99 ? 99 : target >= 9 ? 7 : target >= 7 ? 6 : target >= 2 ? 5 : 1;
};
export const moduleResolutionOf = (options: any): number => {
  if (options.moduleResolution !== undefined) return options.moduleResolution;
  const module = moduleOf(options);
  const { ModuleResolutionKind: R } = ts;
  if (module === 0 || (module >= 2 && module <= 4)) return R.Classic;
  return module === ts.ModuleKind.NodeNext ? R.NodeNext : module >= ts.ModuleKind.Node16 && module < ts.ModuleKind.NodeNext ? R.Node16 : R.Bundler;
};
const isNodeNative = (options: any): boolean => moduleResolutionOf(options) >= 3 && moduleResolutionOf(options) <= 99;
export const readsJson = (options: any): boolean => {
  if (options.resolveJsonModule !== undefined) return options.resolveJsonModule;
  const module = moduleOf(options);
  return module === ts.ModuleKind.Node20 || module === ts.ModuleKind.NodeNext || moduleResolutionOf(options) === ts.ModuleResolutionKind.Bundler;
};
export const readsJs = (options: any): boolean => (options.allowJs === undefined ? !!options.checkJs : options.allowJs);

/** Whether a package's `exports` is read. The older kinds do not know it, whatever the option says. */
export const readsExports = (options: any): boolean => moduleResolutionOf(options) >= 3 && options.resolvePackageJsonExports !== false;

function featuresOf(options: any): number {
  const kind = moduleResolutionOf(options);
  let features = kind === 3 ? NODE16 : kind === 99 || kind === 100 ? ALL : 0;
  const { resolvePackageJsonExports: exports, resolvePackageJsonImports: imports } = options;
  if (exports !== undefined) features = exports ? features | EXPORTS : features & ~EXPORTS;
  if (imports !== undefined) features = imports ? features | IMPORTS : features & ~IMPORTS;
  return features;
}
function conditionsOf(options: any, mode: number | undefined): string[] {
  const kind = moduleResolutionOf(options);
  if (mode === undefined && kind === 2) return [];
  return [
    (mode ?? (kind === 100 ? 99 : 1)) === 99 ? 'import' : 'require',
    ...(options.noDtsResolution ? [] : ['types']),
    ...(kind === 100 ? [] : ['node']),
    ...(options.customConditions ?? []),
  ];
}

// ---- names and paths

const isRelative = (name: string): boolean => /^\.\.?($|[\\/])/.test(name);
const isNamedByPath = (name: string): boolean => isRelative(name) || path.isAbsolute(name);
const isString = (value: unknown): value is string => typeof value === 'string';
const at = (folder: string, name: string): string => normalized(path.isAbsolute(name) ? name : `${folder}/${name}`);
const isWithin = (folder: string, file: string): boolean => file === folder || file.startsWith(folder.endsWith('/') ? folder : `${folder}/`);
const DECLARATIONS = ['.d.ts', '.d.mts', '.d.cts'];
const EXTENSIONS = [...DECLARATIONS, '.mjs', '.mts', '.cjs', '.cts', '.ts', '.js', '.tsx', '.jsx', '.json'];
const extensionOf = (file: string): string | undefined => EXTENSIONS.find((ext) => file.endsWith(ext));
const isDeclaration = (file: string): boolean => /\.d\.([^/]+\.)?[cm]?ts$/.test(file);
/** `@scope/name` as `@types` spells it. */
const mangled = (name: string): string => (name.startsWith('@') && name.includes('/') ? name.replace('/', '__').slice(1) : name);
/** The folder of the package `file` is installed in. */
const installedIn = (file: string): string | undefined => /^.*\/node_modules\/(?:@[^/]+\/)?[^/]+(?=\/)/.exec(file)?.[0];
function* upFrom(folder: string): Generator<string> {
  for (let dir = folder; ; dir = posix.dirname(dir)) {
    yield dir;
    if (dir === posix.dirname(dir) || /^[A-Za-z]:$/.test(dir)) return;
  }
}
function upward<T>(folder: string, ask: (dir: string) => T | undefined): T | undefined {
  for (const dir of upFrom(folder)) {
    const answer = ask(dir);
    if (answer !== undefined) return answer;
  }
  return undefined;
}
const folderExists = (folder: string, host: any): boolean => !host.directoryExists || host.directoryExists(folder);

/** The pattern of `patterns` (each with at most one `*`) that takes `name`, and what its star stands for. */
function matching(patterns: Record<string, unknown>, name: string): { pattern: string; star: string | undefined } | undefined {
  if (Object.hasOwn(patterns, name) && !name.includes('*')) return { pattern: name, star: undefined };
  let best: { pattern: string; star: string; prefix: number } | undefined;
  for (const pattern of Object.keys(patterns)) {
    const [prefix, suffix, more] = pattern.split('*');
    if (suffix === undefined || more !== undefined) continue;
    if (name.length < prefix.length + suffix.length || !name.startsWith(prefix) || !name.endsWith(suffix)) continue;
    if (best && best.prefix >= prefix.length) continue;
    best = { pattern, star: name.slice(prefix.length, name.length - suffix.length), prefix: prefix.length };
  }
  return best;
}

// ---- `package.json`

export function parseJson(text: string): any {
  try {
    return JSON.parse(text);
  } catch {
    const { config } = ts.parseConfigFileTextToJson('package.json', text);
    return config && typeof config === 'object' ? config : {};
  }
}
/** `folder`'s manifest, read once for each `packages`. */
export function packageIn(folder: string, host: any, packages: Map<string, PackageInfo | undefined> | undefined): PackageInfo | undefined {
  const dir = folder.replace(/(.)\/$/, '$1');
  if (process.env.PATHTRACE) console.error(`PATHTRACE packageIn dir=${dir} has=${packages?.has(dir)} keys=${packages ? [...packages.keys()].slice(0, 4).join(',') : 'none'}`);
  if (packages?.has(dir)) return packages.get(dir);
  const file = posix.join(dir, 'package.json');
  const text = folderExists(dir, host) && host.fileExists(file) ? host.readFile(file) ?? '' : undefined;
  const info = text === undefined ? undefined : { dir, json: parseJson(text), text };
  packages?.set(dir, info);
  return info;
}
const field = (info: PackageInfo, name: string): string | undefined =>
  isString(info.json[name]) && info.json[name] !== '' ? posix.normalize(`${info.dir}/${info.json[name]}`) : undefined;

/** Whether `range` (`>=4.2 <5 || ^6`: a `typesVersions` key, a `types@` condition) takes `version`. Undefined: it is no range. */
export function takesVersion(range: string, version: string): boolean | undefined {
  const own = version.split(/[-+]/)[0].split('.').map(Number);
  const against = (other: number[]) => own.map((n, i) => n - other[i]).find((difference) => difference !== 0) ?? 0;
  const past = (given: number[], place: number) => given.map((n, i) => (i < place ? n : i === place ? n + 1 : 0));
  const holds = (operator: string, text: string): boolean | undefined => {
    const written = /^(\d+|[xX*])(?:\.(\d+|[xX*])(?:\.(\d+|[xX*])(?:[-+].*)?)?)?$/.exec(text)?.slice(1);
    if (!written) return undefined;
    const given = written.map((n) => (/^\d/.test(n ?? '') ? Number(n) : 0));
    const open = written.findIndex((n) => !/^\d/.test(n ?? ''));
    if (open === 0) return operator !== '<' && operator !== '>';
    const low = against(given);
    // `4.7` stands for every 4.7.x, so its upper side is where 4.8 begins.
    const high = open < 0 ? undefined : against(past(given, open - 1));
    switch (operator) {
      case '<': return low < 0;
      case '>=': return low >= 0;
      case '<=': return high === undefined ? low <= 0 : high < 0;
      case '>': return high === undefined ? low > 0 : high >= 0;
      case '~': return low >= 0 && against(past(given, open === 1 ? 0 : 1)) < 0;
      case '^': return low >= 0 && against(past(given, given[0] > 0 || open === 1 ? 0 : given[1] > 0 || open === 2 ? 1 : 2)) < 0;
      default: return high === undefined ? low === 0 : low >= 0 && high < 0;
    }
  };
  const answers = range.trim().split('||').filter(Boolean).map((all) => {
    const hyphen = /^\s*(\S+)\s+-\s+(\S+)\s*$/.exec(all);
    const terms = hyphen ? [['>=', hyphen[1]], ['<=', hyphen[2]]] : all.trim().split(/\s+/).map((term) => /^(<=|>=|[<>=~^]?)(.*)$/.exec(term)!.slice(1));
    const each = terms.map(([operator, text]) => holds(operator, text));
    return each.includes(undefined) ? undefined : each.every(Boolean);
  });
  return answers.includes(undefined) ? undefined : answers.length === 0 || answers.includes(true);
}
/** The `paths` a package gives this version of TypeScript. */
function versionedPaths(info: PackageInfo | undefined): Record<string, string[]> | undefined {
  const versions = info?.json.typesVersions;
  if (!versions || typeof versions !== 'object') return undefined;
  const key = Object.keys(versions).find((range) => takesVersion(range, ts.version));
  const paths = key === undefined ? undefined : versions[key];
  return paths && typeof paths === 'object' ? paths : undefined;
}

function packageIdOf(info: PackageInfo, file: string, state: State): any {
  const { name, version, peerDependencies } = info.json;
  if (!isString(name) || !isString(version)) return undefined;
  const peers = peerDependencies && typeof peerDependencies === 'object' ? Object.keys(peerDependencies) : [];
  const beside = peers.length > 0 ? normalized(state.host.realpath?.(info.dir) ?? info.dir).replace(/(node_modules)(?!.*node_modules).*$/, '$1') : '';
  const found = peers.flatMap((peer) => {
    const other = packageIn(`${beside}/${peer}`, state.host, state.packages);
    return other ? [`+${peer}@${other.json.version}`] : [];
  });
  return { name, subModuleName: file.slice(info.dir.length + 1), version, peerDependencies: found.join('') || undefined };
}
const inPackage = (info: PackageInfo | undefined, found: Found | undefined, state: State): Found | undefined =>
  found && { ...found, packageId: info && packageIdOf(info, found.path, state) };

// ---- files

function fileAt(file: string, state: State): string | undefined {
  const { moduleSuffixes } = state.options;
  if (!moduleSuffixes?.length) return state.host.fileExists(file) ? file : undefined;
  const ext = extensionOf(file) ?? '';
  const stem = ext ? file.slice(0, -ext.length) : file;
  return moduleSuffixes.map((suffix: string) => stem + suffix + ext).find((each: string) => state.host.fileExists(each));
}
/** `stem` with each extension a name written with `written` may mean, in order. */
function withExtension(stem: string, kinds: number, written: string, state: State): Found | undefined {
  if (!folderExists(posix.dirname(stem), state.host)) return undefined;
  const tries = (kind: number, ...extensions: string[]) => (kinds & kind ? extensions : []);
  const order = (() => {
    switch (written) {
      case '.mjs': case '.mts': case '.d.mts':
        return [...tries(TS, '.mts'), ...tries(DTS, '.d.mts'), ...tries(JS, '.mjs')];
      case '.cjs': case '.cts': case '.d.cts':
        return [...tries(TS, '.cts'), ...tries(DTS, '.d.cts'), ...tries(JS, '.cjs')];
      case '.json':
        return [...tries(DTS, '.d.json.ts'), ...tries(JSON_FILE, '.json')];
      case '.tsx': case '.jsx':
        return [...tries(TS, '.tsx', '.ts'), ...tries(DTS, '.d.ts'), ...tries(JS, '.jsx', '.js')];
      case '.ts': case '.d.ts': case '.js': case '':
        return [...tries(TS, '.ts', '.tsx'), ...tries(DTS, '.d.ts'), ...tries(JS, '.js', '.jsx'), ...(state.config ? ['.json'] : [])];
      default:
        return isDeclaration(stem + written) ? [] : tries(DTS, `.d${written}.ts`);
    }
  })();
  const ext = order.find((each) => fileAt(stem + each, state));
  if (ext === undefined) return undefined;
  const isTs = /^\.(d\.)?[cm]?tsx?$/.test(ext);
  return { path: fileAt(stem + ext, state)!, ext, viaTs: !state.fromPackageField && isTs && /tsx?$/.test(written) };
}
/** The file a name that already has an extension means. */
function replacing(file: string, kinds: number, state: State): Found | undefined {
  const name = posix.basename(file);
  if (!name.includes('.')) return undefined;
  const written = extensionOf(file) ?? file.slice(file.lastIndexOf('.'));
  return withExtension(file.slice(0, -written.length), kinds, written, state);
}
const asFile = (file: string, kinds: number, state: State): Found | undefined =>
  replacing(file, kinds, state) ?? (state.features & ESM ? undefined : withExtension(file, kinds, '', state));

/** The file a `package.json` names, taken as it is written where its extension says what it is. */
function namedFile(file: string, kinds: number, written: string | undefined, state: State): Found | undefined {
  const declaration = DECLARATIONS.find((ext) => file.endsWith(ext));
  const source = declaration ? undefined : /\.([cm]ts|tsx?)$/.exec(file)?.[0];
  if ((kinds & TS && (source || declaration)) || (kinds & DTS && declaration)) {
    const ext = (declaration ?? source)!;
    const found = fileAt(file, state);
    return found === undefined ? undefined : { path: file, ext, viaTs: written === undefined ? undefined : !written.endsWith(ext) };
  }
  if (state.config && kinds === JSON_FILE && file.endsWith('.json')) return fileAt(file, state) ? { path: file, ext: '.json' } : undefined;
  return replacing(file, kinds, state);
}

/** What `name` means under `patterns`, each name's places tried by `load`. */
function throughPaths(
  name: string, kinds: number, base: string, patterns: Record<string, string[]>, state: State,
  load: (kinds: number, file: string, state: State) => Found | undefined
): Search {
  const match = matching(patterns, name);
  if (!match) return undefined;
  for (const place of patterns[match.pattern] ?? []) {
    const file = at(base, match.star ? place.replace('*', () => match.star!) : place);
    const ext = extensionOf(place);
    const exact = ext !== undefined ? fileAt(file, state) : undefined;
    const found = exact !== undefined ? { path: exact, ext: ext! } : load(kinds, file, state);
    if (found) return { found };
  }
  return { found: undefined };
}

/** A folder's entry: what its `package.json` names, or its index. */
function entryOf(folder: string, kinds: number, info: PackageInfo | undefined, state: State): Found | undefined {
  const dir = folder.replace(/(.)\/$/, '$1');
  const own = info?.dir === dir ? info : undefined;
  const named = own && (state.config ? field(own, 'tsconfig') : (kinds & DTS ? field(own, 'typings') ?? field(own, 'types') : undefined) ?? (kinds & (TS | JS | DTS) ? field(own, 'main') : undefined));
  const load = (wanted: number, file: string, within: State): Found | undefined =>
    namedFile(file, wanted, undefined, within) ??
    byPath(file, wanted === DTS ? TS | DTS : wanted, { ...within, fromPackageField: true, features: info?.json.type === 'module' ? within.features : within.features & ~ESM }, false);
  const index = posix.join(dir, state.config ? 'tsconfig' : 'index');
  const paths = versionedPaths(info);
  if (paths && (!named || isWithin(dir, named))) {
    const through = throughPaths(posix.relative(dir, named ?? index), kinds, dir, paths, state, load);
    if (through) return through.found;
  }
  return (named ? load(kinds, named, state) : undefined) ?? (state.features & ESM ? undefined : asFile(index, kinds, state));
}
/** The file or folder at `file`. */
function byPath(file: string, kinds: number, state: State, readsPackage = true): Found | undefined {
  if (!file.endsWith('/')) {
    const found = asFile(file, kinds, state);
    if (found) {
      const installed = readsPackage ? installedIn(found.path) : undefined;
      return inPackage(installed === undefined ? undefined : packageIn(installed, state.host, state.packages), found, state);
    }
  }
  if (state.features & ESM || !folderExists(file, state.host)) return undefined;
  const info = readsPackage ? packageIn(file, state.host, state.packages) : undefined;
  return inPackage(info, entryOf(file, kinds, info, state), state);
}

// ---- `exports` and `imports`

const scopeOf = (folder: string, state: State): PackageInfo | undefined => upward(folder, (dir) => packageIn(dir, state.host, state.packages));

/** The source of an output a package's own `exports` names before it is built. */
function sourceOfOutput(file: string, kinds: number, info: PackageInfo, state: State): Found | undefined {
  const { outDir, declarationDir, rootDir, configFilePath, configFile } = state.options;
  if (state.config || !(declarationDir || outDir) || file.includes('/node_modules/')) return undefined;
  if (configFile && !isWithin(info.dir, configFile.fileName)) return undefined;
  const folders = rootDir || configFilePath ? [rootDir ?? posix.dirname(configFilePath)] : [...upFrom(commonFolder([state.asking, info.dir]))].reverse();
  for (const folder of folders) {
    const base = configFile ? state.host.getCurrentDirectory?.() ?? '' : folder;
    for (const output of new Set([declarationDir, outDir].filter(Boolean).map((dir: string) => at(base, dir)))) {
      const ext = ['.mjs', '.cjs', '.js', '.json', '.d.mts', '.d.cts', '.d.ts'].find((each) => file.endsWith(each));
      if (!isWithin(output, file) || ext === undefined) continue;
      const stem = posix.join(folder, file.slice(output.length + 1, -ext.length));
      const inputs = /m[jt]s$/.test(ext) ? ['.mts', '.mjs'] : /c[jt]s$/.test(ext) ? ['.cts', '.cjs'] : ['.tsx', '.ts', '.jsx', '.js'];
      for (const input of inputs) {
        if (kinds & (/tsx?$|ts$/.test(input) ? TS : JS) && state.host.fileExists(stem + input)) return inPackage(info, namedFile(stem + input, kinds, undefined, state), state);
      }
    }
  }
  return undefined;
}
export function commonFolder(folders: readonly string[]): string {
  const split = folders.map((folder) => folder.split('/'));
  const length = split[0].findIndex((part, i) => split.some((parts) => parts[i] !== part));
  return (length < 0 ? split[0] : split[0].slice(0, length)).join('/') || '/';
}

/** What one target of `exports` or `imports` names. One that names nothing is passed over, like a condition that does not hold. */
function target(value: any, star: string, isPattern: boolean, kinds: number, info: PackageInfo, isImport: boolean, state: State): Found | undefined {
  const first = (values: unknown[]) => values.reduce<Found | undefined>((found, each) => found ?? target(each, star, isPattern, kinds, info, isImport, state), undefined);
  if (Array.isArray(value)) return first(value);
  if (value && typeof value === 'object') {
    const holds = (condition: string) =>
      condition === 'default' ||
      state.conditions.includes(condition) ||
      (condition.startsWith('types@') && state.conditions.includes('types') && takesVersion(condition.slice(6), ts.version));
    return first(Object.keys(value).filter(holds).map((condition) => value[condition]));
  }
  if (!isString(value) || (!isPattern && star.length > 0 && !value.endsWith('/'))) return undefined;
  const put = (text: string) => (isPattern ? text.replace(/\*/g, () => star) : text + star);
  if (!value.startsWith('./')) return isImport && !value.startsWith('../') && !path.isAbsolute(value) ? lookUp(put(value), info.dir, kinds, state)?.found : undefined;
  const leaves = (text: string) => text.split('/').some((part) => part === '..' || part === '.' || part === 'node_modules');
  if (leaves(value.slice(2)) || leaves(star)) return undefined;
  const file = put(posix.join(info.dir, value));
  return sourceOfOutput(file, kinds, info, state) ?? inPackage(info, namedFile(file, kinds, value, state), state);
}
function inTable(table: any, name: string, kinds: number, info: PackageInfo, isImport: boolean, state: State): Found | undefined {
  if (!name.endsWith('/') && !name.includes('*') && Object.hasOwn(table, name)) return target(table[name], '', false, kinds, info, isImport, state);
  // The longest text before the star first, then the longest key.
  const head = (key: string) => (key.includes('*') ? key.indexOf('*') + 1 : key.length);
  const keys = Object.keys(table).filter((key) => key.split('*').length === 2 || key.endsWith('/'));
  for (const key of keys.sort((a, b) => head(b) - head(a) || Number(b.includes('*')) - Number(a.includes('*')) || b.length - a.length)) {
    const [before, after] = key.split('*');
    if (after === undefined ? !name.startsWith(key) : !name.startsWith(before) || !name.endsWith(after) || (after !== '' && !(state.features & PATTERN_TRAILERS))) continue;
    return target(table[key], after === undefined ? name.slice(key.length) : name.slice(before.length, name.length - after.length), after !== undefined, kinds, info, isImport, state);
  }
  return undefined;
}
function inExports(info: PackageInfo, inside: string, kinds: number, state: State): Found | undefined {
  const { exports } = info.json;
  const keys = typeof exports === 'object' && !Array.isArray(exports) ? Object.keys(exports) : undefined;
  if (inside === '.') return target(keys?.some((key) => key.startsWith('.')) ? exports['.'] : exports, '', false, kinds, info, false, state);
  return keys?.every((key) => key.startsWith('.')) ? inTable(exports, inside, kinds, info, false, state) : undefined;
}

// ---- installed packages

function installed(name: string, kinds: number, modules: string, state: State): Search {
  if (!folderExists(modules, state.host)) return undefined;
  const [first, second] = name.split('/');
  const pkg = first.startsWith('@') && second !== undefined ? `${first}/${second}` : first;
  const rest = name.slice(pkg.length + 1);
  const file = at(modules, name);
  const root = packageIn(`${modules}/${pkg}`, state.host, state.packages);
  const usesExports = !!(state.features & EXPORTS) && root !== undefined && Object.hasOwn(root.json, 'exports');
  if (rest !== '' && !usesExports) {
    const inner = packageIn(file, state.host, state.packages);
    if (inner) {
      const asWritten = asFile(file, kinds, state);
      return search(asWritten ?? inPackage(inner, entryOf(file, kinds, inner, state), state));
    }
  }
  if (root?.json.exports && state.features & EXPORTS) return search(inExports(root, rest === '' ? '.' : `./${rest}`, kinds, state));
  const load = (wanted: number, candidate: string, within: State): Found | undefined => {
    const found =
      (rest !== '' || !(within.features & ESM) ? asFile(candidate, wanted, within) : undefined) ??
      entryOf(candidate, wanted, root, within) ??
      (rest === '' && root && root.json.exports == null && within.features & ESM ? asFile(`${candidate}/index.js`, wanted, within) : undefined);
    return inPackage(root, found, within);
  };
  const paths = rest === '' ? undefined : versionedPaths(root);
  const through = paths && throughPaths(rest, kinds, `${modules}/${pkg}`, paths, state, load);
  return through ? search(through.found) : search(load(kinds, file, state));
}
function inNodeModules(name: string, kinds: number, folder: string, state: State, typesOnly = false): Search {
  // A declaration far away is taken before JavaScript nearby.
  for (const wanted of [kinds & (TS | DTS), typesOnly ? 0 : kinds & ~(TS | DTS)]) {
    if (!wanted) continue;
    const found = upward(folder, (dir) => {
      if (posix.basename(dir) === 'node_modules') return undefined;
      const modules = posix.join(dir, 'node_modules');
      return (typesOnly ? undefined : installed(name, wanted, modules, state)) ?? (wanted & DTS ? installed(mangled(name), DTS, `${modules}/@types`, state) : undefined);
    });
    if (found) return found;
  }
  return undefined;
}
const inTypeRoot = (root: string, name: string): string =>
  path.isAbsolute(name) ? name : posix.join(root, /\/node_modules\/@types\/?$/.test(root) ? mangled(name) : name);
function fromTypeRoots(name: string, state: State): Search {
  for (const root of state.options.typeRoots ?? []) {
    const place = inTypeRoot(root, name);
    const file = asFile(place, DTS, state);
    const info = packageIn(file ? installedIn(file.path) ?? place : place, state.host, state.packages);
    const found = inPackage(info, file ?? (folderExists(place, state.host) ? entryOf(place, DTS, info, state) : undefined), state);
    if (found) return { found };
  }
  return undefined;
}

// ---- a name, from a folder

/** Where a project's `paths` are relative to. */
export const pathsBase = (options: any, host?: any): string => options.baseUrl ?? options.pathsBasePath ?? host?.getCurrentDirectory?.() ?? process.cwd();

/** What the project's own options say `name` means. */
function bySettings(name: string, kinds: number, folder: string, state: State, load: (kinds: number, file: string, state: State) => Found | undefined): Search {
  const { baseUrl, paths, rootDirs } = state.options;
  if (paths && !isRelative(name)) {
    const through = throughPaths(name, kinds, pathsBase(state.options, state.host), paths, state, load);
    if (through) return search(through.found);
  }
  if (!isNamedByPath(name)) return baseUrl ? search(load(kinds, at(baseUrl, name), state)) : undefined;
  if (!rootDirs) return undefined;
  const file = at(folder, name);
  const holding = rootDirs.filter((dir: string) => isWithin(posix.normalize(dir), file)).sort((a: string, b: string) => b.length - a.length)[0];
  if (holding === undefined) return undefined;
  const inside = posix.relative(holding, file);
  return search([holding, ...rootDirs.filter((dir: string) => dir !== holding)].reduce((found, dir) => found ?? load(kinds, at(dir, inside), state), undefined as Found | undefined));
}
const load = (kinds: number, file: string, state: State): Found | undefined => byPath(file, kinds, state);

function tryLookUp(name: string, folder: string, kinds: number, state: State): (Search & { external?: boolean }) | undefined {
  const set = bySettings(name, kinds, folder, state, load);
  if (set) return { ...set, external: !!set.found?.path.includes('/node_modules/') };
  if (isNamedByPath(name)) {
    const file = at(folder, name);
    const found = byPath(/(^|\/)\.\.?$/.test(name) && !file.endsWith('/') ? `${file}/` : file, kinds, state);
    return found && { found, external: `${folder}/${name}`.split('/').includes('node_modules') };
  }
  if (state.features & IMPORTS && name.startsWith('#')) {
    const info = name === '#' || (name.startsWith('#/') && !(state.features & IMPORTS_ROOT)) ? undefined : scopeOf(folder, state);
    const found = info?.json.imports ? inTable(info.json.imports, name, kinds, info, true, state) : undefined;
    if (found) return { found, external: false };
  }
  if (state.features & SELF_NAME) {
    const info = scopeOf(folder, state);
    const own = info?.json.exports && isString(info.json.name) && isWithin(info.json.name, name) ? `.${name.slice(info.json.name.length)}` : undefined;
    if (own !== undefined) {
      const parts = readsJs(state.options) && !folder.includes('/node_modules/') ? [kinds] : [kinds & (TS | DTS), kinds & ~(TS | DTS)];
      const found = parts.reduce<Found | undefined>((found, part) => found ?? inExports(info!, own, part, state), undefined);
      if (found) return { found, external: false };
    }
  }
  if (name.includes(':')) return undefined;
  const found = inNodeModules(name, kinds, folder, state) ?? (kinds & DTS ? fromTypeRoots(name, state) : undefined);
  return found && { ...found, external: true };
}
function lookUp(name: string, folder: string, kinds: number, state: State): { found: Found; external: boolean } | undefined {
  // node10 takes a declaration anywhere before JavaScript; the later kinds do so for installed packages only.
  const parts = moduleResolutionOf(state.options) === 2 ? [kinds & (TS | DTS), kinds & ~(TS | DTS)] : [kinds];
  let answer: ReturnType<typeof tryLookUp>;
  for (const part of parts) if (!answer && part) answer = tryLookUp(name, folder, part, state);
  return answer?.found && { found: real(answer.found, !!answer.external && !isNamedByPath(name), state), external: !!answer.external };
}
/** A package's file under its real path. */
function real(found: Found, isPackage: boolean, state: State): Found {
  if (!isPackage || state.options.preserveSymlinks || found.original || !state.host.realpath) return found;
  const path = normalized(state.host.realpath(found.path));
  const same = ts.sys.useCaseSensitiveFileNames ? path === found.path : path.toLowerCase() === found.path.toLowerCase();
  return same ? found : { ...found, path, original: found.path };
}

/** `classic`: the folders above, and only then `@types`. */
function classic(name: string, folder: string, state: State): { found: Found; external: boolean } | undefined {
  for (const kinds of [TS | DTS, JS | (state.options.resolveJsonModule ? JSON_FILE : 0)]) {
    const plain = (wanted: number, file: string, within: State) => asFile(file, wanted, within);
    const answer =
      bySettings(name, kinds, folder, state, plain) ??
      (isNamedByPath(name)
        ? search(asFile(at(folder, name), kinds, state))
        : upward(folder, (dir) => search(asFile(at(dir, name), kinds, state))) ??
          (kinds & DTS ? inNodeModules(name, DTS, folder, state, true) ?? fromTypeRoots(name, state) : undefined));
    if (!answer?.found) continue;
    const external = answer.found.path.includes('/node_modules/');
    return { found: real(answer.found, external && !isNamedByPath(name), state), external };
  }
  return undefined;
}

// ---- what the engine calls

export interface ResolutionCache {
  packages: Map<string, PackageInfo | undefined>;
  answers: Map<string, any>;
}
const optionKeys = new WeakMap<object, number>();
let nextKey = 1;
const keyOf = (options: object): number => {
  if (!optionKeys.has(options)) optionKeys.set(options, nextKey++);
  return optionKeys.get(options)!;
};

function resolve(name: string, from: string, options: any, host: any, packages: ResolutionCache['packages'] | undefined, mode: number | undefined): any {
  const folder = posix.dirname(from);
  const kind = moduleResolutionOf(options);
  const kinds = (options.noDtsResolution ? TS | JS : TS | JS | DTS) | (readsJson(options) ? JSON_FILE : 0);
  const state: State = { options, host, packages: packages ?? new Map(), asking: folder, features: 0, conditions: [] };
  if (kind === 1) return classic(name, folder, state);
  // node10 under a stated mode (`resolution-mode`) reads a package as the later kinds do.
  state.features = kind === 2 ? (mode ? ALL : 0) : kind === 100 ? featuresOf(options) : (kind === 3 ? NODE16 : ALL) | (mode === 99 ? ESM : 0);
  state.conditions = conditionsOf(options, kind === 100 || kind === 2 ? mode : mode === 99 ? 99 : 1);
  return lookUp(name, folder, kinds, state);
}

ts.resolveModuleName = (name: string, containing: string, given: any, host: any, cache?: ResolutionCache, redirected?: any, mode?: number) => {
  const from = normalized(containing);
  const options = redirected ? redirected.commandLine.options : given;
  const key = cache && `${redirected ? keyOf(options) : ''}\0${posix.dirname(from)}\0${mode ?? ''}\0${name}`;
  if (key && cache.answers.has(key)) return cache.answers.get(key);
  const answer = resolve(name, from, options, host, cache?.packages, mode);
  const result = {
    resolvedModule: answer && {
      resolvedFileName: answer.found.path,
      originalPath: answer.found.original,
      extension: answer.found.ext,
      isExternalLibraryImport: answer.external,
      packageId: answer.found.packageId,
      resolvedUsingTsExtension: !!answer.found.viaTs,
    },
    failedLookupLocations: [],
  };
  if (key) cache.answers.set(key, result);
  return result;
};

/** The file a tsconfig's `extends` names in a package. */
export function configNamed(name: string, folder: string, host: any): string | undefined {
  const options = { moduleResolution: 99 };
  return lookUp(name, folder, JSON_FILE, { options, host, packages: undefined, features: ALL, conditions: conditionsOf(options, 1), asking: folder, config: true })?.found.path;
}

ts.createModuleResolutionCache = (_folder: string, _canonical: unknown, _options?: unknown, packages: ResolutionCache['packages'] = new Map()): any => ({
  packages,
  answers: new Map(),
  getPackageJsonInfoCache: () => packages,
});
ts.getEmitModuleResolutionKind = moduleResolutionOf;

const typeRootsOf = (options: any, host: any): string[] =>
  options.typeRoots ?? [...upFrom(options.configFilePath ? posix.dirname(normalized(options.configFilePath)) : normalized(host.getCurrentDirectory?.() ?? process.cwd()))].map((dir) => posix.join(dir, 'node_modules/@types'));

ts.resolveTypeReferenceDirective = (name: string, containing: string | undefined, given: any, host: any, redirected?: any, cache?: ResolutionCache, mode?: number) => {
  const options = redirected ? redirected.commandLine.options : given;
  const from = containing === undefined ? undefined : normalized(containing);
  const folder = from === undefined ? undefined : posix.dirname(from);
  const features = (mode === undefined ? featuresOf(options) : featuresOf(options) | ALL) | (mode === 99 && isNodeNative(options) ? ESM : 0);
  const state: State = { options, host, packages: cache?.packages, features, conditions: features & EXPORTS ? conditionsOf(options, mode) : [], asking: folder ?? '' };
  let primary = true;
  let found: Found | undefined;
  for (const root of typeRootsOf(options, host)) {
    const place = inTypeRoot(root, name);
    if (found || !folderExists(root, host)) continue;
    found = options.typeRoots && asFile(place, DTS, state);
    const info = packageIn((found && installedIn(found.path)) ?? place, host, state.packages);
    found = inPackage(info, found ?? (folderExists(place, host) ? entryOf(place, DTS, info, state) : undefined), state);
  }
  if (!found && folder !== undefined && !(options.typeRoots && from!.endsWith('__inferred type names__.ts'))) {
    primary = false;
    found = isNamedByPath(name) ? byPath(at(folder, name), DTS, state) : inNodeModules(name, DTS, folder, state)?.found;
  }
  const under = found && real(found, true, state);
  return {
    resolvedTypeReferenceDirective: under && {
      primary,
      resolvedFileName: under.path,
      originalPath: under.original,
      packageId: under.packageId,
      isExternalLibraryImport: found!.path.includes('/node_modules/'),
    },
    failedLookupLocations: [],
  };
};

// ---- the module format of a file, and the mode of an import in it

ts.getImpliedNodeFormatForFile = (given: string, packages: ResolutionCache['packages'] | undefined, host: any, options: any): number | undefined => {
  const file = normalized(given);
  const { ESNext, CommonJS } = ts.ModuleKind;
  if (/\.m[jt]s$/.test(file)) return ESNext;
  if (/\.c[jt]s$/.test(file)) return CommonJS;
  if (!/\.[jt]sx?$/.test(file) || !(isNodeNative(options) || file.includes('/node_modules/'))) return undefined;
  const info = upward(posix.dirname(file), (dir) => packageIn(dir, host, packages));
  return info?.json.type === 'module' ? ESNext : CommonJS;
};

/** An import whose mode the compiler has already said (`program.ts`). */
export const statedMode = new WeakMap<object, number | undefined>();

const overrideOf = (attributes: any): number | undefined => {
  // TypeScript 7 calls them `attributes`.
  const written = attributes?.elements ?? attributes?.attributes;
  const only = written?.length === 1 ? written[0] : undefined;
  if (only?.name?.text !== 'resolution-mode') return undefined;
  return only.value.text === 'import' ? ts.ModuleKind.ESNext : only.value.text === 'require' ? ts.ModuleKind.CommonJS : undefined;
};
/** Whether an import's syntax, or its file's format, says which of a package's entries it takes. */
const modeMatters = (options: any): boolean =>
  isNodeNative(options) || ((featuresOf(options) & (EXPORTS | IMPORTS)) !== 0 && moduleResolutionOf(options) >= 3);
const isNodeModule = (module: number): boolean => module >= ts.ModuleKind.Node16 && module <= ts.ModuleKind.NodeNext;
/** The format that holds for a file whose imports do not say one. */
const formatOf = (file: any, options: any): number | undefined =>
  isNodeModule(moduleOf(options)) || /\.[cm][jt]s$/.test(file.fileName) ? file.impliedNodeFormat : undefined;
export const defaultModeOf = (file: any, options: any): number | undefined => (modeMatters(options) ? formatOf(file, options) : undefined);
ts.getModeForUsageLocation = (file: any, usage: any, options: any): number | undefined => {
  if (statedMode.has(usage)) return statedMode.get(usage);
  const { ESNext, CommonJS, Preserve, ES2015 } = ts.ModuleKind;
  let parent = usage.parent;
  const typeOnly = ts.isExportDeclaration(parent) ? parent.isTypeOnly : parent.importClause?.isTypeOnly || parent.importClause?.phaseModifier === ts.SyntaxKind.TypeKeyword;
  const stated =
    (typeOnly || ts.isJSDocImportTag(parent) ? overrideOf(parent.attributes) : undefined) ??
    (parent.parent && ts.isImportTypeNode(parent.parent) ? overrideOf(parent.parent.attributes) : undefined);
  if (stated !== undefined) return stated;
  if (!modeMatters(options)) return undefined;
  while (ts.isParenthesizedExpression(parent)) parent = parent.parent;
  if (ts.isImportEqualsDeclaration(parent.parent) || (ts.isCallExpression(parent) && ts.isIdentifier(parent.expression) && parent.expression.text === 'require')) return CommonJS;
  const module = moduleOf(options);
  if (ts.isCallExpression(parent) && parent.expression.kind === ts.SyntaxKind.ImportKeyword) {
    const transformed = isNodeModule(module) || module === Preserve ? false : (formatOf(file, options) ?? module) < ES2015;
    return transformed ? CommonJS : ESNext;
  }
  const stands = formatOf(file, options) ?? module;
  return stands === CommonJS ? CommonJS : (stands >= ES2015 && stands <= ESNext) || stands === Preserve ? ESNext : undefined;
};

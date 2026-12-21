/**
 * tsconfig files: what one says, after what it extends, and the files it
 * takes. The options' own words are the compiler's to read; the rest is
 * TypeScript 6's rule written out over the host it is given, because
 * TypeScript 7 reads a config and everything it extends from the disk, and
 * the engine bounds what a config may read (`capture/checkout.ts`).
 *
 * `test/ts7-layer-modules.test.ts` holds it to TypeScript 6's answers.
 */

import * as fs from 'node:fs';
import * as path from 'node:path';
import { configNamed, readsJs, readsJson } from './resolution.js';
import { normalized } from './paths.js';
import { compiler } from './session.js';
import { NotAnswered, ts } from './syntax.js';

const { posix } = path;
const isString = (value: unknown): value is string => typeof value === 'string';
const absolute = (folder: string, name: string): string => normalized(path.isAbsolute(name) ? name : `${folder}/${name}`);
const join = (folder: string, name: string): string => (path.isAbsolute(name) ? normalized(name) : folder === '' ? name : `${normalized(folder)}/${name}`);

// ---- the files a pattern takes

const PACKAGE_FOLDERS = '(?!(?:node_modules|bower_components|jspm_packages)(?:/|$))';
const ANY_FOLDERS = `(?:/${PACKAGE_FOLDERS}[^/.][^/]*)*?`;
const WILDCARDS = {
  files: { one: '(?:[^./]|(?:\\.(?!min\\.js$))?)*', many: ANY_FOLDERS },
  directories: { one: '[^/]*', many: ANY_FOLDERS },
  exclude: { one: '[^/]*', many: '(?:/.+?)?' },
};
type Usage = keyof typeof WILDCARDS;
/** A last part with no wildcard and no extension names a folder, and everything under it. */
const namesFolder = (last: string): boolean => !/[.*?]/.test(last);

/** `spec` as the source of a regular expression over absolute paths. Undefined: it takes nothing. */
function expression(spec: string, base: string, usage: Usage): string | undefined {
  const { one, many } = WILDCARDS[usage];
  const literal = (text: string) => text.replace(/[^\w\s/]/g, (c) => (c === '*' ? one : c === '?' ? '[^/]' : `\\${c}`));
  const parts = absolute(base, spec).split('/');
  const last = parts[parts.length - 1];
  if (usage !== 'exclude' && last === '**') return undefined;
  if (namesFolder(last)) parts.push('**', '*');
  let written = '';
  let open = 0;
  parts.forEach((part, i) => {
    if (part === '**') return void (written += many);
    if (usage === 'directories') {
      written += '(?:';
      open += 1;
    }
    if (i > 0) written += '/';
    if (usage === 'exclude') return void (written += literal(part));
    // A wildcard that starts a name does not take a hidden file.
    const start = part.startsWith('*') ? `(?:[^./]${one})?` : part.startsWith('?') ? '[^./]' : '';
    const whole = start + literal(start ? part.slice(1) : part);
    written += (whole === part ? '' : PACKAGE_FOLDERS) + whole;
  });
  return written + ')?'.repeat(open);
}
const expressions = (specs: readonly string[] | undefined, base: string, usage: Usage): string[] | undefined =>
  specs?.length ? specs.flatMap((spec) => (spec && expression(spec, base, usage)) || []) : undefined;
function oneOf(specs: readonly string[] | undefined, base: string, usage: Usage): string | undefined {
  const each = expressions(specs, base, usage);
  return each?.length ? `^(?:${each.map((one) => `(?:${one})`).join('|')})${usage === 'exclude' ? '(?:$|/)' : '$'}` : undefined;
}
const test = (source: string, caseSensitive: boolean) => new RegExp(source, caseSensitive ? '' : 'i');
const isUnder = (folder: string, file: string, caseSensitive: boolean): boolean => {
  const [a, b] = caseSensitive ? [folder, file] : [folder.toLowerCase(), file.toLowerCase()];
  return a === b || b.startsWith(a.endsWith('/') ? a : `${a}/`);
};

/** The folders to read: `folder`, and what the patterns name outside it. */
function foldersOf(folder: string, includes: readonly string[] | undefined, caseSensitive: boolean): string[] {
  const named = (includes ?? []).map((include) => {
    const full = path.isAbsolute(include) ? include : absolute(folder, include);
    const wildcard = full.search(/[*?]/);
    if (wildcard >= 0) return full.slice(0, full.lastIndexOf('/', wildcard));
    return posix.basename(full).includes('.') ? posix.dirname(full) : full;
  });
  const key = (name: string) => (caseSensitive ? name : name.toUpperCase());
  const folders = [folder];
  for (const each of named.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0))) {
    if (folders.every((known) => !isUnder(known, absolute(folder, each), caseSensitive))) folders.push(each);
  }
  return folders;
}

ts.getFileMatcherPatterns = (folder: string, excludes: string[] | undefined, includes: string[] | undefined, caseSensitive: boolean, current: string) => {
  const base = absolute(current, folder);
  return {
    includeFilePatterns: expressions(includes, base, 'files')?.map((pattern) => `^${pattern}$`),
    includeFilePattern: oneOf(includes, base, 'files'),
    includeDirectoryPattern: oneOf(includes, base, 'directories'),
    excludePattern: oneOf(excludes, base, 'exclude'),
    basePaths: foldersOf(posix.normalize(folder), includes, caseSensitive),
  };
};
interface Entries {
  files: readonly string[];
  directories: readonly string[];
}
ts.matchFiles = (
  folder: string, extensions: readonly string[] | undefined, excludes: string[] | undefined, includes: string[] | undefined,
  caseSensitive: boolean, current: string, depth: number | undefined, entriesOf: (folder: string) => Entries, realpath: (p: string) => string
): string[] => {
  const patterns = ts.getFileMatcherPatterns(folder, excludes, includes, caseSensitive, current);
  const compiled = (source: string | undefined) => (source === undefined ? undefined : test(source, caseSensitive));
  const files: RegExp[] | undefined = patterns.includeFilePatterns?.map(compiled);
  const folders = compiled(patterns.includeDirectoryPattern);
  const excluded = compiled(patterns.excludePattern);
  // In the order of the patterns that take them.
  const taken: string[][] = files ? files.map(() => []) : [[]];
  const seen = new Set<string>();
  const visit = (named: string, full: string, left: number | undefined): void => {
    const real = normalized(realpath(full));
    const key = caseSensitive ? real : real.toLowerCase();
    if (seen.has(key)) return;
    seen.add(key);
    const entries = entriesOf(named);
    for (const name of [...entries.files].sort()) {
      const file = join(full, name);
      if ((extensions && !extensions.some((ext) => name.endsWith(ext))) || excluded?.test(file)) continue;
      const by = files ? files.findIndex((pattern) => pattern.test(file)) : 0;
      if (by >= 0) taken[by].push(join(named, name));
    }
    if (left === 1) return;
    for (const name of [...entries.directories].sort()) {
      const inner = join(full, name);
      if ((!folders || folders.test(inner)) && !excluded?.test(inner)) visit(join(named, name), inner, left && left - 1);
    }
  };
  for (const base of patterns.basePaths) visit(base, absolute(current, base), depth);
  return taken.flat();
};

function diskEntries(folder: string): Entries {
  const files: string[] = [];
  const directories: string[] = [];
  try {
    for (const entry of fs.readdirSync(folder || '.', { withFileTypes: true })) {
      const kind = entry.isSymbolicLink() ? fs.statSync(join(folder, entry.name), { throwIfNoEntry: false }) : entry;
      if (kind?.isFile()) files.push(entry.name);
      else if (kind?.isDirectory()) directories.push(entry.name);
    }
  } catch {
    return { files: [], directories: [] };
  }
  return { files, directories };
}
ts.sys.readDirectory = (folder: string, extensions?: string[], excludes?: string[], includes?: string[], depth?: number) =>
  ts.matchFiles(folder, extensions, excludes, includes, ts.sys.useCaseSensitiveFileNames, process.cwd(), depth, diskEntries, ts.sys.realpath);

// ---- which of two files of one name a project takes

const GROUPS = [['.ts', '.tsx', '.d.ts', '.js', '.jsx'], ['.cts', '.d.cts', '.cjs'], ['.mts', '.d.mts', '.mjs']];
const groupsOf = (options: any): string[][] => [
  ...GROUPS.map((group) => (readsJs(options) ? group : group.filter((ext) => !/js/.test(ext)))),
  ...(readsJson(options) ? [['.json']] : []),
];
const EXTENSIONS = ['.d.ts', '.d.mts', '.d.cts', '.mjs', '.mts', '.cjs', '.cts', '.ts', '.js', '.tsx', '.jsx', '.json'];
const stemOf = (file: string): string => file.slice(0, file.length - (EXTENSIONS.find((ext) => file.endsWith(ext))?.length ?? 0));
const ends = (file: string, ext: string): boolean => file.endsWith(ext) && (ext !== '.ts' || !file.endsWith('.d.ts'));

function filesOf(files: readonly string[] | undefined, include: readonly string[] | undefined, exclude: readonly string[] | undefined, folder: string, options: any, host: any): string[] {
  const key = (file: string) => (host.useCaseSensitiveFileNames ? file : file.toLowerCase());
  const named = new Map((files ?? []).map((file) => [key(absolute(folder, file)), absolute(folder, file)]));
  const found = new Map<string, string>();
  const json = new Map<string, string>();
  const groups = groupsOf(options);
  const jsonPatterns = expressions(include?.filter((spec) => spec.endsWith('.json')), folder, 'files')?.map((pattern) => test(`^${pattern}$`, host.useCaseSensitiveFileNames));
  for (const file of include?.length ? host.readDirectory(folder, groups.flat(), exclude, include, undefined) : []) {
    if (file.endsWith('.json')) {
      // A pattern takes JSON only when it says so.
      if (jsonPatterns?.some((pattern) => pattern.test(file)) && !named.has(key(file))) json.set(key(file), file);
      continue;
    }
    const group = groups.find((each) => each.some((ext) => file.endsWith(ext))) ?? [];
    const own = group.findIndex((ext) => ends(file, ext));
    const stem = stemOf(file);
    const behind = group.slice(0, Math.max(own, 0)).some((ext) => {
      const better = key(stem + ext);
      // A declaration beside a JavaScript file does not stand in for it.
      return (named.has(better) || found.has(better)) && !(ext === '.d.ts' && /\.jsx?$/.test(file));
    });
    if (behind) continue;
    for (const ext of group.slice(own + 1)) found.delete(key(stem + ext));
    if (!named.has(key(file)) && !found.has(key(file))) found.set(key(file), file);
  }
  return [...named.values(), ...found.values(), ...json.values()];
}

// ---- what a config says

const failure = (code: number, messageText: string) => ({ file: undefined, start: undefined, length: undefined, category: ts.DiagnosticCategory.Error, code, messageText });

/** Stands for the folder of the config that was asked for, which an extended one does not know. */
const ASKED_FOR = '/__carrick_config_dir';
const TEMPLATE = /^\$\{configDir\}/i;
const throughTexts = (value: any, change: (text: string) => string): any => {
  if (isString(value)) return change(value);
  if (Array.isArray(value)) return value.map((each) => throughTexts(each, change));
  return value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([name, each]) => [name, throughTexts(each, change)])) : value;
};

/** TypeScript 7 numbers these its own way; the engine reads them by TypeScript 6's. */
const RENUMBERED: Record<string, Record<string, number>> = {
  newLine: { crlf: 0, lf: 1 },
  moduleDetection: { legacy: 1, auto: 2, force: 3 },
};

/** `compilerOptions` as they are written, in the compiler's values. */
function optionsIn(json: any, folder: string, file: string | undefined, errors: any[]): any {
  const options: any = file && posix.basename(file) === 'jsconfig.json' ? { allowJs: true, maxNodeModuleJsDepth: 2, allowSyntheticDefaultImports: true, skipLibCheck: true, noEmit: true } : {};
  const given = json.compilerOptions;
  if (!given || typeof given !== 'object') return options;
  const compilerOptions = throughTexts(given, (text) => text.replace(TEMPLATE, `${ASKED_FOR}/`));
  const read = compiler().parseJsonConfigFileContent({ compilerOptions, files: [] }, { configDirectory: folder }) as any;
  // `files` is empty for the question's sake.
  errors.push(...(read.errors ?? []).filter((error: any) => error.code !== 18002).map((error: any) => failure(error.code, error.text)));
  for (const [name, value] of Object.entries<any>(compilerOptions)) {
    // A null takes back what the extended config set.
    if (value === null) options[name] = undefined;
    const number = isString(value) ? RENUMBERED[name]?.[value.toLowerCase()] : undefined;
    if (number !== undefined) read.options[name] = number;
  }
  for (const [name, value] of Object.entries(read.options)) if (value !== undefined && name !== 'configFilePath') options[name] = value;
  // The compiler keeps a plugin's name alone.
  if (Array.isArray(given.plugins)) options.plugins = given.plugins;
  return options;
}

interface Config {
  raw: any;
  options?: any;
}
type Extended = Map<string, { extendedConfig: Config | undefined; errors: any[] }>;

/** A config and what it extends. */
function configOf(json: any, host: any, folder: string, file: string | undefined, within: readonly string[], errors: any[], known: Extended | undefined): Config {
  const own = absolute(folder, file ?? '');
  if (within.includes(own)) {
    errors.push(failure(18000, `Circularity detected while resolving configuration: ${[...within, own].join(' -> ')}`));
    return { raw: json };
  }
  const options = optionsIn(json, folder, file, errors);
  if (options.paths) options.pathsBasePath = folder;
  if (json.extends !== undefined && ![json.extends].flat().every(isString)) errors.push(failure(5024, "Compiler option 'extends' requires a value of type string or Array."));
  const extended = [json.extends].flat().filter(isString).flatMap((name) => extendedPath(name, posix.dirname(own.endsWith('.json') ? own : `${own}/.`), host, errors) ?? []);
  if (extended.length === 0) return { raw: json, options };
  const under: any = {};
  const specs: any = {};
  for (const from of extended) {
    const config = extendedConfig(from, host, [...within, own], errors, known);
    if (!config?.options) continue;
    const between = posix.relative(folder, posix.dirname(from));
    for (const name of ['include', 'exclude', 'files']) {
      if (json[name] || !config.raw[name]) continue;
      specs[name] = [config.raw[name]].flat().map((spec: any) => (!isString(spec) || TEMPLATE.test(spec) ? spec : join(between, spec)));
    }
    Object.assign(under, config.options);
  }
  Object.assign(json, specs);
  return { raw: json, options: Object.assign(under, options) };
}
function extendedPath(name: string, folder: string, host: any, errors: any[]): string | undefined {
  let found: string | undefined;
  if (path.isAbsolute(name) || /^\.\.?\//.test(name)) {
    const file = absolute(folder, name);
    if (file.endsWith('.json') || host.fileExists(file)) return file;
    found = [`${file}.json`].find((each) => host.fileExists(each));
  } else {
    found = configNamed(name, folder, host);
  }
  if (!found) errors.push(name === '' ? failure(18051, "Compiler option 'extends' cannot be given an empty string.") : failure(6053, `File '${name}' not found.`));
  return found;
}
function extendedConfig(file: string, host: any, within: readonly string[], errors: any[], known: Extended | undefined): Config | undefined {
  const key = host.useCaseSensitiveFileNames ? file : file.toLowerCase();
  let read = known?.get(key);
  if (!read) {
    const { config, error } = ts.readConfigFile(file, (each: string) => host.readFile(each));
    read = { errors: error ? [error] : [], extendedConfig: undefined };
    if (!error) read.extendedConfig = configOf(config ?? {}, host, posix.dirname(file), posix.basename(file), within, errors, known);
    known?.set(key, read);
  }
  errors.push(...read.errors);
  return read.extendedConfig;
}

const RECURSES_PAST = (spec: string): boolean => {
  const wildcard = spec.startsWith('**/') ? 0 : spec.indexOf('/**/');
  return wildcard >= 0 && (spec.endsWith('/..') ? spec.length : spec.lastIndexOf('/../')) > wildcard;
};
function usable(specs: any[] | undefined, isInclude: boolean, folder: string, errors: any[]): string[] | undefined {
  return specs?.filter(isString).filter((spec) => {
    const wrong =
      isInclude && /(?:^|\/)\*\*\/?$/.test(spec)
        ? failure(5010, `File specification cannot end in a recursive directory wildcard ('**'): '${spec}'.`)
        : RECURSES_PAST(spec)
          ? failure(5065, `File specification cannot contain a parent directory ('..') that appears after a recursive directory wildcard ('**'): '${spec}'.`)
          : undefined;
    if (wrong) errors.push(wrong);
    return !wrong;
  }).map((spec) => inFolder(spec, folder));
}
const inFolder = (spec: string, folder: string): string => (TEMPLATE.test(spec) ? absolute(folder, spec.replace(TEMPLATE, './')) : spec);

/** The folders whose new files a project would take: 1 for a whole tree, 0 for the folder alone. */
function watched(include: readonly string[] | undefined, exclude: readonly string[] | undefined, folder: string, caseSensitive: boolean): Record<string, number> {
  const excluded = oneOf(exclude, folder, 'exclude');
  const found: Record<string, number> = {};
  for (const spec of (include ?? []).map((each) => posix.normalize(join(folder, each)))) {
    if (excluded && test(excluded, caseSensitive).test(spec)) continue;
    const above = /^[^*?]*(?=\/[^/]*[*?])/.exec(spec)?.[0];
    const wildcard = spec.search(/[*?]/);
    const dir = above ?? (namesFolder(posix.basename(spec)) ? spec.replace(/\/$/, '') : undefined);
    if (dir === undefined) continue;
    const key = Object.keys(found).find((known) => (caseSensitive ? known === dir : known.toLowerCase() === dir.toLowerCase())) ?? dir;
    found[key] = Math.max(found[key] ?? 0, above === undefined || wildcard < spec.lastIndexOf('/') ? 1 : 0);
  }
  const trees = Object.keys(found).filter((dir) => found[dir] === 1);
  return Object.fromEntries(Object.entries(found).filter(([dir]) => !trees.some((tree) => tree !== dir && isUnder(tree, dir, caseSensitive))));
}

function contentOf(json: any, host: any, folder: string, existing: any, file: string | undefined, known: Extended | undefined, errors: any[]): any {
  const config = configOf(json, host, folder, file, [], errors, known);
  const { raw } = config;
  const real = throughTexts({ ...existing, ...config.options }, (text) => (text.startsWith(ASKED_FOR) ? absolute(folder, `./${text.slice(ASKED_FOR.length)}`) : text));
  const options = { ...real, configFilePath: file };
  const list = (name: string): any[] | undefined => (Array.isArray(raw[name]) ? raw[name] : undefined);
  for (const [name, element] of Object.entries({ files: 'string', include: 'string', exclude: 'string', references: 'object' })) {
    if (raw[name] === undefined || raw[name] === null) continue;
    const wrong = !Array.isArray(raw[name]) ? 'Array' : raw[name].every((each: unknown) => typeof each === element) ? undefined : element;
    if (wrong) errors.push(failure(5024, `Compiler option '${name}' requires a value of type ${wrong}.`));
  }
  const base = file ? posix.dirname(absolute(folder, file)) : folder;
  const files = list('files')?.filter(isString).map((spec) => inFolder(spec, base));
  const says = (name: string) => raw[name] !== undefined && raw[name] !== null;
  const included = list('include') ?? (list('files') ? undefined : ['**/*']);
  const excluded = says('exclude') ? list('exclude') : [options.outDir, options.declarationDir].filter(Boolean);
  const include = usable(included, true, base, errors);
  const exclude = usable(excluded, false, base, errors);
  if (files?.length === 0 && !list('references')?.length && !('extends' in raw)) errors.push(failure(18002, `The 'files' list in config file '${file ?? 'tsconfig.json'}' is empty.`));
  const fileNames = filesOf(files, include, exclude, base, options, host);
  if (fileNames.length === 0 && !('files' in raw) && !('references' in raw)) {
    errors.push(
      failure(18003, `No inputs were found in config file '${file ?? 'tsconfig.json'}'. Specified 'include' paths were '${JSON.stringify(included ?? [])}' and 'exclude' paths were '${JSON.stringify(excluded ?? [])}'.`)
    );
  }
  const references = list('references')?.filter((reference) => isString(reference?.path));
  return {
    options,
    fileNames,
    projectReferences: references?.length
      ? references.map((reference) => ({ path: absolute(base, reference.path), originalPath: reference.path, prepend: reference.prepend, circular: reference.circular }))
      : undefined,
    raw,
    errors,
    wildcardDirectories: watched(include, exclude, base, host.useCaseSensitiveFileNames),
    compileOnSave: !!raw.compileOnSave,
  };
}

// ---- what the engine calls

ts.parseConfigFileTextToJson = (file: string, text: string) => {
  const read = compiler().parseConfigFileTextToJson(file, text) as any;
  return { config: read.config ?? read, error: read.error };
};
ts.readConfigFile = (file: string, read: (file: string) => string | undefined) => {
  const text = read(file);
  return text === undefined ? { config: {}, error: failure(5083, `Cannot read file '${file}'.`) } : ts.parseConfigFileTextToJson(file, text);
};
ts.parseJsonConfigFileContent = (json: any, host: any, folder: string, existing?: any, file?: string, within?: readonly string[], extra?: readonly unknown[], known?: Extended) => {
  if (within?.length || extra?.length) throw new NotAnswered('the compiler layer does not answer ts.parseJsonConfigFileContent with a resolution stack or extra extensions');
  return contentOf(json ?? {}, host, normalized(folder), existing, file && normalized(file), known, []);
};
ts.getParsedCommandLineOfConfigFile = (file: string, existing: any, host: any, known?: Extended) => {
  const text = host.readFile(file);
  if (!isString(text)) return void host.onUnRecoverableConfigFileDiagnostic(failure(5083, `Cannot read file '${file}'.`));
  const folder = normalized(host.getCurrentDirectory?.() ?? process.cwd());
  const full = absolute(folder, file);
  const { config, error } = ts.parseConfigFileTextToJson(file, text);
  const parsed = contentOf(config ?? {}, host, posix.dirname(full), existing, full, known, []);
  const source = { kind: ts.SyntaxKind.SourceFile, fileName: file, text, path: host.useCaseSensitiveFileNames ? full : full.toLowerCase(), parseDiagnostics: error ? [error] : [] };
  Object.defineProperty(parsed.options, 'configFile', { enumerable: false, writable: false, value: source });
  return parsed;
};
ts.resolveProjectReferencePath = (reference: { path: string }) =>
  reference.path.endsWith('.json') ? reference.path : join(reference.path, 'tsconfig.json');

// ---- the files a project writes

const changed = (file: string, ext: string): string => stemOf(file) + ext;
ts.getOutputFileNames = (config: any, input: string, ignoreCase: boolean): string[] => {
  const { options } = config;
  if (process.env.PATHTRACE) console.error(`PATHTRACE getOutputFileNames input=${input} cfg=${options.configFilePath} outDir=${options.outDir} rootDir=${options.rootDir} declDir=${options.declarationDir} first=${config.fileNames[0]}`);
  const file = normalized(input);
  if (options.outFile) throw new NotAnswered('the compiler layer does not answer ts.getOutputFileNames for a project that writes one file');
  const key = (name: string) => (ignoreCase ? name.toLowerCase() : name);
  if (!config.fileNames.some((name: string) => key(normalized(name)) === key(file))) throw new Error(`Expected fileName to be present in command line: ${file}`);
  if (/\.d\.([^/]+\.)?[cm]?ts$/.test(file)) return [];
  const home = posix.dirname(options.configFilePath);
  const sources = options.rootDir ? absolute(home, options.rootDir) : home;
  const inside = isUnder(sources, file, !ignoreCase) ? file.slice(sources.length + 1) : posix.relative(sources, file);
  const placed = (folder: string | undefined) => (folder ? normalized(`${folder}/${inside}`) : file);
  const isJson = file.endsWith('.json');
  const js = changed(
    placed(options.outDir),
    isJson ? '.json' : options.jsx === ts.JsxEmit.Preserve && /\.[jt]sx$/.test(file) ? '.jsx' : /\.m[jt]s$/.test(file) ? '.mjs' : /\.c[jt]s$/.test(file) ? '.cjs' : '.js'
  );
  const names: string[] = options.emitDeclarationOnly || (isJson && key(js) === key(file)) ? [] : [js];
  if (isJson) return names;
  if (names.length > 0 && options.sourceMap) names.push(`${js}.map`);
  if (options.declaration || options.composite) {
    const declaration = changed(placed(options.declarationDir || options.outDir), /\.m[jt]s$/.test(file) ? '.d.mts' : /\.c[jt]s$/.test(file) ? '.d.cts' : '.d.ts');
    names.push(declaration, ...(options.declarationMap ? [`${declaration}.map`] : []));
  }
  return names;
};

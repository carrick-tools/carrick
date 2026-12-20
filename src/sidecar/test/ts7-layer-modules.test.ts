/**
 * What the compiler layer (`src/ts7`) does with module names, tsconfig files
 * and a program's host, beside TypeScript 6 on the same files.
 *
 * In the layer's own runs `typescript` is the layer, so the comparisons say
 * something only in the runs where it is TypeScript 6. The project tests
 * (ts-morph) are the other way round: there they run on the layer.
 */

import { after, describe, it } from 'node:test';
import * as assert from 'node:assert';
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { setFlagsFromString } from 'node:v8';
import { runInNewContext } from 'node:vm';
import six from 'typescript';
import { Project, SyntaxKind, type Identifier, ts as morph } from 'ts-morph';
import { takesVersion } from '../src/ts7/resolution.js';
import ours from '../src/ts7/index.js';
import { asked as counts } from '../src/ts7/session.js';

type Compiler = typeof six;
const layer = ours as unknown as Compiler;
const both: Compiler[] = [six, layer];

const homes: string[] = [];
after(() => {
  for (const home of homes) fs.rmSync(home, { recursive: true, force: true });
});
/** A folder of `files`; a value that starts with `->` is a link. Nested, so a pattern that climbs stays in it. */
function tree(files: Record<string, unknown>): string {
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'ts7-modules-')));
  homes.push(home);
  const root = path.join(home, 'root');
  for (const [name, content] of Object.entries(files)) {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    if (typeof content === 'string' && content.startsWith('->')) fs.symlinkSync(content.slice(2), file);
    else fs.writeFileSync(file, typeof content === 'string' ? content : JSON.stringify(content));
  }
  return root;
}
/** Without what is undefined, and with members in one order. */
const plain = (value: unknown): unknown =>
  Array.isArray(value)
    ? value.map(plain)
    : value && typeof value === 'object'
      ? Object.fromEntries(Object.entries(value).filter(([, each]) => each !== undefined).sort(([a], [b]) => (a < b ? -1 : 1)).map(([name, each]) => [name, plain(each)]))
      : value;

const PACKAGES: Record<string, unknown> = {
  'package.json': { name: 'app', version: '1.0.0', type: 'module', exports: { '.': './src/main.ts', './*': './src/*.ts' }, imports: { '#own/*': './src/*.ts', '#dep': 'plain', '#cond': { import: './src/main.ts', require: './src/common.cts' } } },
  'src/main.ts': '', 'src/common.cts': '', 'src/view.tsx': '', 'src/old.js': '', 'src/data.json': '{}', 'src/style.css': '', 'src/style.d.css.ts': '',
  'src/both.ts': '', 'src/both.js': '', 'src/both.native.ts': '', 'src/dir/index.ts': '', 'src/typed.js': '', 'src/typed.d.ts': '', 'src/esm.mts': '',
  'gen/made.ts': '', 'types/custom/index.d.ts': '', 'types/flat.d.ts': '',
  'node_modules/plain/package.json': { name: 'plain', version: '1.2.3', main: './lib/index.js', types: './lib/index.d.ts', peerDependencies: { mapped: '*', absent: '*' } },
  'node_modules/plain/lib/index.js': '', 'node_modules/plain/lib/index.d.ts': '', 'node_modules/plain/lib/deep.d.ts': '', 'node_modules/plain/lib/only.js': '',
  'node_modules/mapped/package.json': {
    name: 'mapped', version: '2.0.0', main: './old.js',
    exports: {
      '.': { import: './index.mjs', require: './index.cjs' }, './typed': { types: './typed.d.ts', default: './typed.js' }, './sub/*': './sub/*.js', './sub/private': null,
      './node': { node: './node.js', default: './web.js' }, './first': ['./nope.js', './index.mjs'], './custom': { source: './source.ts', default: './index.mjs' }, './old': { 'types@>=99': './nope.d.ts', 'types@>=4.2': './typed.d.ts' },
    },
  },
  'node_modules/mapped/index.mjs': '', 'node_modules/mapped/index.d.mts': '', 'node_modules/mapped/index.cjs': '', 'node_modules/mapped/index.d.cts': '', 'node_modules/mapped/old.js': '', 'node_modules/mapped/old.d.ts': '',
  'node_modules/mapped/typed.js': '', 'node_modules/mapped/typed.d.ts': '', 'node_modules/mapped/sub/a.js': '', 'node_modules/mapped/sub/a.d.ts': '', 'node_modules/mapped/sub/private.js': '',
  'node_modules/mapped/node.js': '', 'node_modules/mapped/node.d.ts': '', 'node_modules/mapped/web.js': '', 'node_modules/mapped/source.ts': '',
  'node_modules/versioned/package.json': { name: 'versioned', version: '3.0.0', main: 'index.js', types: 'index.d.ts', typesVersions: { '<4': { '*': ['old/*'] }, '>=4.2': { '*': ['new/*'] } } },
  'node_modules/versioned/index.js': '', 'node_modules/versioned/index.d.ts': '', 'node_modules/versioned/new/index.d.ts': '', 'node_modules/versioned/new/part.d.ts': '', 'node_modules/versioned/old/index.d.ts': '',
  'node_modules/untyped/package.json': { name: 'untyped', version: '1.0.0', main: 'index.js' }, 'node_modules/untyped/index.js': '',
  'node_modules/@types/untyped/package.json': { name: '@types/untyped', version: '1.0.0' }, 'node_modules/@types/untyped/index.d.ts': '',
  'node_modules/@types/scoped__thing/package.json': { name: '@types/scoped__thing', version: '1.0.0' }, 'node_modules/@types/scoped__thing/index.d.ts': '',
  'node_modules/bare/index.d.ts': '', 'node_modules/linked': '->../packages/linked',
  'packages/linked/package.json': { name: 'linked', version: '0.0.0', exports: { '.': { source: './src/index.ts', types: './dist/index.d.ts' } } },
  'packages/linked/src/index.ts': '',
};
const NAMES = [
  './main', './main.js', './main.ts', './view', './view.jsx', './old', './data.json', './data', './style.css', './both', './both.js', './dir', './dir/', './typed', './esm.mjs', './esm', './common.cjs', './missing', '.', '..', '../gen/made', './made',
  'app', 'app/main', 'app/none', '#own/main', '#dep', '#cond', '#none', 'plain', 'plain/lib/deep', 'plain/lib/only', 'plain/lib/index.js', 'plain/package.json', 'plain/none', 'mapped', 'mapped/typed', 'mapped/sub/a', 'mapped/sub/private', 'mapped/node', 'mapped/first',
  'mapped/custom', 'mapped/old', 'mapped/none', 'versioned', 'versioned/part', 'untyped', '@scoped/thing', 'bare', 'linked', 'absent', 'node:fs', 'fs', '@/main', '@/none', '~/made', 'exact', 'src/main', 'custom', 'flat', 'https://x/y.ts',
];

describe('a module name means the file it means in TypeScript 6', () => {
  const root = tree(PACKAGES);
  const { ModuleResolutionKind: R, ModuleKind: M } = six;
  const kinds: six.CompilerOptions[] = [
    { module: M.CommonJS, moduleResolution: R.Node10 }, { module: M.ESNext, moduleResolution: R.Classic }, { module: M.ESNext, moduleResolution: R.Bundler }, { module: M.Node16, moduleResolution: R.Node16 }, { module: M.NodeNext, moduleResolution: R.NodeNext },
    { module: M.CommonJS }, { module: M.NodeNext }, {},
  ];
  const more: six.CompilerOptions[] = [
    {},
    { baseUrl: root, paths: { '@/*': ['./src/*'], '~/*': ['./none/*', './gen/*'], exact: ['./src/main'] }, customConditions: ['source'], resolveJsonModule: true, allowJs: true },
    { paths: { '@/*': ['./src/*.ts'] }, pathsBasePath: root, rootDirs: [path.join(root, 'src'), path.join(root, 'gen')], moduleSuffixes: ['.native', ''], resolveJsonModule: false },
    { typeRoots: [path.join(root, 'types'), path.join(root, 'node_modules/@types')], resolvePackageJsonExports: false, preserveSymlinks: true, outDir: path.join(root, 'packages/linked/dist') },
  ];
  /** A host with a file of its own and one it hides: the engine's hosts do both. */
  const hosts = (ts: Compiler): six.ModuleResolutionHost[] => [
    ts.sys,
    { ...ts.sys, fileExists: (file) => !file.endsWith('/src/main.ts') && (file.endsWith('/src/missing.ts') || ts.sys.fileExists(file)), readFile: ts.sys.readFile },
  ];
  const found = (ts: Compiler, ask: 'module' | 'type') => {
    const answers: Record<string, unknown> = {};
    hosts(ts).forEach((host, h) =>
      kinds.forEach((kind, k) =>
        more.forEach((each, m) => {
          const options = { ...kind, ...each };
          for (const mode of [undefined, M.CommonJS, M.ESNext] as six.ResolutionMode[]) {
            for (const from of ['src/asks.ts', 'node_modules/plain/lib/index.d.ts']) {
              for (const name of NAMES) {
                const file = path.join(root, from);
                const answer =
                  ask === 'module'
                    ? ts.resolveModuleName(name, file, options, host, undefined, undefined, mode).resolvedModule
                    : ts.resolveTypeReferenceDirective(name, file, options, host, undefined, undefined, mode).resolvedTypeReferenceDirective;
                // TypeScript 6 cuts a letter off the path inside a package asked for as `.`.
                const { packageId, ...rest } = (answer ?? {}) as six.ResolvedModuleFull;
                answers[`${h} ${k} ${m} ${mode} ${from} ${name}`] = answer && plain({ ...rest, packageId: /^\.\.?$/.test(name) ? undefined : packageId });
              }
            }
          }
        })
      )
    );
    return answers;
  };
  for (const ask of ['module', 'type'] as const) {
    it(`by every resolution kind, for a ${ask}`, () => {
      const expected = found(six, ask);
      const places = new Set(Object.values(expected).map((each) => (each as six.ResolvedModuleFull | undefined)?.resolvedFileName));
      assert.ok(places.size > (ask === 'module' ? 25 : 12), `${places.size} files`);
      assert.deepStrictEqual(found(layer, ask), expected);
    });
  }

  it('and a version range takes the versions it says', () => {
    const ranges = { '*': true, '>=4.2': true, '<4': false, '6': true, '6.x': true, '5.x || 6.0': true, '^6.0.0': true, '~6.1': false, '>=5 <6': false, '5.0 - 6.0': true, '>6.0': false, '<=6.0': true, 'latest': undefined };
    assert.deepStrictEqual(Object.fromEntries(Object.keys(ranges).map((range) => [range, takesVersion(range, '6.0.2')])), ranges);
  });
});

describe('a tsconfig says what it says in TypeScript 6', () => {
  const root = tree({
    ...Object.fromEntries(
      ['src/a.ts', 'src/a.tsx', 'src/a.js', 'src/a.d.ts', 'src/b.js', 'src/b.d.ts', 'src/c.min.js', 'src/d.mts', 'src/d.mjs', 'src/e.cts', 'src/data.json', 'src/.hidden/x.ts', 'src/.rc.ts', 'src/deep/er/f.ts', 'src/node_modules/p/i.ts', 'node_modules/q/i.ts', 'test/t.test.ts', 'dist/a.d.ts', 'top.ts', 'foo.bar/x.ts', 'a+b/c.ts', 'other/z.ts'].map((name) => [name, ''])
    ),
    'base/all.json': { compilerOptions: { strict: true, outDir: './out', baseUrl: '.', lib: ['es2020', 'dom'], paths: { '@/*': ['./src/*'], '~/*': ['${configDir}/src/*'] }, typeRoots: ['./types'] }, include: ['../src/**/*', '${configDir}/test'], exclude: ['../src/deep'] },
    'base/mid.json': '{ // a comment\n "extends": "./all", "compilerOptions": { "target": "es2021", "lib": null, }, }',
    'base/files.json': { files: ['../top.ts'], compilerOptions: { module: 'nodenext' } },
    'base/round.json': { extends: './trip.json', compilerOptions: { strict: true } },
    'base/trip.json': { extends: './round.json', compilerOptions: { declaration: true } },
    'node_modules/@configs/ts/package.json': { name: '@configs/ts', version: '1.0.0' },
    'node_modules/@configs/ts/tsconfig.json': { compilerOptions: { noEmit: true, moduleDetection: 'force', newLine: 'lf' } },
    'node_modules/exported/package.json': { name: 'exported', version: '1.0.0', exports: { './strict': './s.json' } },
    'node_modules/exported/s.json': { compilerOptions: { strictNullChecks: true } },
  });
  const configs: Record<string, unknown>[] = [
    {}, { include: ['src'] }, { include: ['src/*'] }, { include: ['src'], compilerOptions: { allowJs: true } }, { include: ['src', 'src/*.json'], compilerOptions: { resolveJsonModule: true, module: 'esnext', moduleResolution: 'bundler' } },
    { files: ['src/b.js', 'top.ts'] }, { files: ['src/a.ts'], include: ['test'] }, { files: [] }, { files: [], references: [{ path: './other' }] }, { references: [{ path: './other' }, { path: './base/mid.json', circular: true }] },
    { include: ['**/*'], exclude: ['**/*.test.ts'] }, { include: ['**/*'], exclude: [] }, { include: ['**/*'], exclude: ['src', '**/node_modules'] }, { include: ['src/**'] }, { include: ['t?st/*.ts', '*/z.ts', 'a+b', 'foo.bar/*'] }, { include: ['src/.hidden', 'src/.rc.ts'] }, { include: ['../*/src'] },
    { include: 'src' }, { include: ['src', 3] }, { compilerOptions: { outDir: 'dist', declarationDir: 'test' } },
    { extends: './base/all.json' }, { extends: './base/mid' }, { extends: ['./base/mid.json', './base/files.json'] }, { extends: ['./base/files.json', './base/mid.json'], include: ['other'] }, { extends: './base/round.json' }, { extends: './none' }, { extends: '' }, { extends: 5 },
    { extends: '@configs/ts' }, { extends: '@configs/ts/tsconfig.json' }, { extends: 'exported/strict' }, { extends: 'exported/s.json' }, { extends: 'absent' },
    { compilerOptions: { target: 'ES2022', module: 'CommonJS', moduleResolution: 'node10', jsx: 'react-jsx', types: ['node'], paths: { a: ['b'] }, baseUrl: './', newLine: 'CRLF', moduleDetection: 'legacy', customConditions: ['x'], plugins: [{ name: 'x', path: 'y' }] } },
    { compilerOptions: { unknown: 1, strict: 'yes' } }, { compilerOptions: { outDir: '${configDir}/o', rootDirs: ['${configDir}/t'] }, include: ['${configDir}/src'], exclude: ['${configDir}/src/deep'] },
  ];
  const hostOf = (ts: Compiler) => ({ ...ts.sys, useCaseSensitiveFileNames: six.sys.useCaseSensitiveFileNames, onUnRecoverableConfigFileDiagnostic: () => {} });
  const said = (parsed: six.ParsedCommandLine) => {
    const { compileOnSave: _, ...raw } = parsed.raw as Record<string, unknown>;
    return plain({ options: parsed.options, fileNames: parsed.fileNames, references: parsed.projectReferences, watched: parsed.wildcardDirectories, raw, errors: parsed.errors.map((error) => error.code).sort() });
  };

  it('with what it extends, the files it takes and what is wrong with it', () => {
    let files = 0;
    for (const name of ['tsconfig.json', 'jsconfig.json']) {
      for (const config of configs) {
        const file = path.join(root, name);
        fs.writeFileSync(file, JSON.stringify(config));
        const [expected, actual] = both.map((ts) => [
          said(ts.parseJsonConfigFileContent(ts.readConfigFile(file, ts.sys.readFile).config, hostOf(ts), root, undefined, file)),
          said(ts.getParsedCommandLineOfConfigFile(file, {}, hostOf(ts))!),
          said(ts.getParsedCommandLineOfConfigFile(file, {}, hostOf(ts), new Map())!),
        ]);
        files += (expected[0] as { fileNames: string[] }).fileNames.length;
        assert.deepStrictEqual(actual, expected, `${name} ${JSON.stringify(config)}`);
        fs.rmSync(file);
      }
    }
    assert.ok(files > 150, `${files} files`);
  });

  it('reading nothing its host does not give', () => {
    const file = path.join(root, 'bounded.json');
    fs.writeFileSync(file, JSON.stringify({ extends: './base/all.json', include: ['src'] }));
    const inBase = (name: string) => name.includes('/base/');
    for (const ts of both) {
      const asked: string[] = [];
      const parsed = ts.getParsedCommandLineOfConfigFile(file, {}, {
        ...hostOf(ts),
        fileExists: (name) => !inBase(name) && ts.sys.fileExists(name),
        readFile: (name) => (asked.push(name), inBase(name) ? undefined : ts.sys.readFile(name)),
      })!;
      assert.ok(asked.some(inBase));
      assert.deepStrictEqual([parsed.options.strict, parsed.errors.length], [undefined, 1]);
    }
  });

  it('and names the files a project writes', () => {
    const options: six.CompilerOptions[] = [
      {}, { declaration: true, declarationMap: true, sourceMap: true }, { outDir: path.join(root, 'out'), composite: true, jsx: six.JsxEmit.Preserve }, { rootDir: path.join(root, 'src'), outDir: path.join(root, 'out'), declarationDir: path.join(root, 'd'), declaration: true, emitDeclarationOnly: true },
    ];
    const names = (ts: Compiler) => {
      const file = path.join(root, 'tsconfig.out.json');
      fs.writeFileSync(file, JSON.stringify({ include: ['src', 'top.ts', 'src/*.json'], compilerOptions: { allowJs: true, resolveJsonModule: true } }));
      const parsed = ts.getParsedCommandLineOfConfigFile(file, {}, hostOf(ts))!;
      return options.flatMap((each) => parsed.fileNames.map((name) => ts.getOutputFileNames({ ...parsed, options: { ...parsed.options, ...each } }, name, true)));
    };
    assert.ok(names(six).flat().length > 40);
    assert.deepStrictEqual(names(layer), names(six));
  });

  it('and a folder is read by the same patterns', () => {
    const read = (ts: Compiler) =>
      [undefined, ['**/*'], ['src'], ['s*/**/*.ts'], ['*.ts'], ['../root/src/*']].flatMap((include) =>
        [undefined, ['**/deep'], ['src/a*']].flatMap((exclude) =>
          [undefined, 1, 2].map((depth) => ts.sys.readDirectory(root, ['.ts', '.js', '.json'], exclude, include, depth))
        )
      );
    assert.ok(read(six).flat().length > 100);
    assert.deepStrictEqual(read(layer), read(six));
  });
});

describe('a program is built of what its host gives', () => {
  const options: six.CompilerOptions = { module: six.ModuleKind.ESNext, moduleResolution: six.ModuleResolutionKind.Bundler, target: six.ScriptTarget.ESNext, strict: true, types: [] };
  /** What the engine asks and the public typings leave out. */
  type Formats = { getDefaultResolutionModeForFile(file: six.SourceFile): six.ResolutionMode };
  /** The type of each exported const of `file`, and each file's name, whether it is a library's, the module format that holds in it, and what is wrong in `file`. */
  const read = (ts: Compiler, program: six.Program, file: string) => {
    const checker = program.getTypeChecker();
    const source = program.getSourceFile(file)!;
    const types = source.statements.filter(ts.isVariableStatement).flatMap((each) => each.declarationList.declarations).map((each) => `${(each.name as six.Identifier).text}: ${checker.typeToString(checker.getTypeAtLocation(each.name))}`);
    const files = program.getSourceFiles().filter((each) => !program.isSourceFileDefaultLibrary(each));
    return { types, errors: [...program.getSemanticDiagnostics(source), ...program.getGlobalDiagnostics(), ...program.getOptionsDiagnostics()].map((error) => error.code), files: files.map((each) => [each.fileName, program.isSourceFileFromExternalLibrary(each), (program as unknown as Formats).getDefaultResolutionModeForFile(each)]).sort() };
  };
  const agree = (root: string, rootNames: string[], change: (host: six.CompilerHost, ts: Compiler) => void, more: six.CompilerOptions = {}) => {
    const [expected, actual] = both.map((ts) => {
      const host = ts.createCompilerHost({ ...options, ...more });
      change(host, ts);
      return read(ts, ts.createProgram(rootNames.map((name) => path.join(root, name)), { ...options, ...more }, host), path.join(root, rootNames[0]));
    });
    assert.deepStrictEqual(actual, expected);
    return expected;
  };

  it('a file only it has, one it changed and one it hides', () => {
    const root = tree({ 'a.ts': "import { v } from './v'; import { m } from './memory'; import { h } from './hidden'; export const a = v; export const b = m; export const c = h;", 'v.ts': 'export const v = 1 as number;', 'hidden.ts': 'export const h = 1 as number;' });
    const texts: Record<string, string> = { [path.join(root, 'memory.ts')]: 'export const m = true as boolean;', [path.join(root, 'v.ts')]: 'export const v = "now" as string;' };
    const { types } = agree(root, ['a.ts'], (host, ts) => {
      const { fileExists, readFile, getSourceFile } = host;
      const hidden = (file: string) => file.endsWith('/hidden.ts');
      host.fileExists = (file) => !hidden(file) && (file in texts || fileExists(file));
      host.readFile = (file) => (hidden(file) ? undefined : texts[file] ?? readFile(file));
      host.getSourceFile = (file, target) => (hidden(file) ? undefined : file in texts ? ts.createSourceFile(file, texts[file], target, true) : getSourceFile(file, target));
    });
    assert.deepStrictEqual(types, ['a: string', 'b: boolean', 'c: any']);
  });

  it('a file it has the text of and does not say exists, named or imported', () => {
    const root = tree({ 'other.ts': '' });
    const texts: Record<string, string> = { [path.join(root, 'a.ts')]: "import { b } from 'b'; export const a = b;", [path.join(root, 'nowhere/b.ts')]: 'export const b = 1 as number;' };
    const { types, errors } = agree(root, ['a.ts'], (host, ts) => {
      const { getSourceFile } = host;
      host.getSourceFile = (file, target) => (file in texts ? ts.createSourceFile(file, texts[file], target, true) : getSourceFile(file, target));
      host.resolveModuleNames = (names) => names.map(() => ({ resolvedFileName: path.join(root, 'nowhere/b.ts') }));
    });
    assert.deepStrictEqual([types, errors], [['a: number'], []]);
  });

  it('a name it resolves, a library it says so of, and a name it says means nothing', () => {
    const root = tree({ 'a.ts': "import { x } from 'virtual'; import { l } from 'lib'; import { n } from './n'; export const a = x; export const b = l; export const c = n;", 'n.ts': 'export const n = 1;', 'cache/x.ts': 'export const x = 1 as number;', 'cache/l/index.d.ts': "export { l } from './inner';", 'cache/l/inner.d.ts': 'export const l: string;' });
    const { types, files } = agree(root, ['a.ts'], (host, ts) => {
      host.resolveModuleNames = (names, from) =>
        names.map((name) => {
          if (name === './n') return undefined;
          if (name === 'virtual') return { resolvedFileName: path.join(root, 'cache/x.ts') };
          if (name === 'lib') return { resolvedFileName: path.join(root, 'cache/l/index.d.ts'), isExternalLibraryImport: true };
          return ts.resolveModuleName(name, from, options, host).resolvedModule;
        });
    });
    assert.deepStrictEqual(types, ['a: number', 'b: string', 'c: any']);
    assert.deepStrictEqual(files.filter(([, library]) => library).map(([file]) => path.basename(file as string)), ['index.d.ts', 'inner.d.ts']);
  });

  it('a library it says is JavaScript, which is no missing module', () => {
    const root = tree({ 'a.ts': "import { x } from 'plain'; import { y } from 'gone'; export const a = x; export const b = y;", 'cache/plain.js': 'export const x = 1;' });
    const place = (host: six.CompilerHost) => {
      host.resolveModuleNames = (names) => names.map((name) => (name === 'plain' ? { resolvedFileName: path.join(root, 'cache/plain.js'), isExternalLibraryImport: true } : undefined));
    };
    assert.deepStrictEqual(agree(root, ['a.ts'], place).errors, [7016, 2307]);
    assert.deepStrictEqual(agree(root, ['a.ts'], place, { strict: false }).errors, [2307]);
  });

  it('two files of one folder that mean different files by one name', () => {
    const root = tree({ 'main.ts': "import { one } from './remote/one'; import { two } from './remote/two'; export const a = one; export const b = two;", 'remote/one.ts': "import { v } from 'dep'; export const one = v;", 'remote/two.ts': "import { v } from 'dep'; export const two = { v };", 'd1.ts': 'export const v = 1 as number;', 'd2.ts': 'export const v = "" as string;' });
    const { types } = agree(root, ['main.ts'], (host, ts) => {
      host.resolveModuleNames = (names, from) =>
        names.map((name) => (name === 'dep' ? { resolvedFileName: path.join(root, from.endsWith('one.ts') ? 'd1.ts' : 'd2.ts') } : ts.resolveModuleName(name, from, options, host).resolvedModule));
    });
    assert.deepStrictEqual(types, ['a: number', 'b: { v: string; }']);
  });

  it('a `types` reference only it can place', () => {
    const root = tree({ 'a.ts': '/// <reference types="ambient" />\nexport const a = ambient;', 'b.ts': '/// <reference types="nowhere" />\nexport const b = listed;', 'cache/ambient.d.ts': 'declare const ambient: { here: true };', 'cache/listed.d.ts': 'declare const listed: 1;' });
    const place = (host: six.CompilerHost) => {
      host.resolveTypeReferenceDirectives = (names: readonly (string | six.FileReference)[]) =>
        names.map((each) => (typeof each === 'string' ? each : each.fileName)).map((name) => (name === 'nowhere' ? undefined : { primary: true, resolvedFileName: path.join(root, `cache/${name}.d.ts`) }));
    };
    const { types, errors } = agree(root, ['a.ts'], place);
    assert.deepStrictEqual([types, errors], [['a: { here: true; }'], []]);
    const other = agree(root, ['b.ts'], place, { types: ['listed'] });
    assert.deepStrictEqual([other.types, other.errors], [['b: 1'], [2688]]);
  });

  it('each file by the format its package says, and `paths` with no base', () => {
    const root = tree({ 'a.ts': "import { d } from 'dual'; import { p } from '@/p'; import type { d as t } from 'dual' with { 'resolution-mode': 'require' }; export const a = d; export const b = p; export const c = null! as typeof t; export const e = null! as typeof import('dual', { with: { 'resolution-mode': 'require' } }).d;", 'src/p.ts': 'export const p = 1 as number;', 'package.json': { type: 'module' }, 'node_modules/dual/package.json': { name: 'dual', version: '1.0.0', exports: { import: './i.d.mts', require: './r.d.cts' } }, 'node_modules/dual/i.d.mts': 'export declare const d: "import";', 'node_modules/dual/r.d.cts': 'export declare const d: "require";' });
    const { types } = agree(root, ['a.ts'], () => {}, { module: six.ModuleKind.NodeNext, moduleResolution: six.ModuleResolutionKind.NodeNext, paths: { '@/*': ['./src/*.ts'] }, pathsBasePath: root });
    assert.deepStrictEqual(types, ['a: "import"', 'b: number', 'c: "require"', 'e: "require"']);
  });

  it('from the program before it where that still holds, and does not keep it', async () => {
    const root = tree({ 'a.ts': "import { b } from './b'; export const a = b;", 'b.ts': 'export const b = 1 as number;' });
    const file = path.join(root, 'a.ts');
    let asked = 0;
    const next = (ts: Compiler, text: string, before?: six.Program) => {
      const host = ts.createCompilerHost(options);
      const { getSourceFile } = host;
      host.getSourceFile = (name, target) => (name === file ? ts.createSourceFile(name, text, target, true) : getSourceFile(name, target));
      host.resolveModuleNames = (names, from) => (asked++, names.map((name) => ts.resolveModuleName(name, from, options, host).resolvedModule));
      const program = ts.createProgram([file], options, host, before);
      return { program, host: new WeakRef(host), reused: (program as unknown as { structureIsReused: number }).structureIsReused };
    };
    const [expected, actual] = both.map((ts) => {
      asked = 0;
      let program: six.Program | undefined;
      return ["import { b } from './b'; export const a = b;", "import { b } from './b'; export const a = [b];", "import { b } from './none'; export const a = b;", "import { b } from './none'; export const a = b;", 'export const a = 2;'].map((text) => {
        const built = next(ts, text, program);
        program = built.program;
        return [built.reused, asked, read(ts, program, file).types];
      });
    });
    assert.deepStrictEqual(actual, expected);

    let last = next(layer, 'export const a = 1;');
    const first = last.host;
    for (let i = 0; i < 3; i++) last = next(layer, `export const a = ${i};`, last.program);
    setFlagsFromString('--expose-gc');
    const collect = runInNewContext('gc') as () => void;
    for (let i = 0; i < 5 && first.deref(); i++) {
      await new Promise((done) => setImmediate(done));
      collect();
    }
    assert.strictEqual(first.deref(), undefined, 'the first of four programs is still held');
    assert.ok(last.program.getSourceFile(file));
  });

  it('one copy of a package installed twice, and both files', () => {
    const copy = (of: string) => ({ [`${of}/node_modules/twin/package.json`]: { name: 'twin', version: '1.0.0', types: './index.d.ts' }, [`${of}/node_modules/twin/index.d.ts`]: 'export declare class Twin { private own: 1; }' });
    const root = tree({ 'a.ts': "import { x } from './one/x'; import { y } from './two/y'; export const a = [x, y]; export const b: typeof x = y;", 'one/x.ts': "import { Twin } from 'twin'; export const x = new Twin();", 'two/y.ts': "import { Twin } from 'twin'; export const y = new Twin();", ...copy('one'), ...copy('two') });
    const { types, errors, files } = agree(root, ['a.ts'], () => {});
    assert.deepStrictEqual([types, errors], [['a: Twin[]', 'b: Twin'], []]);
    assert.strictEqual(files.length, 5);
    const redirected = both.map((ts) => {
      const program = ts.createProgram([path.join(root, 'a.ts')], options);
      const copies = ['one', 'two'].map((of) => program.getSourceFile(path.join(root, of, 'node_modules/twin/index.d.ts')) as unknown as { fileName: string; redirectInfo?: { redirectTarget: { fileName: string } } });
      return copies.map((file) => [file.fileName, file.redirectInfo?.redirectTarget.fileName]);
    });
    assert.deepStrictEqual(redirected[1], redirected[0]);
  });

  it('and the mode of an import is the one its own options give it, not the compiler’s', () => {
    const root = tree({ 'a.ts': "import { d } from 'dual'; export const a = d;", 'node_modules/dual/package.json': { name: 'dual', version: '1.0.0', types: './i.d.ts', exports: { types: { require: './r.d.cts' } } }, 'node_modules/dual/i.d.ts': 'export declare const d: "main";', 'node_modules/dual/r.d.cts': 'export declare const d: "require";' });
    const file = path.join(root, 'a.ts');
    const { ModuleKind: M, ModuleResolutionKind: R } = six;
    const modes = both.map((ts) =>
      [{ module: M.CommonJS, moduleResolution: R.Node10 }, { module: M.ESNext, moduleResolution: R.Bundler }, { module: M.NodeNext, moduleResolution: R.NodeNext }].map((kind) => {
        const given = { ...options, ...kind };
        const program = ts.createProgram([file], given);
        const source = program.getSourceFile(file)!;
        const mode = program.getModeForUsageLocation(source, (source.statements[0] as six.ImportDeclaration).moduleSpecifier as six.StringLiteral);
        return [mode, path.basename(ts.resolveModuleName('dual', file, given, ts.sys, undefined, undefined, mode).resolvedModule?.resolvedFileName ?? '')];
      })
    );
    assert.deepStrictEqual(modes[0][0], [undefined, 'i.d.ts']);
    assert.deepStrictEqual(modes[1], modes[0]);
  });

  it('and a failure of the host is the caller’s, not a file that is missing', () => {
    const root = tree({ 'a.ts': "import { x } from 'x';" });
    for (const ts of both) {
      const host = ts.createCompilerHost(options);
      host.resolveModuleNames = () => {
        throw new Error('the graph is gone');
      };
      assert.throws(() => ts.createProgram([path.join(root, 'a.ts')], options, host), /the graph is gone/);
    }
  });

  it('each file once, in one order, none inside the reading of another, and only those of the program', () => {
    // Inside another: each such file waits in this process's stack, and a project of 782 files ran it out.
    const many = Array.from({ length: 80 }, (_, i) => `m${i}`);
    const root = tree({
      'entry.ts': `/// <reference path="./named.ts" />\n${many.map((name) => `import './wide/${name}';`).join('\n')}\nimport './view';\nimport './plain.js';`,
      'named.ts': 'declare const named: 1;',
      ...Object.fromEntries(many.map((name) => [`wide/${name}.ts`, `import '../deep/${name}'; export const x = 1;`])),
      ...Object.fromEntries(many.map((name) => [`deep/${name}.ts`, "import '../entry'; export const x = 1;"])),
      'view.tsx': 'export const view = 1;',
      'plain.js': 'export const plain = 1;',
    });
    const read = (ts: Compiler, extra: object) => {
      const set = { ...options, ...extra };
      const host = ts.createCompilerHost(set);
      const get = host.getSourceFile;
      const files: string[] = [];
      let inside = 0;
      host.getSourceFile = (name, ...rest) => {
        assert.strictEqual(inside, 0, `${name} is read inside another`);
        inside += 1;
        try {
          if (!name.includes('/lib.')) files.push(path.relative(root, name));
          return get(name, ...rest);
        } finally {
          inside -= 1;
        }
      };
      const program = ts.createProgram([path.join(root, 'entry.ts')], set, host);
      const held = program.getSourceFiles().map((file) => path.relative(root, file.fileName));
      assert.deepStrictEqual([...files].sort(), held.filter((name) => !name.includes('lib.')).sort());
      return files;
    };
    const settings: [object, number][] = [[{ allowJs: false }, 162], [{ allowJs: false, jsx: 1 }, 163], [{ allowJs: false, noResolve: true }, 1]];
    for (const [extra, size] of settings) {
      const files = read(layer, extra);
      assert.strictEqual(files.length, size, JSON.stringify(extra));
      assert.deepStrictEqual(files, read(six, extra), JSON.stringify(extra));
    }
  });

  it('and its library files stay the compiler’s own, with replacement on or off', () => {
    const root = tree({ 'a.ts': 'export const a = [1].map(String);' });
    for (const libReplacement of [true, false]) assert.deepStrictEqual(agree(root, ['a.ts'], () => {}, { libReplacement }).types, ['a: string[]']);
    // With the option on, TypeScript 7.1.2 fails at its first diagnostics here, and answers when asked again.
    assert.strictEqual(counts.refused, 0);
  });

  it('what it cannot do it says, and gives no answer', () => {
    const root = tree({ 'a.ts': 'export const a = 1;', 'tsconfig.json': '{ "compilerOptions": { "composite": true } }', 'node_modules/@typescript/lib-dom/index.d.ts': '' });
    const file = path.join(root, 'a.ts');
    const parsed = layer.getParsedCommandLineOfConfigFile(path.join(root, 'tsconfig.json'), {}, { ...layer.sys, onUnRecoverableConfigFileDiagnostic: () => {} })!;
    const refused: [string, () => unknown][] = [
      ['project references', () => layer.createProgram({ rootNames: [file], options, projectReferences: [{ path: root }] })],
      ['a replacement library', () => layer.createProgram([file], { ...options, libReplacement: true }, layer.createCompilerHost(options)).getSemanticDiagnostics()],
      ['one output for all files', () => layer.getOutputFileNames({ ...parsed, options: { outFile: 'all.js' } }, file, true)],
      ['a caller’s own extensions', () => layer.parseJsonConfigFileContent({}, layer.sys, root, {}, undefined, undefined, [{ extension: '.vue', isMixedContent: true }])],
    ];
    for (const [what, ask] of refused) assert.throws(ask, /compiler layer does not answer/, what);
  });

  it('a text literal is written in double quotes, whatever the source has', () => {
    const members = String.raw`kind: 'one' | 'two'; 'a-b': 'say "x"'; text: ` + "`it's ${number}'s ${'x'}`; " + String.raw`escaped: 'it\'s\n\u2028' | undefined;`;
    const root = tree({ 'a.ts': `interface R { ${members} } declare const r: { in: R }; export const b = { ...r.in };` });
    const printed = both.map((ts) => {
      const program = ts.createProgram([path.join(root, 'a.ts')], options);
      const checker = program.getTypeChecker();
      const source = program.getSourceFile(path.join(root, 'a.ts'))!;
      const type = checker.getTypeAtLocation((source.statements[2] as six.VariableStatement).declarationList.declarations[0].name);
      const node = checker.typeToTypeNode(type, source, six.NodeBuilderFlags.NoTruncation)!;
      return [checker.typeToString(type, source), ts.createPrinter().printNode(ts.EmitHint.Unspecified, node, source).replace(/\s+/g, ' ')];
    });
    assert.match(printed[0][0], /^{ kind: "one" \| "two"; 'a-b': "say /);
    assert.deepStrictEqual(printed[0][0], printed[0][1]);
    assert.deepStrictEqual(printed[1], printed[0]);
  });
});

/**
 * A project is asked about files nobody listed. An answer that stopped at the
 * first program's files lost a third of a scan's rows, and said nothing.
 */
describe('a file added to a project reaches its program', () => {
  const project = () => {
    const root = tree({
      'tsconfig.json': { compilerOptions: { module: 'esnext', moduleResolution: 'bundler', target: 'esnext', strict: true, types: [] }, files: ['main.ts'] },
      'main.ts': 'export const main = 1;',
      // Reached by the resolver alone, and it reaches a third file in turn.
      'late.ts': "import { made } from 'graph:made'; export const late = made;",
      'graph/made.ts': "import { deep } from './deep'; export const made = { deep };",
      'graph/deep.ts': 'export const deep = 1 as number;',
    });
    const opened = new Project({
      tsConfigFilePath: path.join(root, 'tsconfig.json'),
      resolutionHost: (host, options) => ({
        resolveModuleNames: (names, from) => names.map((name) => (name === 'graph:made' ? { resolvedFileName: path.join(root, 'graph/made.ts') } : morph.resolveModuleName(name, from, options(), host).resolvedModule)),
      }),
    });
    return { root, opened };
  };
  const inProgram = (root: string, opened: Project) =>
    opened.getProgram().compilerObject.getSourceFiles().map((file) => path.relative(root, file.fileName)).filter((file) => !file.startsWith('..')).sort();

  it('with the files it imports, after a program was already built', () => {
    const { root, opened } = project();
    assert.deepStrictEqual(inProgram(root, opened), ['main.ts']);
    const late = opened.addSourceFileAtPath(path.join(root, 'late.ts'));
    assert.deepStrictEqual(inProgram(root, opened), ['graph/deep.ts', 'graph/made.ts', 'late.ts', 'main.ts']);
    assert.strictEqual(late.getVariableDeclarationOrThrow('late').getType().getText(), '{ deep: number; }');
  });

  it('through the language service too', () => {
    const { root, opened } = project();
    const main = opened.getSourceFileOrThrow('main.ts').getVariableDeclarationOrThrow('main').getNameNode() as Identifier;
    assert.strictEqual(main.getDefinitionNodes().length, 1);
    const late = opened.addSourceFileAtPath(path.join(root, 'late.ts'));
    const use = late.getVariableDeclarationOrThrow('late').getInitializerIfKindOrThrow(SyntaxKind.Identifier);
    assert.deepStrictEqual(use.getDefinitionNodes().map((node) => path.relative(root, node.getSourceFile().getFilePath())), ['graph/made.ts']);
  });

  it('when its text is written in memory, and when a later edit gives it an import', () => {
    const { root, opened } = project();
    assert.ok(opened.getProgram().compilerObject);
    const probe = opened.createSourceFile(path.join(root, 'probe.ts'), 'export const probe = 1;');
    assert.deepStrictEqual(inProgram(root, opened), ['main.ts', 'probe.ts']);
    probe.replaceWithText("import { made } from 'graph:made'; export const probe = made.deep;");
    assert.deepStrictEqual(inProgram(root, opened), ['graph/deep.ts', 'graph/made.ts', 'main.ts', 'probe.ts']);
    assert.strictEqual(probe.getVariableDeclarationOrThrow('probe').getType().getText(), 'number');
  });
});

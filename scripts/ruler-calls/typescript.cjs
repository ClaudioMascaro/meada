// Which declaration each call of a TypeScript tree reaches, by the TypeScript checker. Reads files only: the
// options are fixed here, the tree's tsconfig.json is not loaded, no plugin runs and nothing is written.
//   node typescript.cjs <the pinned node_modules> <the tree> <more options, as JSON>
// writes the facts of the key to stdout.
const [, , modules, root, more] = process.argv;
const fs = require('fs');
const path = require('path');
const ts = require(path.join(modules, 'typescript'));

const OPTIONS = {
  target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, moduleResolution: ts.ModuleResolutionKind.Node10,
  lib: ['lib.es2022.full.d.ts'], strict: true, esModuleInterop: true, skipLibCheck: true, resolveJsonModule: true,
  noEmit: true, jsx: ts.JsxEmit.ReactJSX, types: ['node'], typeRoots: [path.join(modules, '@types')],
  ...JSON.parse(more),
};

const sources = (directory) => fs.readdirSync(directory, { withFileTypes: true })
  .sort((a, b) => (a.name < b.name ? -1 : 1))
  .flatMap((entry) => {
    const at = path.join(directory, entry.name);
    if (entry.isSymbolicLink() || entry.name === 'node_modules' || entry.name === '.git') return [];
    if (entry.isDirectory()) return sources(at);
    return /\.tsx?$/.test(entry.name) ? [at] : [];
  });

const files = sources(root);
const program = ts.createProgram(files, OPTIONS);
const checker = program.getTypeChecker();

// Positions of the checker count UTF-16 units after a byte order mark. The key counts bytes of the file.
const texts = new Map();
const byteAt = (file, position) => {
  if (!texts.has(file)) {
    const mark = fs.readFileSync(file.fileName).subarray(0, 3).equals(Buffer.from([0xef, 0xbb, 0xbf])) ? 3 : 0;
    const units = [mark];
    for (const letter of file.text) {
      const bytes = Buffer.byteLength(letter);
      const last = units[units.length - 1];
      for (let unit = 1; unit < letter.length; unit += 1) units.push(last);
      units.push(last + bytes);
    }
    texts.set(file, units);
  }
  return texts.get(file)[position];
};

const aliased = (symbol) => {
  if (!symbol || !(symbol.flags & ts.SymbolFlags.Alias)) return symbol;
  try {
    return checker.getAliasedSymbol(symbol);
  } catch {
    return symbol;
  }
};

// `const { f } = await import('./m')`: the checker stops at the local name, so follow it to what it reads.
const throughImport = (symbol) => {
  let found = symbol;
  for (let step = 0; step < 4 && found; step += 1) {
    const at = found.declarations && found.declarations[0];
    if (!at || !ts.isBindingElement(at) || !ts.isObjectBindingPattern(at.parent)) return found;
    const from = at.parent.parent.initializer;
    if (!from || !/\bimport\(/.test(from.getText())) return found;
    const next = aliased(checker.getTypeAtLocation(from).getProperty((at.propertyName || at.name).getText()));
    if (!next || next === found) return found;
    found = next;
  }
  return found;
};

// The name a declaration is written with: a constructor is its class, and a name in quotes loses them.
const nameOf = (declaration) => {
  const named = ts.isConstructorDeclaration(declaration) ? declaration.parent : declaration;
  const name = ts.getNameOfDeclaration(named);
  return name ? { node: name, text: ts.isStringLiteralLike(name) ? name.text : name.getText() } : null;
};

const declarations = [];
const numbered = new Map();
const number = (item) => {
  const id = JSON.stringify(item);
  if (!numbered.has(id)) numbered.set(id, declarations.push(item) - 1);
  return numbered.get(id);
};
const inside = (file) => {
  const at = path.relative(root, file.fileName);
  return !at.startsWith('..') && !path.isAbsolute(at) && !at.split(path.sep).includes('node_modules');
};

const calls = {};
for (const name of files) {
  const file = program.getSourceFile(name);
  const held = [];
  const visit = (node) => {
    if (ts.isCallExpression(node) || ts.isNewExpression(node)) {
      let callee = node.expression;
      while (ts.isParenthesizedExpression(callee) || ts.isNonNullExpression(callee)) callee = callee.expression;
      const at = ts.isPropertyAccessExpression(callee) ? callee.name : callee;
      const symbol = throughImport(aliased(checker.getSymbolAtLocation(at)));
      const all = (symbol && symbol.declarations) || [];
      const own = all.filter((item) => inside(item.getSourceFile()));
      const names = own.map((item) => ({ file: item.getSourceFile(), name: nameOf(item) }));
      // One with no declaration is not resolved, and one with no name cannot be looked up: neither is judged.
      if (all.length && names.every((item) => item.name)) {
        const reached = names.map((item) => number([
          path.relative(root, item.file.fileName), byteAt(item.file, item.name.node.getStart(item.file)), item.name.text,
        ]));
        held.push([byteAt(file, node.getEnd()), [...new Set(reached)].sort((a, b) => a - b)]);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  calls[path.relative(root, name)] = held.sort((a, b) => a[0] - b[0]);
}
const { typeRoots, ...options } = OPTIONS; // the roots are a path of the machine that records
process.stdout.write(JSON.stringify({ version: ts.version, options, declarations, files: calls }));

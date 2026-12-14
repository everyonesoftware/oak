'use strict';

const { strict: assert } = require('assert');
const path = require('path');
const vscode = require('vscode');

async function open(content) {
  const doc = await vscode.workspace.openTextDocument({ language: 'oak', content });
  await vscode.window.showTextDocument(doc);
  return doc;
}

async function complete(doc, position) {
  const result = await vscode.commands.executeCommand('vscode.executeCompletionItemProvider', doc.uri, position);
  // The command merges VS Code's own word-based suggestions and snippet provider.
  return result.items.filter(item => item.kind !== vscode.CompletionItemKind.Snippet && item.kind !== vscode.CompletionItemKind.Text);
}

const has = (items, label) => items.some(item => (item.label.label ?? item.label) === label);

function at(doc, line, text, offset = 0) {
  const index = doc.lineAt(line).text.indexOf(text);
  assert.ok(index >= 0, `${text} occurs on line ${line}`);
  return new vscode.Position(line, index + offset);
}

async function until(read, message) {
  const deadline = Date.now() + 12000;
  while (Date.now() < deadline) {
    const value = read();
    if (value) return value;
    await new Promise(resolve => setTimeout(resolve, 50));
  }
  assert.fail(message);
}

function oakDiagnostics(doc) {
  return vscode.languages.getDiagnostics(doc.uri).filter(value => value.source === 'Oak');
}

async function semantic() {
  const source = [
    '/// Choose the first argument. 🌳 ![text](https://example.invalid/icon.png)',
    'function choose(first: Int32, second: Int32) -> Int32 {',
    '    return first;',
    '}',
    'function main(process: CurrentProcess) -> Int32 {',
    '    value := 7;',
    '    if (value < Int32.max) {',
    '        local := value;',
    '        process.getOutputStream().writeLine(local);',
    '    }',
    '    return choose(value, 0);',
    '}',
    'function mirror(first: Int32) -> Int32 {',
    '    return first;',
    '}',
  ];
  const doc = await open(source.join('\r\n'));
  const run = (command, ...args) => vscode.commands.executeCommand(`vscode.execute${command}Provider`, doc.uri, ...args);
  const call = at(doc, 10, 'choose', 1);
  const defs = await run('Definition', call);
  assert.equal(defs?.[0]?.range.start.line, 1, 'call definition resolves to choose');
  assert.equal(defs[0].uri.toString(), doc.uri.toString());
  const refs = await run('Reference', at(doc, 8, 'local', 1));
  assert.deepEqual(refs.map(ref => ref.range.start.line).sort((a, b) => a - b), [7, 8], 'local references include its declaration and only resolved uses');
  const otherRefs = await run('Reference', at(doc, 2, 'first', 1));
  assert.deepEqual(otherRefs.map(ref => ref.range.start.line).sort((a, b) => a - b), [1, 2], 'parameter references are scoped to its function');
  const hoverText = async position => (await run('Hover', position)).flatMap(hover => hover.contents.map(x => x.value)).join('\n');
  const docs = await hoverText(call);
  assert.match(docs.replaceAll('&nbsp;', ' ').replaceAll('\\', ''), /Choose the first argument\. 🌳/);
  assert.doesNotMatch(docs, /!\[text\]\(/, 'workspace Markdown images are rendered as text');
  assert.match(await hoverText(at(doc, 8, 'local', 1)), /local: Int32/);
  assert.match(await hoverText(at(doc, 6, 'max', 1)), /2147483647/);
  assert.match((await hoverText(at(doc, 8, 'writeLine', 1))).replaceAll('&nbsp;', ' '), /standard output/);
  const symbols = await run('DocumentSymbol');
  assert.deepEqual(symbols.map(symbol => symbol.name), ['choose', 'main', 'mirror']);
  assert.equal(symbols[1].range.end.line, 11);
  assert.ok(symbols[1].children.some(symbol => symbol.name === 'local'));
  const hints = await run('InlayHint', new vscode.Range(0, 0, doc.lineCount - 1, 1));
  assert.deepEqual(hints.map(hint => [hint.position.line, hint.label]), [[5, ': Int32'], [7, ': Int32']]);
  const signatures = await run('SignatureHelp', at(doc, 10, ', 0', 2));
  assert.equal(signatures?.activeParameter, 1);
  assert.deepEqual(signatures.signatures[0].parameters.map(parameter => parameter.label), ['first: Int32', 'second: Int32']);

  const editor = vscode.window.activeTextEditor;
  async function replaceLine(line, text) {
    assert.ok(await editor.edit(edit => edit.replace(doc.lineAt(line).range, text)));
  }
  await replaceLine(8, '        process.getO');
  assert.ok(has(await complete(doc, doc.lineAt(8).range.end), 'getOutputStream'), 'output stream completion in malformed buffer');
  await replaceLine(8, '        process.getOutputStream().wr');
  assert.ok(has(await complete(doc, doc.lineAt(8).range.end), 'writeLine'), 'output-chain completion in malformed buffer');
  await replaceLine(8, source[8]);
  await replaceLine(10, '    return ch');
  const items = await complete(doc, doc.lineAt(10).range.end);
  assert.ok(has(items, 'choose'), 'function completion in malformed buffer');
  assert.ok(has(items, 'value'), 'visible local in malformed buffer');
  assert.ok(!has(items, 'local') && !has(items, 'first'), 'out-of-scope bindings are excluded');
  assert.ok(has(items, 'process'), 'main parameter is visible');
  await until(() => oakDiagnostics(doc).length > 0, 'dirty buffer reports diagnostics');
  await replaceLine(10, '    return 🌳;');
  const invalid = await until(() => oakDiagnostics(doc).find(d => d.message.includes('🌳')), 'invalid character diagnostic from latest buffer');
  assert.equal(doc.getText(invalid.range), '🌳', 'diagnostic covers the whole UTF-16 character');
  await replaceLine(10, source[10]);
  assert.equal((await run('Definition', call))[0].range.start.line, 1, 'repaired buffer resolves definitions');
  await until(() => oakDiagnostics(doc).length === 0, 'correcting the dirty buffer clears diagnostics');
  await replaceLine(5, '    choose := 7;');
  await replaceLine(10, '    return cho(0, 0);');
  const callItems = await complete(doc, at(doc, 10, 'cho(', 3));
  assert.equal(callItems.find(item => item.label === 'choose')?.kind, vscode.CompletionItemKind.Function, 'call completion ignores a same-named local');
  await replaceLine(10, '    return cho // arguments continue on the next line\n        (0, 0);');
  const multiline = (await complete(doc, at(doc, 10, 'cho', 3))).filter(item => item.label === 'choose');
  assert.deepEqual(multiline.map(item => item.kind), [vscode.CompletionItemKind.Function]);
  assert.ok(!(multiline[0].insertText instanceof vscode.SnippetString), 'multiline call retains its existing arguments');
}

// Pass this file as --extensionTestsPath and the staged, bundled extension as
// --extensionDevelopmentPath. The test entry itself is not shipped in the VSIX.
exports.run = async function run() {
  const example = await vscode.workspace.openTextDocument(path.resolve(__dirname, '../../../examples/guarded.oak'));
  assert.equal(example.languageId, 'oak', '.oak files are detected automatically');
  const doc = await open('fun\n// Int32.\nfunction main(process: CurrentProcess) -> Int32 {\n    return Int32.mi\n}');
  const extension = vscode.extensions.getExtension('everyonesoftware.oak');
  assert.ok(extension, 'Oak manifest is loaded');
  await until(() => extension.isActive, 'opening an Oak document activates the extension');
  assert.ok(has(await complete(doc, new vscode.Position(0, 3)), 'function'), 'partial top-level keyword completion');
  assert.ok(has(await complete(doc, new vscode.Position(3, 19)), 'min'), 'partial integer member completion');
  assert.ok(has(await complete(doc, at(doc, 2, 'Int32', 2)), 'Int64'), 'return annotation type completion');
  assert.deepEqual(await complete(doc, new vscode.Position(1, 9)), [], 'Oak does not complete in comments');
  if (process.platform === 'win32' && process.arch === 'x64') {
    await semantic();
    const eof = await open('function main(process: CurrentProcess) -> Int32 {\n    value := 7;\n    return val');
    assert.ok(has(await complete(eof, eof.lineAt(2).range.end), 'value'), 'visible local at the EOF caret of an unterminated block');
  }
  console.log('Oak extension host assertions passed');
};

'use strict';

const vscode = require('vscode');
const { Analysis, fromSite, maxInput } = require('./analysis');
const { types, lex, members, completionContext } = require('./builtin');

const selector = { language: 'oak' };
const wordPattern = /[A-Za-z_][A-Za-z0-9_]*/;

function codeWord(doc, position) {
  const comment = doc.lineAt(position.line).text.indexOf('//');
  if (comment >= 0 && position.character >= comment) return undefined;
  return doc.getWordRangeAtPosition(position, wordPattern);
}

function markdown(text) {
  // Treat workspace documentation as text, including Markdown image syntax.
  return text ? new vscode.MarkdownString().appendText(text) : undefined;
}

function item(entry, kind, range, hasParen) {
  const result = new vscode.CompletionItem(entry.name, kind);
  result.range = range;
  result.detail = entry.detail;
  result.documentation = markdown(entry.documentation);
  if (entry.parameters && !hasParen) {
    const snippet = new vscode.SnippetString().appendText(`${entry.name}(`);
    entry.parameters.forEach((_, i) => {
      if (i) snippet.appendText(', ');
      snippet.appendTabstop(i + 1);
    });
    result.insertText = snippet.appendText(')').appendTabstop(0);
  }
  return result;
}

function prefix(doc, position) {
  return lex(doc.getText(new vscode.Range(new vscode.Position(0, 0), position)));
}

const kinds = {
  function: [vscode.SymbolKind.Function, vscode.CompletionItemKind.Function],
  parameter: [vscode.SymbolKind.Variable, vscode.CompletionItemKind.Variable],
  local: [vscode.SymbolKind.Variable, vscode.CompletionItemKind.Variable],
};

class Model {
  constructor(doc, data) {
    this.doc = doc;
    this.symbols = (data?.symbols ?? []).map(entry => {
      const start = fromSite(doc, entry.site);
      if (!start || !kinds[entry.kind] || typeof entry.name !== 'string') return undefined;
      const nameRange = new vscode.Range(start, start.translate(0, entry.name.length));
      const end = fromSite(doc, entry.end);
      return { ...entry, nameRange, range: end && end.isAfter(nameRange.end) ? new vscode.Range(start, end) : nameRange,
        // During recovery an exclusive scope limit may deliberately sit past the EOF caret.
        from: fromSite(doc, entry.visibleFrom), until: fromSite(doc, entry.visibleUntil, false), uses: [] };
    });
    this.bySite = new Map();
    this.functions = new Map();
    for (const entry of this.symbols) {
      if (!entry) continue;
      this.bySite.set(doc.offsetAt(entry.nameRange.start), entry);
      if (entry.kind === 'function') this.functions.set(entry.name, this.functions.has(entry.name) ? undefined : entry);
    }
    for (const reference of data?.references ?? []) {
      const entry = this.symbols[reference.symbol];
      const start = fromSite(doc, reference.site);
      if (!entry || !start) continue;
      entry.uses.push(new vscode.Range(start, start.translate(0, entry.name.length)));
      this.bySite.set(doc.offsetAt(start), entry);
    }
  }

  visible(position) {
    return this.symbols.filter(entry => entry?.from?.isBeforeOrEqual(position) && entry.until?.isAfter(position))
      .sort((a, b) => b.from.compareTo(a.from));
  }

  processReceiver(token) {
    const resolved = this.bySite.get(token.start) ?? this.visible(this.doc.positionAt(token.start)).find(entry => entry.name === token.text);
    return resolved?.kind !== 'function' && /:\s*CurrentProcess$/.test(resolved?.detail ?? '');
  }
}

async function completion(doc, position, getModel) {
  if (doc.offsetAt(position) > maxInput) return [];
  const line = doc.lineAt(position.line).text;
  const comment = line.indexOf('//');
  if (comment >= 0 && position.character >= comment) return [];
  const word = codeWord(doc, position) ?? new vscode.Range(position, position);
  const range = { inserting: new vscode.Range(word.start, position), replacing: word };
  const tokens = prefix(doc, word.start);
  const context = completionContext(tokens);
  const lookaheadEnd = doc.positionAt(doc.offsetAt(word.end) + maxInput);
  const suffix = doc.getText(new vscode.Range(word.end, lookaheadEnd));
  const trivia = /^(?:[\t\n\r\f\v ]|\/\/[^\n]*)*/.exec(suffix)[0];
  const hasParen = suffix[trivia.length] === '(';
  const keyword = name => item({ name }, vscode.CompletionItemKind.Keyword, range);
  const type = ([name, documentation]) => item({ name, documentation }, vscode.CompletionItemKind.Class, range);
  if (context === 'top') return [keyword('function')];
  if (context === 'type') return [...types].map(type);
  if (context === 'none') return [];
  if (context === 'member') {
    const dot = tokens.length - 1;
    const staticMembers = members(tokens, dot, () => false);
    const model = staticMembers.length ? undefined : await getModel();
    const entries = model ? members(tokens, dot, token => model.processReceiver(token)) : staticMembers;
    return entries.map(entry => item(entry, entry.parameters ? vscode.CompletionItemKind.Method : vscode.CompletionItemKind.Constant, range, hasParen));
  }
  const result = context === 'statement' ? ['if', 'return'].map(keyword) : [...types].slice(0, 2).map(type);
  const model = await getModel();
  if (!model) return result;
  const names = new Set();
  const add = entry => {
    if (!entry || names.has(entry.name)) return;
    names.add(entry.name);
    result.push(item(entry, kinds[entry.kind][1], range, hasParen));
  };
  if (!hasParen) for (const entry of model.visible(position)) add(entry);
  if (context === 'expression') {
    // Call names and bindings are resolved independently by the compiler.
    for (const entry of model.functions.values()) {
      if (entry) result.push(item(entry, kinds.function[1], range, hasParen));
    }
  }
  return result;
}

async function hover(doc, position, getModel) {
  if (doc.offsetAt(position) > maxInput) return undefined;
  const range = codeWord(doc, position);
  if (!range) return undefined;
  const name = doc.getText(range);
  const tokens = prefix(doc, range.start);
  const dot = tokens.length - 1;
  let entry;
  if (tokens[dot]?.text === '.') {
    entry = members(tokens, dot, () => false).find(member => member.name === name);
    if (!entry) {
      const model = await getModel();
      entry = model && members(tokens, dot, token => model.processReceiver(token)).find(member => member.name === name);
    }
  } else if (types.has(name)) entry = { name, documentation: types.get(name) };
  else entry = (await getModel())?.bySite.get(doc.offsetAt(range.start));
  if (!entry) return undefined;
  const contents = [new vscode.MarkdownString().appendCodeblock(entry.detail ?? entry.name, 'oak')];
  if (entry.documentation) contents.push(markdown(entry.documentation));
  return new vscode.Hover(contents, range);
}

function outline(model) {
  const result = [];
  let parent;
  const ordered = model.symbols.filter(Boolean).sort((a, b) => a.range.start.compareTo(b.range.start));
  for (const entry of ordered) {
    const symbol = new vscode.DocumentSymbol(entry.name, entry.detail ?? '', kinds[entry.kind][0], entry.range, entry.nameRange);
    if (entry.kind === 'function') {
      result.push(symbol);
      parent = symbol;
    } else if (parent?.range.contains(entry.range)) parent.children.push(symbol);
    else result.push(symbol);
  }
  return result;
}

async function signatureHelp(doc, position, getModel) {
  if (doc.offsetAt(position) > maxInput) return undefined;
  if (doc.lineAt(position.line).text.slice(0, position.character).includes('//')) return undefined;
  const tokens = prefix(doc, position);
  let closing = 0;
  let index = 0;
  for (let i = tokens.length - 1; i >= 0; i--) {
    const text = tokens[i].text;
    if (['{', '}', ';'].includes(text)) break;
    if (text === ')') closing++;
    if (text === ',' && !closing) index++;
    if (text !== '(') continue;
    if (closing > 0) {
      closing--;
      continue;
    }
    const callee = tokens[i - 1];
    if (!callee || callee.text === 'if' || tokens[i - 2]?.text === 'function') return undefined;
    const model = await getModel();
    if (!model) return undefined;
    let entry;
    if (tokens[i - 2]?.text === '.') entry = members(tokens, i - 2, token => model.processReceiver(token)).find(member => member.name === callee.text);
    else {
      entry = model.bySite.get(callee.start);
      if (!entry && completionContext(tokens.slice(0, i - 1)) === 'expression') entry = model.functions.get(callee.text);
      if (entry?.kind !== 'function') return undefined;
    }
    if (!entry?.detail || !Array.isArray(entry.parameters) || index >= Math.max(1, entry.parameters.length)) return undefined;
    const signature = new vscode.SignatureInformation(entry.detail, markdown(entry.documentation));
    signature.parameters = entry.parameters.map(label => new vscode.ParameterInformation(label));
    return { signatures: [signature], activeSignature: 0, activeParameter: index };
  }
  return undefined;
}

exports.activate = function activate(context) {
  const analysis = new Analysis(context.extensionPath);
  const models = new WeakMap();
  const getter = (doc, token) => {
    const version = doc.version;
    return async () => {
      if (token.isCancellationRequested || doc.version !== version) return undefined;
      const data = await analysis.request(doc);
      if (!data || token.isCancellationRequested || doc.isClosed || doc.version !== version) return undefined;
      if (!models.has(data)) models.set(data, new Model(doc, data));
      return models.get(data);
    };
  };
  const symbolAt = async (doc, position, token) => {
    const word = codeWord(doc, position);
    return word && (await getter(doc, token)())?.bySite.get(doc.offsetAt(word.start));
  };
  const languages = vscode.languages;
  context.subscriptions.push(analysis,
    languages.registerCompletionItemProvider(selector, { provideCompletionItems: (doc, position, token) => completion(doc, position, getter(doc, token)) }, '.', ':', '>'),
    languages.registerHoverProvider(selector, { provideHover: (doc, position, token) => hover(doc, position, getter(doc, token)) }),
    languages.registerDefinitionProvider(selector, { async provideDefinition(doc, position, token) {
      const entry = await symbolAt(doc, position, token);
      return entry && new vscode.Location(doc.uri, entry.nameRange);
    } }),
    languages.registerReferenceProvider(selector, { async provideReferences(doc, position, options, token) {
      const entry = await symbolAt(doc, position, token);
      if (!entry) return [];
      const ranges = options.includeDeclaration ? [entry.nameRange, ...entry.uses] : entry.uses;
      return ranges.map(range => new vscode.Location(doc.uri, range));
    } }),
    languages.registerDocumentSymbolProvider(selector, { async provideDocumentSymbols(doc, token) {
      const model = await getter(doc, token)();
      return model ? outline(model) : [];
    } }),
    languages.registerInlayHintsProvider(selector, { async provideInlayHints(doc, range, token) {
      const model = await getter(doc, token)();
      if (!model) return [];
      const hints = [];
      for (const entry of model.symbols) {
        if (entry?.kind !== 'local' || !entry.inferred || !range.contains(entry.nameRange.end)) continue;
        const type = /^\w+: (.+)$/.exec(entry.detail ?? '')?.[1];
        if (!type) continue;
        const hint = new vscode.InlayHint(entry.nameRange.end, `: ${type}`, vscode.InlayHintKind.Type);
        hint.paddingRight = true;
        hints.push(hint);
      }
      return hints;
    } }),
    languages.registerSignatureHelpProvider(selector, { provideSignatureHelp: (doc, position, token) => signatureHelp(doc, position, getter(doc, token)) }, '(', ','),
    vscode.workspace.onDidOpenTextDocument(doc => analysis.schedule(doc)),
    vscode.workspace.onDidChangeTextDocument(event => {
      if (event.contentChanges.length) analysis.schedule(event.document);
    }),
    vscode.workspace.onDidCloseTextDocument(doc => analysis.close(doc)));
  vscode.workspace.textDocuments.forEach(doc => analysis.schedule(doc));
};

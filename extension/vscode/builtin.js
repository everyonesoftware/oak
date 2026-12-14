'use strict';

const identifier = /^[A-Za-z_][A-Za-z0-9_]*$/;
const types = new Map([
  ['Int32', 'A signed 32-bit integer.'],
  ['Int64', 'A signed 64-bit integer.'],
  ['CurrentProcess', 'The current process capability passed to the console entry point.'],
]);
const limits = new Map([
  ['Int32', ['-2147483648', '2147483647']],
  ['Int64', ['-9223372036854775808', '9223372036854775807']],
]);
const output = { name: 'getOutputStream', detail: 'CurrentProcess.getOutputStream()', documentation: 'Gets the current process’s standard output stream. Chain `.writeLine(value)` to write an integer.', parameters: [] };
const write = { name: 'writeLine', detail: 'writeLine(value: Int32)', documentation: 'Writes an Int32 followed by a newline to standard output.', parameters: ['value: Int32'] };

// Tokenize just for editor context; the compiler owns declarations, scopes, and types.
function lex(text) {
  const result = [];
  for (const match of text.matchAll(/\/\/[^\n]*|[A-Za-z_][A-Za-z0-9_]*|[0-9]+|->|:=|<=|>=|==|!=|\|\||&&|[^\t\n\r\f\v ]/gu)) {
    if (!match[0].startsWith('//')) result.push({ text: match[0], start: match.index, end: match.index + match[0].length });
  }
  return result;
}

function members(tokens, dot, isProcess) {
  const receiver = tokens[dot - 1];
  if (!receiver || tokens[dot - 2]?.text === '.') return [];
  if (limits.has(receiver.text)) {
    return ['min', 'max'].map((name, i) => ({ name, detail: `${receiver.text}.${name}: ${receiver.text}`, documentation: `The ${i ? 'largest' : 'smallest'} ${receiver.text} value (${limits.get(receiver.text)[i]}).` }));
  }
  if (isProcess(receiver)) return [output];
  const chain = tokens.slice(Math.max(0, dot - 5), dot);
  if (chain.length === 5 && isProcess(chain[0]) && chain.slice(1).map(t => t.text).join('') === '.getOutputStream()') return [write];
  return [];
}

function completionContext(tokens) {
  const last = tokens[tokens.length - 1]?.text;
  if (last === '.') return 'member';
  let depth = 0;
  let start = 0;
  for (let i = 0; i < tokens.length; i++) {
    const text = tokens[i].text;
    if (text === '{') depth++;
    if (text === '}') depth = Math.max(0, depth - 1);
    if (text === '{' || text === '}' || text === ';' || (depth === 0 && text === 'function')) start = i + (text === 'function' ? 0 : 1);
  }
  const statement = tokens.slice(start);
  if (!depth) {
    if (statement[0]?.text === 'function') return last === ':' || last === '->' ? 'type' : 'none';
    return 'top';
  }
  if (last === ':' && statement.length === 2 && identifier.test(statement[0].text)) return 'type';
  if (statement.length === 0) return 'statement';
  if (statement[0].text === 'if' || last === '(' || last === ',') return 'atom';
  if (last === 'return' || last === '=' || last === ':=') return 'expression';
  return 'none';
}

module.exports = { identifier, types, lex, members, completionContext };

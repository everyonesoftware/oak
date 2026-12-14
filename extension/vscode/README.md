# Oak for Visual Studio Code

Language support for `.oak` files. Oak’s Windows-first language slice is experimental; the syntax and editor protocol can change.

- Syntax highlighting, line comments, matching braces and parentheses, indentation-based folding, and snippets.
- Contextual completion for keywords, built-in types, integer bounds, and the console output chain. On Windows x64, completion also uses compiler-resolved functions and in-scope bindings.
- On Windows x64: diagnostics for unsaved edits, definitions and references within the current document, a document outline, inferred local type hints, signature help, and hover for types and `///` documentation comments.

```oak
/// Return the supplied integer unchanged.
function identity(value: Int32) -> Int32 {
    return value;
}

function main(process: CurrentProcess) -> Int32 {
    answer := identity(42);
    process.getOutputStream().writeLine(answer);
    return 0;
}
```

Requires VS Code 1.65 or newer. The Windows x64 extension host uses only the bundled `bin/oak.exe` to analyze the current document over UTF-8 standard input. It does not build or execute Oak source, search for a compiler on `PATH`, or read workspace settings to select a command. The same behavior applies in Restricted Mode. Other hosts get syntax support and lexical completion without launching a compiler. Rename and cross-file navigation are not provided.

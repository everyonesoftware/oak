# Windows-first language slice

The Rust front end owns name resolution, type checking and conditions. It lowers accepted programs to typed IR with explicit conversions. C emission consumes the IR, not syntax or proof state. The build driver invokes a C toolchain; the executable contains its own Oak runtime support.

The initial grammar is experimental. It supports top-level `function` definitions, typed parameters and initialized locals, return statements, integer comparisons and `&&`/`||` in `if` statements, and direct function calls. The console entry point is `function main(process: CurrentProcess) -> Int32`. Its current output API is `process.getOutputStream().writeLine(value)` for `Int32` values. Return values are process exit codes. Stdout failures produce a host error (exit code 2); typed I/O outcomes are not part of this slice.

Parameters use `name: Type`; function return types still use `-> Type`. Declare a local with `name: Type = expression;` or let Oak infer the local's type with `name := expression;`. Both forms create a new binding and require an initializer. The older type-first syntax is not accepted.

An inferred local has the type of its initializer, not the smallest type that could hold the value. If `value` is `Int64`, `copy := value;` is `Int64` even when a condition proves it fits in `Int32`. Use `narrowed: Int32 = value;` to request the conversion; Oak rejects it unless proven exact. Oak can retain range facts about `copy` and use them to prove a later conversion without changing `copy`'s type. Integer literals use `Int32` when they fit, otherwise `Int64`.

Numeric values use signed `Int32` and `Int64`. Literals have exact ranges. Initialized locals and parameters are not reassignable in this slice; this doesn't settle future declaration or mutability syntax. The checker narrows ranges from comparisons against constants. It can use the false path of an early-return guard (`if (value < Int32.min || value > Int32.max) { return 1; }`). It conservatively retains no new facts after a branch that can continue. It rejects an implicit conversion unless the possible range fits. It does not specialize functions based on callers.

The VS Code extension uses `oak editor` to analyze the current buffer without building or running it. Editor queries are single-file like the compiler; the JSON command is an internal interface, not a stable Language Server Protocol endpoint.

Not in this slice: arithmetic and its overflow policy, user-defined types, async, multi-file modules, an interpreter, and additional targets. In particular, the documented source syntax is not a stable compatibility promise.

# Windows-first language slice

The Rust front end owns name resolution, type checking and conditions. It lowers accepted programs to typed IR with explicit conversions. C emission consumes the IR, not syntax or proof state. The build driver invokes a C toolchain; the executable contains its own Oak runtime support.

The initial grammar is experimental. It supports top-level `function` definitions, typed parameters and initialized locals, return statements, integer comparisons and `&&`/`||` in `if` statements, and direct function calls. The console entry point is `function main(CurrentProcess process) -> Int32`. Its current output API is `process.getOutputStream().writeLine(value)` for `Int32` values. Return values are process exit codes. Stdout failures produce a host error (exit code 2); typed I/O outcomes are not part of this slice.

Numeric values use signed `Int32` and `Int64`. Literals have exact ranges. Initialized locals and parameters are not reassignable in this slice; this doesn't settle future declaration or mutability syntax. The checker narrows ranges from comparisons against constants. It can use the false path of an early-return guard (`if (value < Int32.min || value > Int32.max) { return 1; }`). It conservatively retains no new facts after a branch that can continue. It rejects an implicit conversion unless the possible range fits. It does not specialize functions based on callers.

Not in this slice: arithmetic and its overflow policy, user-defined types, async, a language server, an interpreter, and additional targets. In particular, the documented source syntax is not a stable compatibility promise.

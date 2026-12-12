# Oak development

- `src/syntax.rs`: lexer, parser and source AST. `src/check.rs`: name resolution, type and condition checking. `src/ir.rs`: typed operations consumed by execution backends.
- `src/c.rs` emits C from checked IR; it must not infer conditions or invent conversions. `src/runtime/console.c` owns host I/O. `src/main.rs` handles build orchestration and does not define language semantics.
- `tests/checker.rs` tests portable checking and `tests/windows.rs` builds and executes real Windows artifacts. Check with `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --locked` on Windows x64 with MinGW-w64 GCC on PATH.
- Mark experimental grammar in `docs/windows-first.md`. Do not extrapolate permanent language syntax from the first slice or add a second implementation of the checker for another target.

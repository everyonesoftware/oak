# Oak

Oak's first compiler builds small Windows x64 console programs. It checks types and conditions in Rust, then emits C from typed intermediate code. The generated executable does not need Oak, a C toolchain, or app-shipped DLLs to run.

## Try it on Windows

| Platform | Compiler download |
| --- | --- |
| Windows x64 | [Latest GitHub release](https://github.com/everyonesoftware/oak/releases/latest) |

Download the compiler `.exe` and put a Windows x64 MinGW-w64 GCC on `PATH`. Run `oak-<version>-windows-x64.exe --version` to check the compiler. The compiler needs GCC to build Oak programs; the programs it builds don't need GCC or Rust to run.

### Build from source

Install Rust/Cargo and GCC. With Rust's `x86_64-pc-windows-gnu` toolchain and a standalone GCC distribution that lacks Rust's expected unwind library, use Rust's bundled linker libraries (`$env:RUSTFLAGS = '-C link-self-contained=yes'` in PowerShell).

```powershell
cargo build --locked
.\target\debug\oak.exe build examples\guarded.oak -o guarded.exe
.\guarded.exe
```

`oak check` reads source from stdin and prints diagnostics for editors: the first error, or each place an `unproven` block checks at runtime. Each line holds the severity, line, column and message, separated by tabs. With `--hover` it also reports the type and proven range of values.

It prints `42` and exits with code `0`. The guard in `examples/guarded.oak` proves the value fits in `Int32`. Remove the guard and compilation rejects the narrowing with a file, line, and column. Try passing `2147483648` to `report`: that program compiles, but when run it takes the early exit with code `1` and prints nothing.

Run `cargo test --locked` on Windows with GCC on `PATH` for front-end and native build/run tests. The native smoke test moves the executable to an otherwise empty folder, removes its source, and launches it without `PATH`. Windows system DLLs are not bundled.

See [the Windows-first language slice](docs/windows-first.md) for scope and semantics. Interpretation, browser output, and Android packaging are not implemented.

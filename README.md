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

It prints `42` and exits with code `0`. The guard in `examples/guarded.oak` proves the value fits in `Int32`. Remove the guard and compilation rejects the narrowing with a file, line, and column. Try passing `2147483648` to `report`: that program compiles, but when run it takes the early exit with code `1` and prints nothing.

Run `cargo test --locked` on Windows with GCC on `PATH` for front-end and native build/run tests. The native smoke test moves the executable to an otherwise empty folder, removes its source, and launches it without `PATH`. Windows system DLLs are not bundled.

## VS Code

The [Oak extension](extension/vscode/README.md) lives in this repository. The Windows x64 VSIX bundles Oak for editor analysis, so editing does not require Rust, GCC, or a separate Oak install. Oak currently checks one source file at a time; navigation and references follow that same boundary.

For releases that include the extension, download `oak-<version>-win32-x64.vsix` alongside the compiler in the GitHub release's **Assets**, then use **Extensions: Install from VSIX…** in VS Code. Older compiler-only releases are unchanged.

To build a local VSIX, use the same Windows toolchain as above, Node.js 22 or later, and PowerShell 7:

```powershell
cargo build --locked --release
./scripts/package-vscode.ps1 -Compiler target/release/oak.exe -Version 0.1.0
code --install-extension dist/oak-0.1.0-win32-x64.vsix
```

`0.1.0` is the Cargo development version; for a versioned compiler build, pass the version reported by `oak --version`. To exercise the providers using the installed VSIX in an isolated VS Code profile, run `node scripts/test-vscode.cjs <path-to-Code.exe> <path-to-vsix>`.

See [the Windows-first language slice](docs/windows-first.md) for scope and semantics. Interpretation, browser output, and Android packaging are not implemented.

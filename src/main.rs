use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "Usage: oak build <source.oak> [-o <app.exe>]\n       oak check [--hover]   (reads source from stdin)\n       oak --version";
const VERSION: &str = match option_env!("OAK_RELEASE_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

fn main() -> ExitCode {
    match run(env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("oak: {error}");
            ExitCode::FAILURE
        }
    }
}
fn run(args: Vec<OsString>) -> Result<(), String> {
    let (input, output) = match args.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("oak {VERSION}");
            return Ok(());
        }
        [command] if command == "check" => return check(false),
        [command, flag] if command == "check" && flag == "--hover" => return check(true),
        [command, input] if command == "build" => {
            let input = Path::new(input);
            (input, input.with_extension("exe"))
        }
        [command, input, flag, output] if command == "build" && flag == "-o" => {
            (Path::new(input), PathBuf::from(output))
        }
        _ => return Err(USAGE.into()),
    };
    if !extension(input, "oak") || !extension(&output, "exe") {
        return Err("expected a .oak source and a .exe output path".into());
    }
    let source =
        fs::read_to_string(input).map_err(|error| format!("{}: {error}", input.display()))?;
    // Only the file name goes into the program, not the directories on this machine.
    let name = input.file_name().unwrap_or_default().to_string_lossy();
    let c = oak::compile_named_to_c(&source, &name)
        .map_err(|error| format!("{}:{error}", input.display()))?;
    build_windows(&c, &output)
}
/// One line per diagnostic: severity, line, column and message, separated by tabs. With
/// `hover`, also a line for each known value: "hover", line, column, title and detail.
fn check(hover: bool) -> Result<(), String> {
    let source = io::read_to_string(io::stdin()).map_err(|error| format!("read stdin: {error}"))?;
    let mut stdout = io::stdout().lock();
    let (diagnostics, notes) = oak::diagnose(&source);
    let write_error = |error| format!("write stdout: {error}");
    for found in diagnostics {
        let severity = if found.error { "error" } else { "warning" };
        let site = found.site;
        writeln!(
            stdout,
            "{severity}\t{}\t{}\t{}",
            site.line, site.column, found.message
        )
        .map_err(write_error)?;
    }
    for note in notes.iter().filter(|_| hover) {
        let site = note.site;
        writeln!(
            stdout,
            "hover\t{}\t{}\t{}\t{}",
            site.line, site.column, note.title, note.detail
        )
        .map_err(write_error)?;
    }
    Ok(())
}
fn extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}
fn build_windows(c: &str, output: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("the first Oak backend builds on Windows only".into());
    }
    let gcc = env::var_os("PATH")
        .into_iter()
        .flat_map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .map(|path| path.join("gcc.exe"))
        .find(|path| path.is_file())
        .ok_or("Windows x64 GCC not found. Put a MinGW-w64 GCC bin directory on PATH.")?;
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent =
        std::path::absolute(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let build = BuildDirectory::create(&parent)
        .map_err(|error| format!("{}: {error}", parent.display()))?;
    fs::write(build.0.join("oak.c"), c).map_err(|error| format!("write generated C: {error}"))?;
    let result = Command::new(&gcc)
        .current_dir(&build.0)
        .args([
            "-std=c11",
            "-O2",
            // C may assume a quiet loop ends. Oak makes no such assumption.
            "-fno-finite-loops",
            "-static",
            "-s",
            "-Werror=return-type",
            "oak.c",
            "-o",
            "app.exe",
        ])
        .output()
        .map_err(|error| format!("cannot launch {}: {error}", gcc.display()))?;
    if !result.status.success() {
        return Err(format!(
            "C toolchain failed ({}):\n{}",
            result.status,
            String::from_utf8_lossy(&result.stderr).trim_end()
        ));
    }
    fs::rename(build.0.join("app.exe"), output)
        .map_err(|error| format!("{}: {error}", output.display()))
}

struct BuildDirectory(PathBuf);
impl BuildDirectory {
    fn create(parent: &Path) -> io::Result<Self> {
        for number in 0..100 {
            let path = parent.join(format!(".oak-build-{}-{number}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not reserve an Oak build directory",
        ))
    }
}
impl Drop for BuildDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

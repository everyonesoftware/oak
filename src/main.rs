use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str =
    "Usage: oak build <source.oak> [-o <app.exe>]\n       oak editor\n       oak --version";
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
        [command] if command == "editor" => {
            let mut source = String::new();
            io::stdin()
                .lock()
                .read_to_string(&mut source)
                .map_err(|error| format!("read editor input: {error}"))?;
            let mut stdout = io::BufWriter::new(io::stdout().lock());
            serde_json::to_writer(&mut stdout, &oak::editor::analyze(&source))
                .map_err(|error| format!("write editor output: {error}"))?;
            return stdout
                .write_all(b"\n")
                .and_then(|()| stdout.flush())
                .map_err(|error| format!("write editor output: {error}"));
        }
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
    let c = oak::compile_to_c(&source).map_err(|error| format!("{}:{error}", input.display()))?;
    build_windows(&c, &output)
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

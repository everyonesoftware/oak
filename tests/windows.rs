#![cfg(windows)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const GUARDED: &str = include_str!("../examples/guarded.oak");
const GUARD: &str = "    if (value < Int32.min || value > Int32.max) {\n        return 1;\n    }\n";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Case(PathBuf);
impl Case {
    fn new() -> Self {
        loop {
            let path = std::env::temp_dir().join(format!(
                "oak test {} {}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn build(&self, source: &str) -> Output {
        fs::write(self.0.join("sample.oak"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_oak"))
            .current_dir(&self.0)
            .args(["build", "sample.oak", "-o", "app.exe"])
            .output()
            .unwrap()
    }
    fn build_and_run(&self, source: &str) -> Output {
        let build = self.build(source);
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let alone = self.0.join("alone");
        fs::create_dir(&alone).unwrap();
        let exe = alone.join("app.exe");
        fs::rename(self.0.join("app.exe"), &exe).unwrap();
        fs::remove_file(self.0.join("sample.oak")).unwrap();
        assert_eq!(fs::read_dir(&alone).unwrap().count(), 1);
        Command::new(exe)
            .current_dir(alone)
            .env_remove("PATH")
            .output()
            .unwrap()
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn guarded_program_builds_and_runs_without_sidecars() {
    let run = Case::new().build_and_run(GUARDED);
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "42\n"
    );
    assert!(run.stderr.is_empty());
}

#[test]
fn removing_guard_rejects_implicit_narrowing() {
    let case = Case::new();
    assert!(GUARDED.contains(GUARD));
    let output = case.build(&GUARDED.replacen(GUARD, "", 1));
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("sample.oak:2:22:"), "{error}");
    assert!(
        error.contains("cannot prove Int64 fits in Int32"),
        "{error}"
    );
    assert!(!case.0.join("app.exe").exists());
}

#[test]
fn outside_range_takes_early_return() {
    for value in ["2147483648", "-2147483649", "-9223372036854775808"] {
        let run = Case::new().build_and_run(&GUARDED.replace("42", value));
        assert_eq!(run.status.code(), Some(1));
        assert!(run.stdout.is_empty());
    }
}

#[test]
fn representable_endpoints_write_exact_values() {
    for value in ["2147483647", "-2147483648"] {
        let run = Case::new().build_and_run(&GUARDED.replace("42", value));
        assert_eq!(run.status.code(), Some(0));
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), value);
    }
}

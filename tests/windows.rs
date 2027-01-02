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
    assert!(error.contains("sample.oak:2:23:"), "{error}");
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

#[test]
fn arithmetic_computes_exact_values_in_left_to_right_order() {
    let run = Case::new().build_and_run(
        "function show(process: CurrentProcess, value: Int32) -> Int32 {
            process.getOutputStream().writeLine(value);
            return value;
        }
        function wide(a: Int32, b: Int32) -> Int64 { return a * b; }
        function pair(a: Int32, b: Int64) -> Int32 { return 0; }
        function main(process: CurrentProcess) -> Int32 {
            total: Int64 = show(process, 1) + show(process, 2) * show(process, 3);
            ignored := pair(show(process, 4), show(process, 5) + show(process, 6));
            if (show(process, 7) < show(process, 8)) {
                process.getOutputStream().writeLine((10 - 2 - 3) * 2);
            }
            if (wide(Int32.max, Int32.max) == 4611686014132420609) {
                process.getOutputStream().writeLine(9);
            }
            return 0;
        }",
    );
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "1\n2\n3\n4\n5\n6\n7\n8\n10\n9\n"
    );
}

#[test]
fn unproven_checks_pass_values_that_fit() {
    let run = Case::new().build_and_run(
        "function add(process: CurrentProcess, a: Int32, b: Int32) -> Int32 {
            unproven {
                sum := a + b;
                process.getOutputStream().writeLine(sum);
                return 0;
            }
        }
        function main(process: CurrentProcess) -> Int32 {
            return add(process, 2147483600, 47);
        }",
    );
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        "2147483647"
    );
}

#[test]
fn failed_checks_stop_the_program_in_evaluation_order() {
    for (expression, problem) in [
        ("big + 1", "`+` overflows Int64"),
        ("0 - big - 2", "`-` overflows Int64"),
        ("big * 2", "`*` overflows Int64"),
        ("show(process, 2) + big", "`+` overflows Int64"),
        (
            "narrow(big) + show(process, 9)",
            "value does not fit in Int32",
        ),
    ] {
        let run = Case::new().build_and_run(&format!(
            "function show(process: CurrentProcess, value: Int32) -> Int32 {{
                process.getOutputStream().writeLine(value);
                return value;
            }}
            function narrow(value: Int64) -> Int32 {{ unproven {{ return value; }} }}
            function get() -> Int64 {{ return Int64.max; }}
            function main(process: CurrentProcess) -> Int32 {{
                big := get();
                first := show(process, 1);
                unproven {{ result: Int64 = {expression}; }}
                last := show(process, 3);
                return 0;
            }}"
        ));
        assert_eq!(run.status.code(), Some(3), "{expression}");
        let expected = if expression.starts_with("show") {
            "1\n2\n"
        } else {
            "1\n"
        };
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
            expected,
            "{expression}"
        );
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(error.starts_with("oak: sample.oak:"), "{error}");
        assert!(error.contains(problem), "{error}");
    }
}

#[test]
fn loops_run_and_update_mutable_locals() {
    let run = Case::new().build_and_run(
        "function main(process: CurrentProcess) -> Int32 {
            mutable total: Int64 = 0;
            mutable i := 0;
            while (i < 5) {
                mutable j := 0;
                while (j < i) {
                    if (total > 1000) { return 1; }
                    total = total + i;
                    j = j + 1;
                }
                i = i + 1;
            }
            unproven { narrowed: Int32 = total; process.getOutputStream().writeLine(narrowed); }
            process.getOutputStream().writeLine(i);
            return 0;
        }",
    );
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "30\n5\n"
    );
}

#[test]
fn a_loop_that_never_ends_is_not_optimized_away() {
    let case = Case::new();
    let build = case.build(
        "function main(process: CurrentProcess) -> Int32 {
            mutable i := 0;
            while (i < 10) { i = i * 1; }
            return 0;
        }",
    );
    assert!(build.status.success());
    let mut child = Command::new(case.0.join("app.exe")).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let finished = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert!(finished.is_none(), "{finished:?}");
}

#[test]
fn division_rounds_toward_zero_and_handles_the_smallest_value() {
    let run = Case::new().build_and_run(
        "function show(process: CurrentProcess, value: Int32) -> Int32 {
            process.getOutputStream().writeLine(value);
            return value;
        }
        function low() -> Int64 { return Int64.min; }
        function negative() -> Int64 { return 0 - 1; }
        function main(process: CurrentProcess) -> Int32 {
            a := show(process, (0 - 7) / 2);
            b := show(process, (0 - 7) % 2);
            c := show(process, 7 / (0 - 2));
            d := show(process, 7 % (0 - 2));
            big := low();
            by := negative();
            if (by == 0) { return 1; }
            rest := big % by;
            if (rest != 0) { return 1; }
            unproven { checked: Int32 = big % by; e := show(process, checked); }
            return 0;
        }",
    );
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "-3\n-1\n-3\n1\n0\n"
    );
}

#[test]
fn failed_division_checks_stop_the_program() {
    for (expression, problem) in [
        ("big / zero", "`/` by zero"),
        ("big % zero", "`%` by zero"),
        ("big / negative", "`/` overflows Int64"),
    ] {
        let run = Case::new().build_and_run(&format!(
            "function low() -> Int64 {{ return Int64.min; }}
            function none() -> Int64 {{ return 0; }}
            function minus() -> Int64 {{ return 0 - 1; }}
            function main(process: CurrentProcess) -> Int32 {{
                big := low();
                zero := none();
                negative := minus();
                unproven {{ result := {expression}; }}
                return 0;
            }}"
        ));
        assert_eq!(run.status.code(), Some(3), "{expression}");
        let error = String::from_utf8_lossy(&run.stderr);
        assert!(error.contains(problem), "{error}");
    }
}

use std::io::Write;
use std::process::{Command, Stdio};

fn check(source: &str) -> String {
    run(&["check"], source)
}
fn run(args: &[&str], source: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oak"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}

const MAIN: &str = "function main(process: CurrentProcess) -> Int32 { return 0; }";

#[test]
fn a_proven_program_has_nothing_to_report() {
    assert_eq!(check(MAIN), "");
}

#[test]
fn an_error_has_its_position() {
    let source = format!("{MAIN}\nfunction f(a: Int32) -> Int32 {{\n    return a + 1;\n}}");
    assert_eq!(
        check(&source),
        "error\t3\t14\tcannot prove the result fits in Int32\n"
    );
}

#[test]
fn runtime_checks_are_warnings() {
    let source = format!(
        "{MAIN}\nfunction f(a: Int64) -> Int32 {{\n    unproven {{\n        return a + 1;\n    }}\n}}"
    );
    assert_eq!(
        check(&source),
        "warning\t4\t18\tchecked at runtime: the value might not fit in Int32\n\
         warning\t4\t18\tchecked at runtime: `+` might overflow Int64\n"
    );
}

#[test]
fn hover_shows_the_range_at_each_use_even_when_proof_fails() {
    let source = "function f(a: Int32) -> Int32 {
    if (a > 100) { return 0; }
    b := a + 1;
    return a * a;
}
function main(process: CurrentProcess) -> Int32 { return 0; }";
    let report = run(&["check", "--hover"], source);
    for line in [
        "hover\t1\t12\ta: Int32\tRange: Int32.min to Int32.max",
        "hover\t3\t10\ta: Int32\tRange: Int32.min to 100",
        "hover\t3\t12\tResult of `+`\tRange: -2147483647 to 101",
        "hover\t3\t5\tb: Int32\tRange: -2147483647 to 101",
    ] {
        assert!(report.contains(line), "{line}\n{report}");
    }
    assert!(report.starts_with("error\t4\t"), "{report}");
    assert!(report.contains("Result of `*`"), "{report}");
}

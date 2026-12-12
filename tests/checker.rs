use oak::compile_to_c;

const GUARDED: &str = include_str!("../examples/guarded.oak");
const GUARD: &str = "    if (value < Int32.min || value > Int32.max) {\n        return 1;\n    }\n";

#[test]
fn incomplete_guards_and_nonexiting_guards_do_not_prove_narrowing() {
    for guard in [
        "if (value < Int32.min) { return 1; }",
        "if (value < Int32.min || value > Int32.max) { marker: Int32 = 1; }",
        "if (value < Int32.min && value > Int32.max) { return 1; }",
        "if (value < Int32.min || value >= Int64.max) { return 1; }",
    ] {
        let error = compile_to_c(&GUARDED.replace(GUARD, guard)).unwrap_err();
        assert_eq!(error.message, "cannot prove Int64 fits in Int32", "{guard}");
    }
}

#[test]
fn conjunction_proves_narrowing_only_on_the_taken_path() {
    let inside = GUARDED.replace(GUARD,
        "if (Int32.min <= value && Int32.max >= value) { narrowed: Int32 = value; return narrowed; } return 1;");
    let outside = inside.replace("return narrowed; } return 1;", "return narrowed; }");
    assert!(compile_to_c(&outside)
        .unwrap_err()
        .message
        .contains("cannot prove"));
    let inside = inside.replace("    narrowed: Int32 = value;\n    process.getOutputStream().writeLine(narrowed);\n    return 0;\n", "");
    assert!(compile_to_c(&inside).is_ok());
}

#[test]
fn numeric_conditions_are_not_truthy() {
    let error = compile_to_c(&GUARDED.replace("value < Int32.min || value > Int32.max", "value"))
        .unwrap_err();
    assert!(error.message.contains("if requires a Boolean condition"));
}

#[test]
fn process_capability_cannot_be_forged_from_an_integer() {
    let error =
        compile_to_c(&GUARDED.replace("report(process, number)", "report(0, number)")).unwrap_err();
    assert_eq!(error.message, "expected CurrentProcess, got Int32");
}

#[test]
fn out_of_range_literals_are_rejected() {
    for literal in ["9223372036854775808", "-9223372036854775809"] {
        let error = compile_to_c(&GUARDED.replace("42", literal)).unwrap_err();
        assert!(error.message.contains("integer literal within Int64 range"));
    }
}

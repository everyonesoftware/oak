use oak::compile_to_c;

fn compile(functions: &str) -> Result<String, String> {
    let main = "function main(process: CurrentProcess) -> Int32 { return 0; }";
    compile_to_c(&format!("{functions} {main}")).map_err(|error| error.message)
}
fn int32(body: &str) -> Result<String, String> {
    compile(&format!(
        "function f(a: Int32, b: Int32) -> Int32 {{ {body} }}"
    ))
}

#[test]
fn result_must_fit_where_it_goes() {
    assert_eq!(
        int32("return a + b;").unwrap_err(),
        "cannot prove the result fits in Int32"
    );
    assert_eq!(
        int32("sum := a + b; return 0;").unwrap_err(),
        "cannot prove the result fits in Int32"
    );
    for op in ["+", "-", "*"] {
        let source = format!("function f(a: Int32, b: Int32) -> Int64 {{ return a {op} b; }}");
        assert!(compile(&source).is_ok(), "{op}");
    }
}

#[test]
fn int64_overflow_needs_bounds() {
    for op in ["+", "-", "*"] {
        let source = format!("function f(a: Int64) -> Int64 {{ return a {op} 2; }}");
        assert_eq!(
            compile(&source).unwrap_err(),
            format!("cannot prove `{op}` does not overflow Int64")
        );
    }
    let bounded = "function f(a: Int64) -> Int64 {
        if (a < -1000 || a > 1000) { return 0; }
        return a * a - a;
    }";
    assert!(compile(bounded).is_ok());
}

#[test]
fn excluding_an_endpoint_narrows_the_range() {
    assert!(int32("if (a == Int32.max) { return a; } return a + 1;").is_ok());
    assert!(int32("if (a != Int32.min) { return a - 1; } return a;").is_ok());
    assert!(int32("if (a == 0) { return a; } return a + 1;").is_err());
}

#[test]
fn intermediate_values_may_exceed_the_final_type() {
    let body = "if (a < 0) { return 0; } return a + Int32.max - Int32.max;";
    assert!(int32(body).is_ok());
}

#[test]
fn guards_accept_constant_expressions_on_either_side() {
    assert!(int32("if (10 * 10 > a && 0 - 100 < a) { return a * a; } return 0;").is_ok());
    assert!(int32("if (10 * 10 > a) { return a - 1; } return 0;").is_err());
}

#[test]
fn process_is_not_a_number() {
    let source = "function f(p: CurrentProcess) -> Int32 { return p + 1; }";
    assert_eq!(compile(source).unwrap_err(), "arithmetic requires integers");
    let source = "function f(p: CurrentProcess) -> Int32 { if (1 < p) { return 1; } return 0; }";
    assert_eq!(compile(source).unwrap_err(), "comparison requires integers");
}

#[test]
fn deep_expressions_are_rejected_without_crashing() {
    let chain = format!("return {}a;", "a + ".repeat(100_000));
    assert_eq!(
        int32(&chain).unwrap_err(),
        "too many operators in one expression"
    );
    let nested = format!("return {}a{};", "(".repeat(100_000), ")".repeat(100_000));
    assert_eq!(int32(&nested).unwrap_err(), "expression nested too deeply");
}

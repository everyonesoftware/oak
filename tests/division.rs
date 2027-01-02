use oak::{compile_to_c, diagnose};

fn compile(functions: &str) -> Result<String, String> {
    let main = "function main(process: CurrentProcess) -> Int32 { return 0; }";
    compile_to_c(&format!("{functions} {main}")).map_err(|error| error.message)
}
fn int32(body: &str) -> Result<String, String> {
    compile(&format!(
        "function f(a: Int32, b: Int32) -> Int32 {{ {body} }}"
    ))
}
fn int64(body: &str) -> Result<String, String> {
    compile(&format!(
        "function f(a: Int64, b: Int64) -> Int64 {{ {body} }}"
    ))
}
fn calls(c: &str, helper: &str) -> usize {
    // The runtime's own definitions and uses are not calls made by the program.
    let runtime = compile("").unwrap();
    let pattern = format!("{helper}(");
    c.matches(&pattern).count() - runtime.matches(&pattern).count()
}
const UNPROVEN_ZERO: &str = "cannot prove the divisor of `/` is not zero";

#[test]
fn the_divisor_must_be_proven_nonzero() {
    assert_eq!(
        int32("x: Int64 = a / b; return 0;").unwrap_err(),
        UNPROVEN_ZERO
    );
    assert_eq!(
        int32("return a % b;").unwrap_err(),
        "cannot prove the divisor of `%` is not zero"
    );
    assert_eq!(
        int32("return a / 0;").unwrap_err(),
        "`/` always divides by zero"
    );
    assert_eq!(
        int32("unproven { return a % (1 - 1); }").unwrap_err(),
        "`%` always divides by zero"
    );
}

#[test]
fn guards_prove_a_divisor_nonzero() {
    for body in [
        "if (b == 0) { return 0; } return a % b;",
        "if (0 == b) { return 0; } return a % b;",
        "if (b != 0) { return a % b; } return 0;",
        "if (b > 0) { return a / b; } return 0;",
        "if (b < 0 - 1) { return a / b; } return 0;",
        "if (a == 0 || b == 0) { return 0; } x: Int64 = b % a + a % b; return 0;",
        "if (b != 0 && b >= 0) { return a / b; } return 0;",
        "if (b == 0) { return 0; } c := b; return a % c;",
        // A product of nonzero values is nonzero.
        "if (b == 0) { return 0; } return a % (b * b);",
    ] {
        let result = int32(body);
        assert!(result.is_ok(), "{body}: {result:?}");
    }
    assert!(int32("if (b == 0 || a > 0) { return a % b; } return 0;").is_err());
    assert!(int32("if (b != 0) { a2 := a; } return a % b;").is_err());
}

#[test]
fn a_nonzero_fact_follows_branches_and_loops() {
    let both = "mutable d := a;
        if (d == 0) { d = 1; }
        return b % d;";
    assert!(int32(both).is_ok());
    let reassigned = "mutable d := a;
        if (d == 0) { return 0; }
        if (b > 0) { d = 0; }
        return b % d;";
    assert!(int32(reassigned).is_err());
    let kept = "if (a == 0) { return 0; }
        mutable i := 0;
        while (i < b) { i = i + 1; x := i % a; }
        return b % a;";
    assert!(int32(kept).is_ok());
    let lost = "mutable d := a;
        if (d == 0) { return 0; }
        mutable i := 0;
        while (i < b) { x := b % d; d = 0; i = i + 1; }
        return 0;";
    assert!(int32(lost).is_err());
}

#[test]
fn a_quotient_must_fit() {
    assert_eq!(
        int32("if (b == 0) { return 0; } return a / b;").unwrap_err(),
        "cannot prove the result fits in Int32"
    );
    assert!(int32("if (b == 0 || b == 0 - 1) { return 0; } return 0;").is_ok());
    assert!(int32("return a / 2 + b / 2;").is_ok());
    assert_eq!(
        int64("if (b == 0) { return 0; } return a / b;").unwrap_err(),
        "cannot prove `/` does not overflow Int64"
    );
    assert!(int64("if (b <= 0) { return 0; } return a / b;").is_ok());
    assert_eq!(
        int64("unproven { return Int64.min / (0 - 1); }").unwrap_err(),
        "`/` always overflows Int64"
    );
}

#[test]
fn results_have_bounded_ranges() {
    // Each narrowing or addition compiles only if the range is tight enough.
    assert!(int32("x: Int32 = (a % 10) * 100000000; return x;").is_ok());
    assert!(int32("if (a < 0) { return 0; } return a % 10 + 2147483638;").is_ok());
    assert!(int32("if (a < 0) { return 0; } return a % 10 + 2147483639;").is_err());
    assert!(int32("return a / 1000 * 1000;").is_ok());
    assert!(int32("return 7 % 3 + 2147483646;").is_ok());
    assert!(int32("return (0 - 7) / 2 - 2147483645;").is_ok());
}

#[test]
fn only_unproven_divisions_are_checked() {
    let c = int64("unproven { return a / b; }").unwrap();
    assert_eq!(calls(&c, "oak_divide"), 1);
    let c = int64("unproven { return a % b; }").unwrap();
    assert_eq!(calls(&c, "oak_remainder"), 1);
    let c = int64("unproven { if (b > 0) { return a / b + a % b / 2; } return 0; }").unwrap();
    assert_eq!(calls(&c, "oak_divide"), 0);
    assert_eq!(calls(&c, "oak_remainder"), 0);
    assert_eq!(calls(&c, "oak_guarded_remainder"), 0);
    // `Int64.min % -1` is proven to be in range, but C cannot evaluate it.
    let c = int64("if (b == 0) { return 0; } return a % b;").unwrap();
    assert_eq!(calls(&c, "oak_guarded_remainder"), 1);
}

#[test]
fn diagnostics_say_what_is_checked() {
    let source = "function f(a: Int32) -> Int32 {
        unproven { return 10 / a; }
    }
    function main(process: CurrentProcess) -> Int32 { return 0; }";
    let (found, _) = diagnose(source);
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].message,
        "checked at runtime: the divisor of `/` might be zero"
    );
}

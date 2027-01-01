use oak::{compile_to_c, diagnose};

const MAIN: &str = "function main(process: CurrentProcess) -> Int32 { return 0; }";

fn compile(body: &str) -> Result<String, String> {
    let source = format!("function f(a: Int32, b: Int32) -> Int32 {{ {body} }} {MAIN}");
    compile_to_c(&source).map_err(|error| error.message)
}
/// The range reported for the last mention of `i`.
fn last_i(body: &str) -> String {
    let source = format!("function f(a: Int32, b: Int32) -> Int32 {{ {body} }} {MAIN}");
    let (problems, notes) = diagnose(&source);
    assert_eq!(problems, [], "{body}");
    let last = notes.iter().rfind(|note| note.title == "i: Int32");
    last.unwrap().detail.clone()
}

#[test]
fn a_counter_is_known_exactly_after_its_loop() {
    let up = "mutable i := 0; while (i < 10) { i = i + 1; } return i;";
    assert_eq!(last_i(up), "Always 10");
    let down = "mutable i := 10; while (i > 0) { i = i - 1; } return i;";
    assert_eq!(last_i(down), "Always 0");
    let skipped = "mutable i := 50; while (i < 10) { i = i + 1; } return i;";
    assert_eq!(last_i(skipped), "Always 50");
    let by_three = "mutable i := 0; while (i < 10) { i = i + 3; } return i;";
    assert_eq!(last_i(by_three), "Range: 10 to 12");
}

#[test]
fn unknown_limits_still_bound_the_counter() {
    let body = "mutable i := 0; while (i < a) { i = i + 1; } return i;";
    assert_eq!(last_i(body), "Range: 0 to Int32.max");
    assert!(compile("mutable i := 0; while (i < a) { i = i + 1; } return i;").is_ok());
    assert_eq!(
        compile("mutable i := 0; while (i <= a) { i = i + 1; } return i;").unwrap_err(),
        "cannot prove the result fits in Int32"
    );
}

#[test]
fn a_running_total_needs_a_guard_or_a_check() {
    let total = "mutable total := 0; mutable i := 0;
        while (i < 10) { total = total + i; i = i + 1; } return total;";
    assert_eq!(
        compile(total).unwrap_err(),
        "cannot prove the result fits in Int32"
    );
    let guarded = total.replace(
        "total = total",
        "if (total > 1000) { return 0; } total = total",
    );
    assert!(compile(&guarded).is_ok());
    let unproven = total.replace("total = total + i;", "unproven { total = total + i; }");
    assert!(compile(&unproven).is_ok());
}

#[test]
fn facts_are_forgotten_when_a_variable_changes() {
    for body in [
        "mutable x := 0; if (a > 0) { x = a; } y: Int32 = x + 1; return y;",
        "mutable x := 0; while (x < 5) { x = a; } return x + 1;",
        "mutable x := a; if (x > 10) { return 0; } x = b; return x + 1;",
        "mutable x := 0; mutable i := 0;
         while (i < 3) { y: Int32 = x + 2147483000; x = y; i = i + 1; } return x;",
        "mutable x := 0; unproven { x = a; } return x + 1;",
        "mutable x := 0; mutable i := 0;
         while (i < 3) { mutable j := 0; while (j < 3) { x = a; j = j + 1; } i = i + 1; }
         return x + 1;",
    ] {
        assert!(compile(body).is_err(), "{body}");
    }
}

#[test]
fn only_mutable_locals_change() {
    assert_eq!(
        compile("x := 1; x = 2; return x;").unwrap_err(),
        "`x` is not mutable"
    );
    assert_eq!(
        compile("a = 2; return a;").unwrap_err(),
        "`a` is not mutable"
    );
    assert_eq!(
        compile("x = 2; return 0;").unwrap_err(),
        "unknown binding `x`"
    );
}

#[test]
fn a_loop_is_not_a_return_and_nesting_is_limited() {
    assert_eq!(
        compile("while (a < 1) { return 1; }").unwrap_err(),
        "not all paths return a value"
    );
    let nest = |depth| {
        let mut body = String::from("x = x;");
        for level in 0..depth {
            body = format!(
                "mutable i{level} := 0; while (i{level} < 2) {{ {body} i{level} = i{level} + 1; }}"
            );
        }
        format!("mutable x := 0; {body} return x;")
    };
    assert!(compile(&nest(6)).is_ok());
    assert_eq!(compile(&nest(7)).unwrap_err(), "loops nested too deeply");
}

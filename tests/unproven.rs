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
fn calls(c: &str, helper: &str) -> usize {
    // One occurrence is the runtime's definition.
    c.matches(&format!("{helper}(")).count() - 1
}

#[test]
fn only_unproven_operations_are_checked() {
    let c = int32("unproven { return a + b; }").unwrap();
    assert_eq!(calls(&c, "oak_to_int32"), 1);
    assert_eq!(calls(&c, "oak_add"), 0);
    let c = int32("unproven { if (a < 100) { return 1 + 2; } return 0; }").unwrap();
    assert_eq!(calls(&c, "oak_to_int32"), 0);
}

#[test]
fn certain_failures_are_still_compile_errors() {
    assert_eq!(
        int32("unproven { x: Int32 = 3000000000; return x; }").unwrap_err(),
        "Int64 can never fit in Int32"
    );
    assert_eq!(
        int32("unproven { x := Int64.max + 1; return 0; }").unwrap_err(),
        "`+` always overflows Int64"
    );
}

#[test]
fn the_block_does_not_relax_anything_outside_it() {
    assert!(int32("unproven { x := 1; } return a + b;").is_err());
    assert!(int32("if (a < 0) { unproven { return a; } } return a + b;").is_err());
    let callee = "function g(a: Int32) -> Int32 { return a + 1; }
        function f(a: Int32) -> Int32 { unproven { return g(a); } }";
    assert!(compile(callee).is_err());
}

#[test]
fn a_passed_check_is_known_afterwards() {
    let c = int32("unproven { sum := a + b; return sum; }").unwrap();
    assert_eq!(calls(&c, "oak_to_int32"), 1);
}

#[test]
fn a_block_scopes_names_and_keeps_what_it_learned() {
    assert_eq!(
        int32("unproven { x := 1; } return x;").unwrap_err(),
        "unknown binding `x`"
    );
    assert!(int32("unproven { if (a > 100) { return 0; } } return a + 1;").is_ok());
}

#[test]
fn unproven_is_a_reserved_word() {
    assert!(int32("unproven := 1; return 0;").is_err());
}

use oak::compile_to_c;

fn program(body: &str) -> String {
    format!("function main(process: CurrentProcess) -> Int32 {{ {body} }}")
}

#[test]
fn name_first_annotations_and_inference_lower_the_same_way() {
    let typed = program("value: Int32 = 42; process.getOutputStream().writeLine(value); return 0;");
    let inferred = typed.replace("value: Int32 =", "value :=");
    assert_eq!(
        compile_to_c(&typed).unwrap(),
        compile_to_c(&inferred).unwrap()
    );
}

#[test]
fn inference_keeps_the_initializer_type_even_after_a_range_proof() {
    let source = "function copy(value: Int64) -> Int64 {
        if (value < Int32.min || value > Int32.max) { return 0; }
        narrowed := value;
        return narrowed;
    }";
    let main = program("return 0;");
    let inferred = compile_to_c(&format!("{source}{main}")).unwrap();
    let typed = compile_to_c(&format!(
        "{}{main}",
        source.replace("narrowed :=", "narrowed: Int64 =")
    ))
    .unwrap();
    assert_eq!(inferred, typed);
    let narrowed = compile_to_c(&format!(
        "{}{main}",
        source.replace("narrowed :=", "narrowed: Int32 =")
    ))
    .unwrap();
    assert_ne!(inferred, narrowed);
}

#[test]
fn inference_uses_function_return_type_and_does_not_weaken_checks() {
    let source = format!(
        "function sample() -> Int64 {{ return 42; }}{}",
        program("value := sample(); return value;")
    );
    assert_eq!(
        compile_to_c(&source).unwrap_err().message,
        "cannot prove Int64 fits in Int32"
    );
}

#[test]
fn declarations_are_not_assignments_and_need_initializers() {
    for body in [
        "value: Int32; return 0;",
        "value = 42; return value;",
        "value : = 42; return value;",
        "value := ; return 0;",
    ] {
        assert!(compile_to_c(&program(body)).is_err(), "{body}");
    }
    assert_eq!(
        compile_to_c(&program("value := 1; value := 2; return value;"))
            .unwrap_err()
            .message,
        "duplicate binding `value`"
    );
    assert_eq!(
        compile_to_c(&program("value := value; return 0;"))
            .unwrap_err()
            .message,
        "unknown binding `value`"
    );
}

#[test]
fn old_type_first_syntax_is_rejected() {
    assert!(compile_to_c("function main(CurrentProcess process) -> Int32 { return 0; }").is_err());
    assert!(compile_to_c(&program("Int32 value = 42; return value;")).is_err());
}

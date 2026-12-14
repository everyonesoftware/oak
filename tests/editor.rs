use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

fn editor(source: &str) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oak"))
        .arg("editor")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn editor_reads_source_from_stdin_and_returns_json() {
    let output = editor("function main(p: CurrentProcess) -> Int32 { return 0; }");
    assert_eq!(output["diagnostics"], json!([]));
    assert_eq!(output["symbols"][0]["name"], "main");
}

fn site(line: usize, column: usize) -> Value {
    json!({"line": line, "column": column})
}

fn symbols(output: &Value) -> &[Value] {
    output["symbols"].as_array().unwrap()
}

fn target(output: &Value, at: Value) -> &Value {
    let reference = output["references"]
        .as_array()
        .unwrap()
        .iter()
        .find(|reference| reference["site"] == at)
        .unwrap_or_else(|| panic!("missing reference at {at}: {output}"));
    &symbols(output)[reference["symbol"].as_u64().unwrap() as usize]
}

#[test]
fn sibling_branches_have_distinct_bindings_and_exclusive_scope_limits() {
    let output = editor(concat!(
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  if (0 == 0) {\n",
        "    x := 1;\n",
        "    p.getOutputStream().writeLine(x);\n",
        "  }\n",
        "  if (0 == 0) {\n",
        "    x := 2;\n",
        "    p.getOutputStream().writeLine(x);\n",
        "  }\n",
        "  return x;\n",
        "}\n",
    ));
    let first = target(&output, site(4, 35));
    let second = target(&output, site(8, 35));
    assert_eq!(first["site"], site(3, 5));
    assert_eq!(first["visibleFrom"], site(3, 12));
    assert_eq!(first["visibleUntil"], site(5, 3));
    assert_eq!(second["site"], site(7, 5));
    assert_eq!(second["visibleUntil"], site(9, 3));
    assert_eq!(target(&output, site(8, 5))["kind"], "parameter");
    assert_eq!(output["diagnostics"][0]["message"], "unknown binding `x`");
}

#[test]
fn hover_uses_docs_and_checked_types_and_links_forward_calls() {
    let output = editor(concat!(
        "/// Entry point.\r\n",
        "/// Žluťoučký \\\"doc\\\".\r\n",
        "function main(p: CurrentProcess) -> Int32 {\r\n",
        "  /// A wide value.\r\n",
        "  wide := helper(5);\r\n",
        "  small: Int32 = 0;\r\n",
        "  return small;\r\n",
        "}\r\n",
        "function helper(n: Int64) -> Int64 { return n; }",
    ));
    assert_eq!(output["diagnostics"], json!([]));
    let main = &symbols(&output)[0];
    assert_eq!(main["detail"], "function main(p: CurrentProcess) -> Int32");
    assert_eq!(
        main["documentation"],
        "Entry point.\nŽluťoučký \\\"doc\\\"."
    );
    assert_eq!(main["end"], site(8, 2));
    let helper = target(&output, site(5, 11));
    assert_eq!(helper["site"], site(9, 10));
    assert_eq!(helper["parameters"], json!(["n: Int64"]));
    let wide = symbols(&output)
        .iter()
        .find(|s| s["name"] == "wide")
        .unwrap();
    assert_eq!(wide["detail"], "wide: Int64");
    assert_eq!(wide["documentation"], "A wide value.");
    assert_eq!(wide["inferred"], true);
    let small = target(&output, site(7, 10));
    assert_eq!(small["detail"], "small: Int32");
    assert_eq!(small["inferred"], false);
    assert!(small.get("documentation").is_none());
}

#[test]
fn semantic_errors_match_compiler_diagnostics_without_stopping_navigation() {
    let source = concat!(
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  invalid: Int64 = p;\n",
        "  value := 1;\n",
        "  return value;\n",
        "}",
    );
    let expected = oak::compile_to_c(source).unwrap_err();
    let output = editor(source);
    assert_eq!(output["diagnostics"], json!([expected]));
    assert_eq!(target(&output, site(4, 10))["site"], site(3, 3));
    assert_eq!(target(&output, site(2, 20))["name"], "p");
}

#[test]
fn unfinished_branch_keeps_prior_locals_visible_at_the_eof_caret() {
    let source = concat!(
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  if (1 == 1) {\n",
        "    nearby := 2147483648;\n",
        "    near",
    );
    let output = editor(source);
    assert_eq!(
        output["diagnostics"],
        json!([oak::compile_to_c(source).unwrap_err()])
    );
    let nearby = symbols(&output)
        .iter()
        .find(|s| s["name"] == "nearby")
        .unwrap();
    assert_eq!(nearby["detail"], "nearby: Int64");
    assert_eq!(nearby["visibleUntil"]["line"], 4);
    assert!(nearby["visibleUntil"]["column"].as_u64().unwrap() > 9);
}

#[test]
fn recovery_resumes_at_later_statements_and_functions() {
    let source = concat!(
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  before := 1;\n",
        "  broken := @;\n",
        "  missing :=\n",
        "  after := before;\n",
        "  if (1 == ) {\n",
        "    abandoned := 0;\n",
        "  }\n",
        "  return after;\n",
        "function next(n: Int64) -> Int64 { return n; }",
    );
    let output = editor(source);
    assert_eq!(
        output["diagnostics"],
        json!([oak::compile_to_c(source).unwrap_err()])
    );
    assert_eq!(target(&output, site(5, 12))["site"], site(2, 3));
    assert_eq!(target(&output, site(9, 10))["site"], site(5, 3));
    assert_eq!(target(&output, site(10, 43))["kind"], "parameter");
    assert!(!symbols(&output).iter().any(|s| s["name"] == "abandoned"));
}

#[test]
fn missing_closing_brace_does_not_change_the_compiler_diagnostic() {
    let source = concat!(
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  value := 1;\n",
        "function later(n: Int32) -> Int32 { return n; }",
    );
    let output = editor(source);
    assert_eq!(
        output["diagnostics"],
        json!([oak::compile_to_c(source).unwrap_err()])
    );
    assert_eq!(target(&output, site(3, 44))["site"], site(3, 16));
}

#[test]
fn trailing_comment_preserves_strict_eof_diagnostic() {
    let source =
        "function main(p: CurrentProcess) -> Int32 {\n  value := 1;\n  // trailing comment";
    let diagnostic = oak::compile_to_c(source).unwrap_err();
    assert_eq!(diagnostic.site, oak::Site { line: 3, column: 3 });
    let output = editor(source);
    assert_eq!(output["diagnostics"], json!([diagnostic]));
    assert_eq!(symbols(&output)[2]["visibleUntil"], site(3, 23));
}

#[test]
fn ambiguous_function_calls_do_not_pick_a_definition() {
    let source = concat!(
        "function duplicate(x: Int32) -> Int32 { return x; }\n",
        "function duplicate(x: Int64) -> Int64 { return x; }\n",
        "function main(p: CurrentProcess) -> Int32 {\n",
        "  local := 1;\n",
        "  value := duplicate(local);\n",
        "  return 0;\n",
        "}",
    );
    let output = editor(source);
    assert_eq!(
        output["diagnostics"],
        json!([oak::compile_to_c(source).unwrap_err()])
    );
    assert_eq!(
        symbols(&output)
            .iter()
            .filter(|s| s["name"] == "duplicate")
            .count(),
        2
    );
    assert!(!output["references"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["site"] == site(5, 12)));
    assert_eq!(target(&output, site(5, 22))["site"], site(4, 3));
    assert!(symbols(&output)
        .iter()
        .find(|s| s["name"] == "value")
        .unwrap()
        .get("detail")
        .is_none());
}

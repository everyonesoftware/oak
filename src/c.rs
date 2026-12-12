use std::fmt::Write;

use crate::ir::{self, Operation, Statement};
use crate::model::{Compare, Type};

pub fn emit(program: &ir::Program) -> String {
    let mut output = String::from(include_str!("runtime/console.c"));
    for (id, function) in program.functions.iter().enumerate() {
        writeln!(output, "{};", signature(id, function)).unwrap();
    }
    for (id, function) in program.functions.iter().enumerate() {
        writeln!(output, "\n{} {{", signature(id, function)).unwrap();
        block(&mut output, &function.body, 1);
        output.push_str("}\n");
    }
    writeln!(output, "\nint main(void) {{\n    OakProcess process = {{ stdout, 0 }};\n    int32_t status = oak_fn_{}(&process);\n    return oak_finish(&process, status);\n}}", program.entry).unwrap();
    output
}
fn c_type(ty: Type) -> &'static str {
    match ty {
        Type::Int32 => "int32_t",
        Type::Int64 => "int64_t",
        Type::Process => "OakProcess *",
    }
}
fn signature(id: ir::FunctionId, function: &ir::Function) -> String {
    let params = function
        .parameters
        .iter()
        .enumerate()
        .map(|(id, ty)| format!("{} v{id}", c_type(*ty)))
        .collect::<Vec<_>>()
        .join(", ");
    let params = if params.is_empty() { "void" } else { &params };
    format!("static {} oak_fn_{id}({params})", c_type(function.result))
}
fn expression(value: &ir::Expression) -> String {
    match &value.operation {
        Operation::Number(i64::MIN) => "INT64_MIN".into(),
        Operation::Number(n) => format!("(({}){n}LL)", c_type(value.ty)),
        Operation::Read(id) => format!("v{id}"),
        Operation::Call(id, args) => {
            let args = args.iter().map(expression).collect::<Vec<_>>().join(", ");
            format!("oak_fn_{id}({args})")
        }
        Operation::ConvertExact(inner) => format!("(({}){})", c_type(value.ty), expression(inner)),
    }
}
fn condition(groups: &ir::Condition) -> String {
    groups
        .iter()
        .map(|group| {
            let terms = group
                .iter()
                .map(|(left, op, right)| {
                    let op = match op {
                        Compare::Lt => "<",
                        Compare::Le => "<=",
                        Compare::Gt => ">",
                        Compare::Ge => ">=",
                        Compare::Eq => "==",
                        Compare::Ne => "!=",
                    };
                    format!("{} {op} {}", expression(left), expression(right))
                })
                .collect::<Vec<_>>()
                .join(" && ");
            format!("({terms})")
        })
        .collect::<Vec<_>>()
        .join(" || ")
}
fn block(output: &mut String, statements: &[Statement], depth: usize) {
    let indent = "    ".repeat(depth);
    for statement in statements {
        match statement {
            Statement::Define(id, value) => {
                writeln!(
                    output,
                    "{indent}{} v{id} = {};",
                    c_type(value.ty),
                    expression(value)
                )
                .unwrap();
            }
            Statement::Return(value) => {
                writeln!(output, "{indent}return {};", expression(value)).unwrap()
            }
            Statement::WriteLine(process, value) => {
                writeln!(
                    output,
                    "{indent}oak_write_line({}, {});",
                    expression(process),
                    expression(value)
                )
                .unwrap();
            }
            Statement::If(test, branch) => {
                writeln!(output, "{indent}if ({}) {{", condition(test)).unwrap();
                block(output, branch, depth + 1);
                writeln!(output, "{indent}}}").unwrap();
            }
        }
    }
}

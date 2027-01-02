use std::fmt::Write;

use crate::ir::{self, Operation, Statement};
use crate::model::{Arithmetic, Compare, Type};
use crate::Site;

pub fn emit(program: &ir::Program, source_name: &str) -> String {
    let mut output = format!(
        "static const char oak_source[] = \"{}\";\n",
        escape(source_name)
    );
    output.push_str(include_str!("runtime/console.c"));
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
/// Octal escapes always take three digits, so they cannot absorb the next character.
fn escape(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b' ' | b'.' | b'_' | b'-' => char::from(byte).to_string(),
            _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            _ => format!("\\{byte:03o}"),
        })
        .collect()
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
/// Whether evaluating can be observed: by writing output or by stopping the program.
fn has_effect(value: &ir::Expression) -> bool {
    match &value.operation {
        Operation::Call(..)
        | Operation::ConvertChecked(_)
        | Operation::CheckedArithmetic(..)
        | Operation::CheckedDivision(..) => true,
        Operation::Number(_) | Operation::Read(_) => false,
        Operation::ConvertExact(inner) => has_effect(inner),
        Operation::Arithmetic(_, left, right) | Operation::GuardedRemainder(left, right) => {
            has_effect(left) || has_effect(right)
        }
    }
}
/// Calls can write output, checks can stop the program, and C leaves operand order open. Oak
/// evaluates left to right, so when two or more operands have effects, evaluate every operand
/// into a temporary first.
fn ordered(operands: &[&ir::Expression], combine: impl Fn(&[String]) -> String) -> String {
    let code: Vec<_> = operands.iter().map(|value| expression(value)).collect();
    if operands.iter().filter(|value| has_effect(value)).count() < 2 {
        return combine(&code);
    }
    // A temporary's name includes its depth so nested blocks do not shadow one another.
    let depth = operands
        .iter()
        .map(|value| height(value))
        .max()
        .unwrap_or(0);
    let names: Vec<_> = (0..code.len()).map(|i| format!("t{depth}_{i}")).collect();
    let temporaries: String = operands
        .iter()
        .zip(&names)
        .zip(&code)
        .map(|((value, name), code)| format!("{} {name} = {code}; ", c_type(value.ty)))
        .collect();
    format!("({{ {temporaries}{}; }})", combine(&names))
}
fn height(value: &ir::Expression) -> usize {
    1 + match &value.operation {
        Operation::Number(_) | Operation::Read(_) => 0,
        Operation::ConvertExact(inner) | Operation::ConvertChecked(inner) => height(inner),
        Operation::Call(_, args) => args.iter().map(height).max().unwrap_or(0),
        Operation::Arithmetic(_, left, right)
        | Operation::CheckedArithmetic(_, left, right)
        | Operation::CheckedDivision(_, _, left, right)
        | Operation::GuardedRemainder(left, right) => height(left).max(height(right)),
    }
}
fn expression(value: &ir::Expression) -> String {
    match &value.operation {
        Operation::Number(i64::MIN) => "INT64_MIN".into(),
        Operation::Number(n) => format!("(({}){n}LL)", c_type(value.ty)),
        Operation::Read(id) => format!("v{id}"),
        Operation::Call(id, args) => ordered(&args.iter().collect::<Vec<_>>(), |args| {
            format!("oak_fn_{id}({})", args.join(", "))
        }),
        Operation::ConvertExact(inner) => format!("(({}){})", c_type(value.ty), expression(inner)),
        Operation::Arithmetic(op, left, right) => ordered(&[left, right], |sides| {
            format!("({} {} {})", sides[0], op.symbol(), sides[1])
        }),
        Operation::ConvertChecked(inner) => format!(
            "oak_to_int32({}, {}, {})",
            expression(inner),
            value.site.line,
            value.site.column
        ),
        Operation::CheckedArithmetic(op, left, right)
        | Operation::CheckedDivision(op, _, left, right) => {
            let function = match op {
                Arithmetic::Add => "oak_add",
                Arithmetic::Subtract => "oak_subtract",
                Arithmetic::Multiply => "oak_multiply",
                Arithmetic::Divide => "oak_divide",
                Arithmetic::Remainder => "oak_remainder",
            };
            let Site { line, column } = value.site;
            ordered(&[left, right], |sides| {
                format!("{function}({}, {}, {line}, {column})", sides[0], sides[1])
            })
        }
        Operation::GuardedRemainder(left, right) => ordered(&[left, right], |sides| {
            format!("oak_guarded_remainder({}, {})", sides[0], sides[1])
        }),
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
                    ordered(&[left, right], |sides| {
                        format!("{} {op} {}", sides[0], sides[1])
                    })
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
            Statement::Assign(id, value) => {
                writeln!(output, "{indent}v{id} = {};", expression(value)).unwrap()
            }
            Statement::While(test, body) => {
                writeln!(output, "{indent}while ({}) {{", condition(test)).unwrap();
                block(output, body, depth + 1);
                writeln!(output, "{indent}}}").unwrap();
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

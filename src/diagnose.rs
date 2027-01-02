//! What an editor shows for a source file. It runs the compiler's own parser and checker.

use crate::check::{self, Note};
use crate::ir::{Condition, DivisionRisk, Expression, Operation, Statement};
use crate::{syntax, Site};

#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub site: Site,
    pub message: String,
    /// False for a note about a program that compiles.
    pub error: bool,
}

/// Returns the first error, or else every place that is checked at runtime, along with what
/// is known about the values seen before that.
pub fn diagnose(source: &str) -> (Vec<Diagnostic>, Vec<Note>) {
    let mut notes = Vec::new();
    let checked = syntax::parse(source).and_then(|parsed| check::check(&parsed, &mut notes));
    let program = match checked {
        Ok(program) => program,
        Err(error) => {
            let found = Diagnostic {
                site: error.site,
                message: error.message,
                error: true,
            };
            return (vec![found], notes);
        }
    };
    let mut checks = Vec::new();
    for function in &program.functions {
        block(&mut checks, &function.body);
    }
    (checks, notes)
}
fn block(found: &mut Vec<Diagnostic>, statements: &[Statement]) {
    for statement in statements {
        match statement {
            Statement::Define(_, value)
            | Statement::Assign(_, value)
            | Statement::Return(value) => expression(found, value),
            Statement::WriteLine(process, value) => {
                expression(found, process);
                expression(found, value);
            }
            Statement::If(test, branch) | Statement::While(test, branch) => {
                condition(found, test);
                block(found, branch);
            }
        }
    }
}
fn condition(found: &mut Vec<Diagnostic>, groups: &Condition) {
    for (left, _, right) in groups.iter().flatten() {
        expression(found, left);
        expression(found, right);
    }
}
fn expression(found: &mut Vec<Diagnostic>, value: &Expression) {
    let mut check = |problem: String| {
        found.push(Diagnostic {
            site: value.site,
            message: format!("checked at runtime: {problem}"),
            error: false,
        })
    };
    match &value.operation {
        Operation::Number(_) | Operation::Read(_) => {}
        Operation::Call(_, args) => args.iter().for_each(|arg| expression(found, arg)),
        Operation::ConvertExact(inner) => expression(found, inner),
        Operation::ConvertChecked(inner) => {
            check(format!("the value might not fit in {}", value.ty));
            expression(found, inner);
        }
        Operation::Arithmetic(_, left, right) | Operation::GuardedRemainder(left, right) => {
            expression(found, left);
            expression(found, right);
        }
        Operation::CheckedArithmetic(op, left, right) => {
            check(format!("`{}` might overflow Int64", op.symbol()));
            expression(found, left);
            expression(found, right);
        }
        Operation::CheckedDivision(op, risk, left, right) => {
            let symbol = op.symbol();
            check(match risk {
                DivisionRisk::Zero => format!("the divisor of `{symbol}` might be zero"),
                DivisionRisk::Overflow => format!("`{symbol}` might overflow Int64"),
                DivisionRisk::ZeroOrOverflow => {
                    format!("`{symbol}` might divide by zero or overflow Int64")
                }
            });
            expression(found, left);
            expression(found, right);
        }
    }
}

use std::collections::HashMap;

use crate::ir::{self, Operation as Op};
use crate::model::{Compare, Type};
use crate::syntax::{self as ast, Atom, Token};
use crate::{Error, Site};

#[derive(Clone, Copy)]
struct Range {
    min: i64,
    max: i64,
}
impl Range {
    const fn full(ty: Type) -> Option<Self> {
        match ty {
            Type::Int32 => Some(Self {
                min: i32::MIN as i64,
                max: i32::MAX as i64,
            }),
            Type::Int64 => Some(Self {
                min: i64::MIN,
                max: i64::MAX,
            }),
            Type::Process => None,
        }
    }
    fn exact(number: i64) -> Self {
        Self {
            min: number,
            max: number,
        }
    }
    fn fits(self, target: Self) -> bool {
        target.min <= self.min && self.max <= target.max
    }
    fn refine(self, op: Compare, number: i64) -> Self {
        let (mut min, mut max) = (Some(self.min), Some(self.max));
        match op {
            Compare::Lt => max = number.checked_sub(1).map(|n| n.min(self.max)),
            Compare::Gt => min = number.checked_add(1).map(|n| n.max(self.min)),
            Compare::Le => max = Some(number.min(self.max)),
            Compare::Ge => min = Some(number.max(self.min)),
            Compare::Eq => {
                min = Some(number.max(self.min));
                max = Some(number.min(self.max));
            }
            Compare::Ne => (),
        }
        // Contradictions are conservatively ignored in this slice.
        match (min, max) {
            (Some(min), Some(max)) if min <= max => Self { min, max },
            _ => self,
        }
    }
}

#[derive(Clone, Copy)]
struct Binding {
    id: ir::Local,
    ty: Type,
    range: Option<Range>,
}
type Scope<'a> = HashMap<&'a str, Binding>;
struct Signature {
    id: ir::FunctionId,
    parameters: Vec<Type>,
    result: Type,
}
type Signatures<'a> = HashMap<&'a str, Signature>;

pub fn check(functions: &[ast::Function<'_>]) -> Result<ir::Program, Error> {
    let mut signatures = Signatures::new();
    for (id, function) in functions.iter().enumerate() {
        let signature = Signature {
            id,
            parameters: function.parameters.iter().map(|(ty, _)| *ty).collect(),
            result: function.result,
        };
        if signatures.insert(function.name.text, signature).is_some() {
            return Err(function
                .name
                .site
                .error(format!("duplicate function `{}`", function.name.text)));
        }
    }
    let entry = signatures
        .get("main")
        .ok_or_else(|| Site { line: 1, column: 1 }.error("missing function `main`"))?;
    if entry.parameters != [Type::Process] || entry.result != Type::Int32 {
        return Err(functions[entry.id]
            .name
            .site
            .error("entry point must be `function main(process: CurrentProcess) -> Int32`"));
    }
    let mut checked = Vec::new();
    for function in functions {
        let mut checker = Checker {
            signatures: &signatures,
            result: function.result,
            next_local: 0,
        };
        let mut scope = Scope::new();
        for &(ty, name) in &function.parameters {
            checker.bind(&mut scope, name, ty, Range::full(ty))?;
        }
        let (body, returns) = checker.block(&function.body, &mut scope)?;
        if !returns {
            return Err(function.name.site.error("not all paths return a value"));
        }
        checked.push(ir::Function {
            parameters: signatures[function.name.text].parameters.clone(),
            result: function.result,
            body,
        });
    }
    Ok(ir::Program {
        entry: entry.id,
        functions: checked,
    })
}

struct Checker<'a, 'b> {
    signatures: &'b Signatures<'a>,
    result: Type,
    next_local: ir::Local,
}
impl<'a> Checker<'a, '_> {
    fn bind(
        &mut self,
        scope: &mut Scope<'a>,
        name: Token<'a>,
        ty: Type,
        range: Option<Range>,
    ) -> Result<ir::Local, Error> {
        if scope.contains_key(name.text) {
            return Err(name
                .site
                .error(format!("duplicate binding `{}`", name.text)));
        }
        let id = self.next_local;
        self.next_local += 1;
        scope.insert(name.text, Binding { id, ty, range });
        Ok(id)
    }
    fn block(
        &mut self,
        statements: &[ast::Statement<'a>],
        scope: &mut Scope<'a>,
    ) -> Result<(Vec<ir::Statement>, bool), Error> {
        let mut body = Vec::new();
        let mut returns = false;
        for statement in statements {
            let checked = match statement {
                ast::Statement::Define(name, annotation, value) => {
                    let (value, range) = self.expression(scope, value)?;
                    let ty = annotation.unwrap_or(value.ty);
                    let value = exact(value, range, ty)?;
                    ir::Statement::Define(self.bind(scope, *name, ty, range)?, value)
                }
                ast::Statement::If(condition, branch) => {
                    let checked = check_condition(scope, condition)?;
                    let mut taken = scope.clone();
                    refine(&mut taken, condition, true);
                    let (branch, exits) = self.block(branch, &mut taken)?;
                    if exits {
                        refine(scope, condition, false);
                    }
                    ir::Statement::If(checked, branch)
                }
                ast::Statement::WriteLine(receiver, arg) => {
                    let (process, range) = atom(scope, Atom::Name(*receiver))?;
                    let process = exact(process, range, Type::Process)?;
                    let (value, range) = atom(scope, *arg)?;
                    ir::Statement::WriteLine(process, exact(value, range, Type::Int32)?)
                }
                ast::Statement::Return(value) => {
                    let (value, range) = self.expression(scope, value)?;
                    returns = true;
                    ir::Statement::Return(exact(value, range, self.result)?)
                }
            };
            body.push(checked);
        }
        Ok((body, returns))
    }
    fn expression(
        &self,
        scope: &Scope<'a>,
        expression: &ast::Expression<'a>,
    ) -> Result<(ir::Expression, Option<Range>), Error> {
        match expression {
            ast::Expression::Atom(value) => atom(scope, *value),
            ast::Expression::Call(name, args) => {
                let sig = self
                    .signatures
                    .get(name.text)
                    .ok_or_else(|| name.site.error(format!("unknown function `{}`", name.text)))?;
                if args.len() != sig.parameters.len() {
                    return Err(name.site.error(format!(
                        "expected {} arguments, got {}",
                        sig.parameters.len(),
                        args.len()
                    )));
                }
                let args = args
                    .iter()
                    .zip(&sig.parameters)
                    .map(|(arg, ty)| {
                        let (arg, range) = atom(scope, *arg)?;
                        exact(arg, range, *ty)
                    })
                    .collect::<Result<_, _>>()?;
                Ok((
                    ir::Expression {
                        ty: sig.result,
                        site: name.site,
                        operation: Op::Call(sig.id, args),
                    },
                    Range::full(sig.result),
                ))
            }
        }
    }
}

fn atom(scope: &Scope<'_>, value: Atom<'_>) -> Result<(ir::Expression, Option<Range>), Error> {
    let (ty, operation, range) = match value {
        Atom::Number(n, _) => {
            let ty = if i32::try_from(n).is_ok() {
                Type::Int32
            } else {
                Type::Int64
            };
            (ty, Op::Number(n), Some(Range::exact(n)))
        }
        Atom::Name(name) => {
            let binding = scope
                .get(name.text)
                .ok_or_else(|| name.site.error(format!("unknown binding `{}`", name.text)))?;
            (binding.ty, Op::Read(binding.id), binding.range)
        }
    };
    Ok((
        ir::Expression {
            ty,
            site: value.site(),
            operation,
        },
        range,
    ))
}
fn exact(
    value: ir::Expression,
    range: Option<Range>,
    target: Type,
) -> Result<ir::Expression, Error> {
    if value.ty == target {
        return Ok(value);
    }
    match (range, Range::full(target)) {
        (Some(range), Some(destination)) if range.fits(destination) => Ok(ir::Expression {
            ty: target,
            site: value.site,
            operation: Op::ConvertExact(Box::new(value)),
        }),
        (Some(_), Some(_)) => Err(value
            .site
            .error(format!("cannot prove {} fits in {target}", value.ty))),
        _ => Err(value
            .site
            .error(format!("expected {target}, got {}", value.ty))),
    }
}
fn check_condition(
    scope: &Scope<'_>,
    condition: &ast::Condition<'_>,
) -> Result<ir::Condition, Error> {
    condition
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|(left, op, right)| {
                    let (left, _) = atom(scope, *left)?;
                    let (right, _) = atom(scope, *right)?;
                    for operand in [&left, &right] {
                        if operand.ty == Type::Process {
                            return Err(operand.site.error("comparison requires integers"));
                        }
                    }
                    Ok((left, *op, right))
                })
                .collect()
        })
        .collect()
}
fn refine(scope: &mut Scope<'_>, condition: &ast::Condition<'_>, truth: bool) {
    // A true conjunction proves every term. A false disjunction disproves
    // every group, but only single-term groups give a definite comparison.
    if truth && condition.len() != 1 {
        return;
    }
    for group in condition {
        if !truth && group.len() != 1 {
            continue;
        }
        for &(left, op, right) in group {
            let op = if truth { op } else { op.negate() };
            let (name, op, n) = match (left, right) {
                (Atom::Name(name), Atom::Number(n, _)) => (name, op, n),
                (Atom::Number(n, _), Atom::Name(name)) => (name, op.reverse(), n),
                _ => continue,
            };
            if let Some(binding) = scope.get_mut(name.text) {
                binding.range = binding.range.map(|range| range.refine(op, n));
            }
        }
    }
}

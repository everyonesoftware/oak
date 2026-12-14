use std::collections::{HashMap, HashSet};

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
    site: Site,
    ty: Option<Type>,
    range: Option<Range>,
}
type Scope<'a> = HashMap<&'a str, Binding>;
struct Signature {
    id: ir::FunctionId,
    site: Site,
    parameters: Vec<Type>,
    result: Type,
}
type Signatures<'a> = HashMap<&'a str, Signature>;

fn signatures<'a>(functions: &[ast::Function<'a>]) -> (Signatures<'a>, Option<Error>) {
    let mut signatures = Signatures::new();
    let mut error = None;
    let mut ambiguous = HashSet::new();
    for (id, function) in functions.iter().enumerate() {
        match signatures.entry(function.name.text) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(Signature {
                    id,
                    site: function.name.site,
                    parameters: function.parameters.iter().map(|(ty, _)| *ty).collect(),
                    result: function.result,
                });
            }
            std::collections::hash_map::Entry::Occupied(_) => {
                ambiguous.insert(function.name.text);
                error.get_or_insert_with(|| {
                    function
                        .name
                        .site
                        .error(format!("duplicate function `{}`", function.name.text))
                });
            }
        }
    }
    signatures.retain(|name, _| !ambiguous.contains(name));
    (signatures, error)
}

pub fn check(functions: &[ast::Function<'_>]) -> Result<ir::Program, Error> {
    let (signatures, duplicate) = signatures(functions);
    if let Some(error) = duplicate {
        return Err(error);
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
        let (body, returns) = check_function(&signatures, function, None)?;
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

#[derive(Default)]
pub struct Facts {
    pub bindings: HashMap<Site, Option<Type>>,
    pub references: Vec<(Site, Site)>,
}

pub fn facts(functions: &[ast::Function<'_>]) -> Facts {
    let (signatures, _) = signatures(functions);
    let mut facts = Facts::default();
    for function in functions {
        // Do not gate editor navigation on entry-point requirements or other bodies.
        let _ = check_function(&signatures, function, Some(&mut facts));
    }
    facts
}

fn check_function<'a>(
    signatures: &Signatures<'a>,
    function: &ast::Function<'a>,
    facts: Option<&mut Facts>,
) -> Result<(Vec<ir::Statement>, bool), Error> {
    let mut checker = Checker {
        signatures,
        result: function.result,
        next_local: 0,
        facts,
    };
    let mut scope = Scope::new();
    for &(ty, name) in &function.parameters {
        let bound = checker.bind(&mut scope, name, Some(ty), Range::full(ty));
        checker.keep_going(bound)?;
    }
    checker.block(&function.body, &mut scope)
}

struct Checker<'a, 'b> {
    signatures: &'b Signatures<'a>,
    result: Type,
    next_local: ir::Local,
    facts: Option<&'b mut Facts>,
}
impl<'a> Checker<'a, '_> {
    fn keep_going<T>(&self, result: Result<T, Error>) -> Result<Option<T>, Error> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(_) if self.facts.is_some() => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn reference(&mut self, site: Site, declaration: Site) {
        if let Some(facts) = &mut self.facts {
            facts.references.push((site, declaration));
        }
    }

    fn bind(
        &mut self,
        scope: &mut Scope<'a>,
        name: Token<'a>,
        ty: Option<Type>,
        range: Option<Range>,
    ) -> Result<ir::Local, Error> {
        if scope.contains_key(name.text) {
            return Err(name
                .site
                .error(format!("duplicate binding `{}`", name.text)));
        }
        let id = self.next_local;
        self.next_local += 1;
        let site = name.site;
        scope.insert(
            name.text,
            Binding {
                id,
                site,
                ty,
                range,
            },
        );
        if let Some(facts) = &mut self.facts {
            facts.bindings.insert(site, ty);
        }
        Ok(id)
    }
    fn block(
        &mut self,
        block: &ast::Block<'a>,
        scope: &mut Scope<'a>,
    ) -> Result<(Vec<ir::Statement>, bool), Error> {
        let mut body = Vec::new();
        let mut returns = false;
        for statement in &block.statements {
            let checked = self.statement(statement, scope);
            if let Some(checked) = self.keep_going(checked)?.flatten() {
                returns |= matches!(checked, ir::Statement::Return(_));
                body.push(checked);
            }
        }
        Ok((body, returns))
    }
    fn statement(
        &mut self,
        statement: &ast::Statement<'a>,
        scope: &mut Scope<'a>,
    ) -> Result<Option<ir::Statement>, Error> {
        let checked = match statement {
            ast::Statement::Define(name, annotation, expression, _) => {
                let evaluated = self.expression(scope, expression);
                let value = self.keep_going(evaluated)?;
                let ty = annotation.or_else(|| value.as_ref().map(|(value, _)| value.ty));
                let value = value
                    .zip(ty)
                    .map(|((value, range), ty)| exact(value, range, ty).map(|value| (value, range)))
                    .transpose();
                let value = self.keep_going(value)?.flatten();
                let id = self.bind(
                    scope,
                    *name,
                    ty,
                    value.as_ref().and_then(|(_, range)| *range),
                )?;
                return Ok(value.map(|(value, _)| ir::Statement::Define(id, value)));
            }
            ast::Statement::If(condition, branch) => {
                let checked = self.check_condition(scope, condition);
                let checked = self.keep_going(checked)?;
                let mut taken = scope.clone();
                if checked.is_some() {
                    refine(&mut taken, condition, true);
                }
                let (branch, exits) = self.block(branch, &mut taken)?;
                if exits && checked.is_some() {
                    refine(scope, condition, false);
                }
                return Ok(checked.map(|checked| ir::Statement::If(checked, branch)));
            }
            ast::Statement::WriteLine(receiver, arg) => {
                let (process, range) = self.atom(scope, Atom::Name(*receiver))?;
                let process = exact(process, range, Type::Process)?;
                let (value, range) = self.atom(scope, *arg)?;
                ir::Statement::WriteLine(process, exact(value, range, Type::Int32)?)
            }
            ast::Statement::Return(value) => {
                let (value, range) = self.expression(scope, value)?;
                ir::Statement::Return(exact(value, range, self.result)?)
            }
        };
        Ok(Some(checked))
    }
    fn expression(
        &mut self,
        scope: &Scope<'a>,
        expression: &ast::Expression<'a>,
    ) -> Result<(ir::Expression, Option<Range>), Error> {
        match expression {
            ast::Expression::Atom(value) => self.atom(scope, *value),
            ast::Expression::Call(name, args) => {
                let Some(sig) = self.signatures.get(name.text) else {
                    if self.facts.is_some() {
                        for arg in args {
                            let _ = self.atom(scope, *arg);
                        }
                    }
                    return Err(name.site.error(format!("unknown function `{}`", name.text)));
                };
                self.reference(name.site, sig.site);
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
                        let (arg, range) = self.atom(scope, *arg)?;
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
    fn atom(
        &mut self,
        scope: &Scope<'_>,
        value: Atom<'_>,
    ) -> Result<(ir::Expression, Option<Range>), Error> {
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
                self.reference(name.site, binding.site);
                let ty = binding
                    .ty
                    .ok_or_else(|| name.site.error("binding has no known type"))?;
                (ty, Op::Read(binding.id), binding.range)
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
    fn check_condition(
        &mut self,
        scope: &Scope<'_>,
        condition: &ast::Condition<'_>,
    ) -> Result<ir::Condition, Error> {
        condition
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|(left, op, right)| {
                        let (left, _) = self.atom(scope, *left)?;
                        let (right, _) = self.atom(scope, *right)?;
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

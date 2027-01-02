use std::collections::HashMap;

use crate::ir::{self, DivisionRisk, Operation as Op};
use crate::model::{Arithmetic, Compare, Type};
use crate::syntax::{self as ast, Token};
use crate::{Error, Site};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Range {
    min: i64,
    max: i64,
    /// Zero is excluded although it lies between `min` and `max`.
    hole: bool,
}
impl Range {
    /// A range from `min` to `max`, without zero if `nonzero`. None if that leaves nothing.
    fn new(min: i64, max: i64, nonzero: bool) -> Option<Self> {
        let min = if nonzero && min == 0 { 1 } else { min };
        let max = if nonzero && max == 0 { -1 } else { max };
        let hole = nonzero && min < 0 && max > 0;
        (min <= max).then_some(Self { min, max, hole })
    }
    fn nonzero(self) -> bool {
        self.hole || self.min > 0 || self.max < 0
    }
    const fn full(ty: Type) -> Option<Self> {
        match ty {
            Type::Int32 => Some(Self {
                min: i32::MIN as i64,
                max: i32::MAX as i64,
                hole: false,
            }),
            Type::Int64 => Some(Self {
                min: i64::MIN,
                max: i64::MAX,
                hole: false,
            }),
            Type::Process => None,
        }
    }
    fn exact(number: i64) -> Self {
        Self {
            min: number,
            max: number,
            hole: false,
        }
    }
    fn fits(self, target: Self) -> bool {
        target.min <= self.min && self.max <= target.max
    }
    fn union(self, other: Self) -> Self {
        let min = self.min.min(other.min);
        let max = self.max.max(other.max);
        let nonzero = self.nonzero() && other.nonzero();
        Self {
            min,
            max,
            hole: nonzero && min < 0 && max > 0,
        }
    }
    /// What is left of this range when `value op other` holds, or None if it never can.
    fn refine(self, op: Compare, other: Self) -> Option<Self> {
        let (mut min, mut max) = (Some(self.min), Some(self.max));
        let mut nonzero = self.nonzero();
        match op {
            Compare::Lt => max = other.max.checked_sub(1).map(|n| n.min(self.max)),
            Compare::Gt => min = other.min.checked_add(1).map(|n| n.max(self.min)),
            Compare::Le => max = Some(other.max.min(self.max)),
            Compare::Ge => min = Some(other.min.max(self.min)),
            Compare::Eq => return self.intersect(other),
            // A range can leave out zero or an endpoint, but no other value.
            Compare::Ne => {
                if other.min == other.max {
                    nonzero |= other.min == 0;
                    if other.min == self.min {
                        min = other.min.checked_add(1);
                    }
                    if other.min == self.max {
                        max = other.min.checked_sub(1);
                    }
                }
            }
        }
        match (min, max) {
            (Some(min), Some(max)) => Self::new(min, max, nonzero),
            _ => None,
        }
    }
    fn intersect(self, other: Self) -> Option<Self> {
        let min = self.min.max(other.min);
        let max = self.max.min(other.max);
        Self::new(min, max, self.nonzero() || other.nonzero())
    }
    /// The smallest and largest mathematical results, which may lie outside Int64.
    fn combine(self, op: Arithmetic, other: Self) -> (i128, i128) {
        let (a, b) = (i128::from(self.min), i128::from(self.max));
        let (c, d) = (i128::from(other.min), i128::from(other.max));
        match op {
            Arithmetic::Add => (a + c, b + d),
            Arithmetic::Subtract => (a - d, b - c),
            Arithmetic::Multiply => {
                let corners = [a * c, a * d, b * c, b * d];
                corners
                    .into_iter()
                    .fold((corners[0], corners[0]), |(min, max), n| {
                        (min.min(n), max.max(n))
                    })
            }
            // Rounding toward zero is monotonic in each operand while the divisor keeps its
            // sign, so the extremes are at the ends of its negative and positive parts.
            Arithmetic::Divide => {
                let negative = (c < 0).then(|| [c, d.min(-1)]);
                let positive = (d > 0).then(|| [c.max(1), d]);
                negative
                    .into_iter()
                    .chain(positive)
                    .flatten()
                    .flat_map(|divisor| [a / divisor, b / divisor])
                    .fold(None, |found: Option<(i128, i128)>, n| {
                        Some(found.map_or((n, n), |(min, max)| (min.min(n), max.max(n))))
                    })
                    // Only a zero divisor is left, which never produces a value.
                    .unwrap_or((0, 0))
            }
            // The remainder has the dividend's sign, and is smaller than the divisor.
            Arithmetic::Remainder => {
                let largest = (c.abs().max(d.abs()) - 1).max(0);
                if a == b && c == d && c != 0 {
                    (a % c, a % c)
                } else {
                    (a.min(0).max(-largest), b.max(0).min(largest))
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Binding {
    id: ir::Local,
    ty: Type,
    range: Option<Range>,
    mutable: bool,
}
type Scope<'a> = HashMap<&'a str, Binding>;
/// Each level of loop is explored several times, inside each exploration of the level around it.
const MAX_LOOP_DEPTH: usize = 6;
const EXACT_PASSES: usize = 2;
struct Signature {
    id: ir::FunctionId,
    parameters: Vec<Type>,
    result: Type,
}
type Signatures<'a> = HashMap<&'a str, Signature>;

struct Value {
    expression: ir::Expression,
    range: Option<Range>,
    /// The type an inferred local gets. Arithmetic is evaluated in Int64, but its natural
    /// type is the wider of its operands' types.
    natural: Type,
}
/// One side of a comparison, as far as range refinement cares.
#[derive(Clone, Copy)]
struct Side {
    local: Option<ir::Local>,
    range: Range,
}
type Facts = Vec<Vec<(Side, Compare, Side)>>;

/// What the checker knows about the value at one place in the source.
#[derive(Debug, PartialEq, Eq)]
pub struct Note {
    pub site: Site,
    pub title: String,
    /// The proven range, or empty for a value that is not a number.
    pub detail: String,
}
fn note(site: Site, title: String, range: Option<Range>) -> Note {
    let bound = |n: i64| match n {
        i64::MIN => "Int64.min".to_string(),
        i64::MAX => "Int64.max".to_string(),
        n if n == i32::MIN.into() => "Int32.min".to_string(),
        n if n == i32::MAX.into() => "Int32.max".to_string(),
        n => n.to_string(),
    };
    let mut detail = range.map_or_else(String::new, |range| {
        if range.min == range.max {
            format!("Always {}", bound(range.min))
        } else {
            format!("Range: {} to {}", bound(range.min), bound(range.max))
        }
    });
    if range.is_some_and(|range| range.hole) {
        detail.push_str(", not 0");
    }
    Note {
        site,
        title,
        detail,
    }
}

/// `notes` is filled as far as checking gets, including when it fails.
pub fn check(functions: &[ast::Function<'_>], notes: &mut Vec<Note>) -> Result<ir::Program, Error> {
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
            unproven: false,
            exploring: false,
            loops: 0,
            notes: Vec::new(),
        };
        let body = checker.function(function);
        notes.append(&mut checker.notes);
        let (body, returns) = body?;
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
    /// Inside an `unproven` block, what cannot be proven is checked at runtime instead.
    unproven: bool,
    /// Finding a loop's ranges: nothing is rejected for lack of proof, and the output is
    /// thrown away. The loop is checked for real once the ranges are known.
    exploring: bool,
    /// How many loops enclose this point.
    loops: usize,
    notes: Vec<Note>,
}
impl<'a> Checker<'a, '_> {
    fn function(
        &mut self,
        function: &ast::Function<'a>,
    ) -> Result<(Vec<ir::Statement>, bool), Error> {
        let mut scope = Scope::new();
        for &(ty, name) in &function.parameters {
            self.bind(&mut scope, name, ty, Range::full(ty), false)?;
        }
        self.block(&function.body, &mut scope)
    }
    fn note_name(&mut self, name: Token<'_>, ty: Type, range: Option<Range>) {
        let title = format!("{}: {ty}", name.text);
        self.notes.push(note(name.site, title, range));
    }
    fn bind(
        &mut self,
        scope: &mut Scope<'a>,
        name: Token<'a>,
        ty: Type,
        range: Option<Range>,
        mutable: bool,
    ) -> Result<ir::Local, Error> {
        if scope.contains_key(name.text) {
            return Err(name
                .site
                .error(format!("duplicate binding `{}`", name.text)));
        }
        let id = self.next_local;
        self.next_local += 1;
        self.note_name(name, ty, range);
        let binding = Binding {
            id,
            ty,
            range,
            mutable,
        };
        scope.insert(name.text, binding);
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
                ast::Statement::Define(name, mutable, annotation, value) => {
                    let value = self.expression(scope, value)?;
                    let ty = annotation.unwrap_or(value.natural);
                    // After conversion, or its runtime check, the value is within the type.
                    let range = stored(value.range, ty);
                    let value = self.exact(value, ty)?;
                    ir::Statement::Define(self.bind(scope, *name, ty, range, *mutable)?, value)
                }
                ast::Statement::Assign(name, value) => {
                    let value = self.expression(scope, value)?;
                    let target = scope.get(name.text).copied().ok_or_else(|| {
                        name.site.error(format!("unknown binding `{}`", name.text))
                    })?;
                    if !target.mutable {
                        let problem = format!("`{}` is not mutable", name.text);
                        return Err(name.site.error(problem));
                    }
                    let range = stored(value.range, target.ty);
                    let value = self.exact(value, target.ty)?;
                    self.note_name(*name, target.ty, range);
                    if let Some(binding) = scope.get_mut(name.text) {
                        binding.range = range;
                    }
                    ir::Statement::Assign(target.id, value)
                }
                ast::Statement::While(condition, body) => {
                    if self.loops == MAX_LOOP_DEPTH {
                        let (left, ..) = &condition[0][0];
                        let site = self.expression(scope, left)?.expression.site;
                        return Err(site.error("loops nested too deeply"));
                    }
                    self.loops += 1;
                    let head = self.loop_head(scope, condition, body)?;
                    *scope = head;
                    let (checked, facts) = self.condition(scope, condition)?;
                    let mut inside = scope.clone();
                    refine(&mut inside, &facts, true);
                    let (body, _) = self.block(body, &mut inside)?;
                    self.loops -= 1;
                    // The loop ends only when the condition is false.
                    refine(scope, &facts, false);
                    ir::Statement::While(checked, body)
                }
                ast::Statement::If(condition, branch) => {
                    let (checked, facts) = self.condition(scope, condition)?;
                    let mut taken = scope.clone();
                    refine(&mut taken, &facts, true);
                    let (branch, exits) = self.block(branch, &mut taken)?;
                    // What follows is reached by skipping the branch, or by finishing it.
                    let possible = refine(scope, &facts, false);
                    if !exits {
                        if possible {
                            join(scope, &taken);
                        } else {
                            for (name, binding) in scope.iter_mut() {
                                binding.range = taken[name].range;
                            }
                        }
                    }
                    ir::Statement::If(checked, branch)
                }
                ast::Statement::Unproven(block) => {
                    let outer = std::mem::replace(&mut self.unproven, true);
                    let mut inner = scope.clone();
                    let (block, exits) = self.block(block, &mut inner)?;
                    self.unproven = outer;
                    // The block always runs, so what it learned about outer bindings holds.
                    for (name, binding) in scope.iter_mut() {
                        binding.range = inner[name].range;
                    }
                    returns |= exits;
                    body.extend(block);
                    continue;
                }
                ast::Statement::WriteLine(receiver, arg) => {
                    let process = binding(scope, *receiver)?;
                    let process = self.exact(process, Type::Process)?;
                    let value = self.expression(scope, arg)?;
                    ir::Statement::WriteLine(process, self.exact(value, Type::Int32)?)
                }
                ast::Statement::Return(value) => {
                    let value = self.expression(scope, value)?;
                    returns = true;
                    ir::Statement::Return(self.exact(value, self.result)?)
                }
            };
            body.push(checked);
        }
        Ok((body, returns))
    }
    /// The ranges that hold every time the loop's condition is about to be tested.
    fn loop_head(
        &mut self,
        entry: &Scope<'a>,
        condition: &ast::Condition<'a>,
        body: &[ast::Statement<'a>],
    ) -> Result<Scope<'a>, Error> {
        let (exploring, next_local, notes) = (self.exploring, self.next_local, self.notes.len());
        self.exploring = true;
        // Follow the first passes exactly, then let any bound still moving go to its limit.
        let mut head = entry.clone();
        for round in 0.. {
            let Some(after) = self.pass(&head, condition, body)? else {
                break;
            };
            let mut next = head.clone();
            join(&mut next, &after);
            if same_ranges(&head, &next) {
                break;
            }
            if round >= EXACT_PASSES {
                widen(&head, &mut next);
            }
            head = next;
        }
        // One more pass from those wide ranges usually brings the limits back in.
        let mut narrowed = entry.clone();
        if let Some(after) = self.pass(&head, condition, body)? {
            join(&mut narrowed, &after);
        }
        let mut again = narrowed.clone();
        if let Some(after) = self.pass(&narrowed, condition, body)? {
            join(&mut again, &after);
        }
        if same_ranges(&narrowed, &again) {
            head = narrowed;
        }
        self.exploring = exploring;
        self.next_local = next_local;
        self.notes.truncate(notes);
        Ok(head)
    }
    /// The ranges after one pass, or None if no pass gets back to the condition.
    fn pass(
        &mut self,
        head: &Scope<'a>,
        condition: &ast::Condition<'a>,
        body: &[ast::Statement<'a>],
    ) -> Result<Option<Scope<'a>>, Error> {
        let (_, facts) = self.condition(head, condition)?;
        let mut inside = head.clone();
        if !refine(&mut inside, &facts, true) {
            return Ok(None);
        }
        let (_, returns) = self.block(body, &mut inside)?;
        Ok((!returns).then_some(inside))
    }
    fn expression(
        &mut self,
        scope: &Scope<'a>,
        expression: &ast::Expression<'a>,
    ) -> Result<Value, Error> {
        match expression {
            ast::Expression::Number(n, site) => {
                let ty = if i32::try_from(*n).is_ok() {
                    Type::Int32
                } else {
                    Type::Int64
                };
                Ok(value(ty, *site, Op::Number(*n), Some(Range::exact(*n))))
            }
            ast::Expression::Name(name) => {
                let value = binding(scope, *name)?;
                self.note_name(*name, value.natural, value.range);
                Ok(value)
            }
            ast::Expression::Call(name, args) => {
                let signatures = self.signatures;
                let sig = signatures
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
                        let arg = self.expression(scope, arg)?;
                        self.exact(arg, *ty)
                    })
                    .collect::<Result<_, _>>()?;
                Ok(value(
                    sig.result,
                    name.site,
                    Op::Call(sig.id, args),
                    Range::full(sig.result),
                ))
            }
            ast::Expression::Arithmetic(op, site, left, right) => {
                let left = self.expression(scope, left)?;
                let right = self.expression(scope, right)?;
                let (Some(a), Some(b)) = (left.range, right.range) else {
                    return Err(site.error("arithmetic requires integers"));
                };
                let symbol = op.symbol();
                let divides = matches!(op, Arithmetic::Divide | Arithmetic::Remainder);
                let by_zero = divides && !b.nonzero();
                if by_zero && !self.exploring {
                    if b == Range::exact(0) {
                        return Err(site.error(format!("`{symbol}` always divides by zero")));
                    }
                    if !self.unproven {
                        return Err(site.error(format!(
                            "cannot prove the divisor of `{symbol}` is not zero"
                        )));
                    }
                }
                let (min, max) = a.combine(*op, b);
                let overflows = min < i64::MIN.into() || max > i64::MAX.into();
                if overflows && !self.unproven && !self.exploring {
                    return Err(
                        site.error(format!("cannot prove `{symbol}` does not overflow Int64"))
                    );
                }
                if !self.exploring && (min > i64::MAX.into() || max < i64::MIN.into()) {
                    return Err(site.error(format!("`{symbol}` always overflows Int64")));
                }
                // A result that survives the runtime check is within Int64.
                let clamp = |n: i128| n.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
                // A product of nonzero values is nonzero.
                let nonzero = matches!(op, Arithmetic::Multiply) && a.nonzero() && b.nonzero();
                let range = Range::new(clamp(min), clamp(max), nonzero)
                    .unwrap_or_else(|| Range::exact(clamp(min)));
                let title = format!("Result of `{symbol}`");
                self.notes.push(note(*site, title, Some(range)));
                let natural = if left.natural == Type::Int32 && right.natural == Type::Int32 {
                    Type::Int32
                } else {
                    Type::Int64
                };
                let left = Box::new(self.exact(left, Type::Int64)?);
                let right = Box::new(self.exact(right, Type::Int64)?);
                // C cannot evaluate this remainder, though its result, zero, is in range.
                let traps = matches!(op, Arithmetic::Remainder)
                    && a.min == i64::MIN
                    && b.min <= -1
                    && b.max >= -1;
                let risk = match (by_zero, overflows) {
                    (true, true) => Some(DivisionRisk::ZeroOrOverflow),
                    (true, false) => Some(DivisionRisk::Zero),
                    (false, true) if divides => Some(DivisionRisk::Overflow),
                    _ => None,
                };
                let operation = match risk {
                    Some(risk) => Op::CheckedDivision(*op, risk, left, right),
                    None if overflows => Op::CheckedArithmetic(*op, left, right),
                    None if traps => Op::GuardedRemainder(left, right),
                    None => Op::Arithmetic(*op, left, right),
                };
                Ok(Value {
                    natural,
                    ..value(Type::Int64, *site, operation, Some(range))
                })
            }
        }
    }
    fn condition(
        &mut self,
        scope: &Scope<'a>,
        condition: &ast::Condition<'a>,
    ) -> Result<(ir::Condition, Facts), Error> {
        let mut checked = Vec::new();
        let mut facts = Vec::new();
        for group in condition {
            let mut terms = Vec::new();
            let mut known = Vec::new();
            for (left, op, right) in group {
                let left = self.expression(scope, left)?;
                let right = self.expression(scope, right)?;
                let (Some(a), Some(b)) = (left.range, right.range) else {
                    let process = if left.range.is_none() { left } else { right };
                    return Err(process
                        .expression
                        .site
                        .error("comparison requires integers"));
                };
                known.push((side(&left, a), *op, side(&right, b)));
                // Mixed widths are compared as Int64.
                let ty = if left.expression.ty == right.expression.ty {
                    left.expression.ty
                } else {
                    Type::Int64
                };
                terms.push((self.exact(left, ty)?, *op, self.exact(right, ty)?));
            }
            checked.push(terms);
            facts.push(known);
        }
        Ok((checked, facts))
    }
    fn exact(&self, value: Value, target: Type) -> Result<ir::Expression, Error> {
        let Value {
            expression, range, ..
        } = value;
        let (fits, possible) = match (range, Range::full(target)) {
            (Some(range), Some(destination)) => (
                range.fits(destination),
                range.intersect(destination).is_some(),
            ),
            _ if expression.ty == target => (true, true),
            _ => {
                return Err(expression
                    .site
                    .error(format!("expected {target}, got {}", expression.ty)))
            }
        };
        if !(fits || self.exploring || self.unproven && possible) {
            let subject = match expression.operation {
                Op::Arithmetic(..)
                | Op::CheckedArithmetic(..)
                | Op::CheckedDivision(..)
                | Op::GuardedRemainder(..) => "the result".to_string(),
                _ => expression.ty.to_string(),
            };
            let problem = if self.unproven {
                format!("{subject} can never fit in {target}")
            } else {
                format!("cannot prove {subject} fits in {target}")
            };
            return Err(expression.site.error(problem));
        }
        // A value of the same type needs no conversion: its type already bounds it.
        if expression.ty == target {
            return Ok(expression);
        }
        let site = expression.site;
        let inner = Box::new(expression);
        Ok(ir::Expression {
            ty: target,
            site,
            operation: if fits {
                Op::ConvertExact(inner)
            } else {
                Op::ConvertChecked(inner)
            },
        })
    }
}

fn value(ty: Type, site: Site, operation: Op, range: Option<Range>) -> Value {
    Value {
        expression: ir::Expression {
            ty,
            site,
            operation,
        },
        range,
        natural: ty,
    }
}
fn binding(scope: &Scope<'_>, name: Token<'_>) -> Result<Value, Error> {
    let binding = scope
        .get(name.text)
        .ok_or_else(|| name.site.error(format!("unknown binding `{}`", name.text)))?;
    Ok(value(
        binding.ty,
        name.site,
        Op::Read(binding.id),
        binding.range,
    ))
}
fn side(value: &Value, range: Range) -> Side {
    let local = match value.expression.operation {
        Op::Read(id) => Some(id),
        _ => None,
    };
    Side { local, range }
}
/// The range of a variable after storing a value that was proven or checked to fit its type.
fn stored(range: Option<Range>, ty: Type) -> Option<Range> {
    let full = Range::full(ty)?;
    Some(
        range
            .and_then(|range| range.intersect(full))
            .unwrap_or(full),
    )
}
/// Widens each range in `scope` to also cover its range in `other`.
fn join(scope: &mut Scope<'_>, other: &Scope<'_>) {
    for (name, binding) in scope.iter_mut() {
        binding.range = binding
            .range
            .zip(other[name].range)
            .map(|(a, b)| a.union(b));
    }
}
fn same_ranges(a: &Scope<'_>, b: &Scope<'_>) -> bool {
    a.iter()
        .all(|(name, binding)| binding.range == b[name].range)
}
/// Sends each bound that grew since `before` to its type's limit, so loops settle quickly.
fn widen(before: &Scope<'_>, next: &mut Scope<'_>) {
    for (name, binding) in next.iter_mut() {
        let full = Range::full(binding.ty);
        if let (Some(old), Some(new), Some(full)) = (before[name].range, binding.range, full) {
            let min = if new.min < old.min { full.min } else { new.min };
            let max = if new.max > old.max { full.max } else { new.max };
            binding.range = Range::new(min, max, new.nonzero());
        }
    }
}
/// Narrows `scope` to where the condition is `truth`. Returns false if that is impossible.
fn refine(scope: &mut Scope<'_>, facts: &Facts, truth: bool) -> bool {
    // A true conjunction proves every term. A false disjunction disproves
    // every group, but only single-term groups give a definite comparison.
    if truth && facts.len() != 1 {
        return true;
    }
    let mut possible = true;
    for group in facts {
        if !truth && group.len() != 1 {
            continue;
        }
        for &(left, op, right) in group {
            let op = if truth { op } else { op.negate() };
            for (side, op, other) in [(left, op, right), (right, op.reverse(), left)] {
                let Some(local) = side.local else { continue };
                for binding in scope.values_mut().filter(|binding| binding.id == local) {
                    let Some(range) = binding.range else { continue };
                    // The other side may itself be a variable narrowed by an earlier term.
                    match range.refine(op, other.range) {
                        Some(narrowed) => binding.range = Some(narrowed),
                        None => possible = false,
                    }
                }
            }
        }
    }
    possible
}

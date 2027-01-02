use crate::model::{Arithmetic, Compare, Type};
use crate::Site;

/// Why a division that was not proven safe can fail.
#[derive(Clone, Copy)]
pub enum DivisionRisk {
    Zero,
    Overflow,
    ZeroOrOverflow,
}

pub type Local = usize;
pub type FunctionId = usize;

pub struct Expression {
    pub ty: Type,
    pub site: Site,
    pub operation: Operation,
}
pub enum Operation {
    Number(i64),
    Read(Local),
    Call(FunctionId, Vec<Expression>),
    ConvertExact(Box<Expression>),
    /// Int64 operands, proven not to overflow or divide by zero.
    Arithmetic(Arithmetic, Box<Expression>, Box<Expression>),
    /// A narrowing that was not proven; stops the program if the value does not fit.
    ConvertChecked(Box<Expression>),
    /// Int64 operands that may overflow; stops the program if they do.
    CheckedArithmetic(Arithmetic, Box<Expression>, Box<Expression>),
    /// Int64 `/` or `%` that may fail; stops the program if it does.
    CheckedDivision(Arithmetic, DivisionRisk, Box<Expression>, Box<Expression>),
    /// Int64 `%` with a proven nonzero divisor, where `Int64.min % -1` is possible. The result
    /// is zero, but the machine's division instruction cannot compute it.
    GuardedRemainder(Box<Expression>, Box<Expression>),
}
pub type Condition = Vec<Vec<(Expression, Compare, Expression)>>;
pub enum Statement {
    Define(Local, Expression),
    Assign(Local, Expression),
    While(Condition, Vec<Statement>),
    If(Condition, Vec<Statement>),
    WriteLine(Expression, Expression),
    Return(Expression),
}
pub struct Function {
    pub parameters: Vec<Type>,
    pub result: Type,
    pub body: Vec<Statement>,
}
pub struct Program {
    pub entry: FunctionId,
    pub functions: Vec<Function>,
}

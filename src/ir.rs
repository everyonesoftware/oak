use crate::model::{Arithmetic, Compare, Type};
use crate::Site;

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
    /// Int64 operands, proven not to overflow.
    Arithmetic(Arithmetic, Box<Expression>, Box<Expression>),
    /// A narrowing that was not proven; stops the program if the value does not fit.
    ConvertChecked(Box<Expression>),
    /// Int64 operands that may overflow; stops the program if they do.
    CheckedArithmetic(Arithmetic, Box<Expression>, Box<Expression>),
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

use crate::model::{Compare, Type};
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
}
pub type Condition = Vec<Vec<(Expression, Compare, Expression)>>;
pub enum Statement {
    Define(Local, Expression),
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

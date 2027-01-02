use crate::{Error, Site};

use crate::model::{Arithmetic, Compare, Type};

#[derive(Clone, Copy)]
pub struct Token<'a> {
    pub text: &'a str,
    pub site: Site,
}
pub enum Expression<'a> {
    Number(i64, Site),
    Name(Token<'a>),
    Call(Token<'a>, Vec<Expression<'a>>),
    Arithmetic(Arithmetic, Site, Box<Expression<'a>>, Box<Expression<'a>>),
}
pub type Comparison<'a> = (Expression<'a>, Compare, Expression<'a>);
// Disjunction of conjunctions; evaluation is left-to-right and short-circuiting.
pub type Condition<'a> = Vec<Vec<Comparison<'a>>>;
pub enum Statement<'a> {
    /// The flag says whether the binding is `mutable`.
    Define(Token<'a>, bool, Option<Type>, Expression<'a>),
    Assign(Token<'a>, Expression<'a>),
    While(Condition<'a>, Vec<Statement<'a>>),
    If(Condition<'a>, Vec<Statement<'a>>),
    Unproven(Vec<Statement<'a>>),
    WriteLine(Token<'a>, Expression<'a>),
    Return(Expression<'a>),
}
pub struct Function<'a> {
    pub name: Token<'a>,
    pub parameters: Vec<(Type, Token<'a>)>,
    pub result: Type,
    pub body: Vec<Statement<'a>>,
}
fn lex(source: &str) -> Result<Vec<Token<'_>>, Error> {
    let mut tokens = Vec::new();
    let (mut line, mut column) = (1, 1);
    let mut rest = source;
    while let Some(first) = rest.chars().next() {
        let site = Site { line, column };
        if first.is_ascii_whitespace() {
            rest = &rest[1..];
            if first == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            continue;
        }
        if rest.starts_with("//") {
            rest = rest.find('\n').map_or("", |end| &rest[end..]);
            continue;
        }
        let len = if first.is_ascii_alphabetic() || first == '_' {
            rest.bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                .count()
        } else if first.is_ascii_digit() {
            rest.bytes().take_while(u8::is_ascii_digit).count()
        } else if ["->", ":=", "<=", ">=", "==", "!=", "||", "&&"]
            .iter()
            .any(|p| rest.starts_with(p))
        {
            2
        } else if "(){}.,;:=<>-+*/%".contains(first) {
            1
        } else {
            return Err(site.error(format!("unexpected character {first:?}")));
        };
        tokens.push(Token {
            text: &rest[..len],
            site,
        });
        rest = &rest[len..];
        column += len;
    }
    tokens.push(Token {
        text: "",
        site: Site { line, column },
    });
    Ok(tokens)
}
pub fn parse(source: &str) -> Result<Vec<Function<'_>>, Error> {
    let mut parser = Parser {
        tokens: lex(source)?,
        index: 0,
        nesting: 0,
        operators: 0,
    };
    let mut functions = Vec::new();
    while !parser.at("") {
        functions.push(parser.function()?);
    }
    Ok(functions)
}
struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    index: usize,
    // Both bound the depth of expression trees, which later passes walk recursively.
    nesting: usize,
    operators: usize,
}
impl<'a> Parser<'a> {
    fn current(&self) -> Token<'a> {
        self.tokens[self.index]
    }
    fn at(&self, text: &str) -> bool {
        self.current().text == text
    }
    fn bump(&mut self) -> Token<'a> {
        let token = self.current();
        if !token.text.is_empty() {
            self.index += 1;
        }
        token
    }
    fn eat(&mut self, text: &str) -> bool {
        if self.at(text) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, text: &str) -> Result<(), Error> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(self.current().site.error(format!("expected `{text}`")))
        }
    }
    fn name(&mut self) -> Result<Token<'a>, Error> {
        let token = self.bump();
        if token
            .text
            .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && !matches!(
                token.text,
                "function"
                    | "return"
                    | "if"
                    | "unproven"
                    | "while"
                    | "mutable"
                    | "Int32"
                    | "Int64"
                    | "CurrentProcess"
            )
        {
            Ok(token)
        } else {
            Err(token.site.error("expected an identifier"))
        }
    }
    fn ty(&mut self) -> Result<Type, Error> {
        let token = self.bump();
        match token.text {
            "Int32" => Ok(Type::Int32),
            "Int64" => Ok(Type::Int64),
            "CurrentProcess" => Ok(Type::Process),
            _ => Err(token.site.error("expected Int32, Int64, or CurrentProcess")),
        }
    }
    fn list<T>(&mut self, item: impl Fn(&mut Self) -> Result<T, Error>) -> Result<Vec<T>, Error> {
        self.expect("(")?;
        let mut items = Vec::new();
        if !self.at(")") {
            loop {
                items.push(item(self)?);
                if !self.eat(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        Ok(items)
    }
    fn function(&mut self) -> Result<Function<'a>, Error> {
        self.expect("function")?;
        let name = self.name()?;
        let parameters = self.list(|p| {
            let name = p.name()?;
            p.expect(":")?;
            Ok((p.ty()?, name))
        })?;
        self.expect("->")?;
        let result = self.ty()?;
        let body = self.block(0)?;
        Ok(Function {
            name,
            parameters,
            result,
            body,
        })
    }
    fn block(&mut self, depth: usize) -> Result<Vec<Statement<'a>>, Error> {
        if depth > 64 {
            return Err(self.current().site.error("blocks nested too deeply"));
        }
        self.expect("{")?;
        let mut statements = Vec::new();
        while !self.eat("}") {
            if self.at("") {
                return Err(self.current().site.error("expected `}`"));
            }
            statements.push(self.statement(depth)?);
        }
        Ok(statements)
    }
    fn statement(&mut self, depth: usize) -> Result<Statement<'a>, Error> {
        if self.eat("if") {
            self.expect("(")?;
            let condition = self.condition()?;
            self.expect(")")?;
            return Ok(Statement::If(condition, self.block(depth + 1)?));
        }
        if self.eat("while") {
            self.expect("(")?;
            let condition = self.condition()?;
            self.expect(")")?;
            return Ok(Statement::While(condition, self.block(depth + 1)?));
        }
        if self.eat("unproven") {
            return Ok(Statement::Unproven(self.block(depth + 1)?));
        }
        let statement = if self.eat("return") {
            Statement::Return(self.expression()?)
        } else {
            let mutable = self.eat("mutable");
            let name = self.name()?;
            if self.eat(":=") {
                Statement::Define(name, mutable, None, self.expression()?)
            } else if self.eat(":") {
                let ty = self.ty()?;
                self.expect("=")?;
                Statement::Define(name, mutable, Some(ty), self.expression()?)
            } else if mutable {
                return Err(self
                    .current()
                    .site
                    .error("expected `:` or `:=` after the name"));
            } else if self.eat("=") {
                Statement::Assign(name, self.expression()?)
            } else {
                if !self.at(".") {
                    return Err(self
                        .current()
                        .site
                        .error("expected `:`, `:=`, `=`, or `.` after the name"));
                }
                for part in [".", "getOutputStream", "(", ")", ".", "writeLine", "("] {
                    self.expect(part)?;
                }
                let arg = self.expression()?;
                self.expect(")")?;
                Statement::WriteLine(name, arg)
            }
        };
        self.expect(";")?;
        Ok(statement)
    }
    fn condition(&mut self) -> Result<Condition<'a>, Error> {
        let mut disjunction = Vec::new();
        loop {
            let mut conjunction = Vec::new();
            loop {
                let left = self.expression()?;
                let op = self.bump();
                let compare = match op.text {
                    "<" => Compare::Lt,
                    "<=" => Compare::Le,
                    ">" => Compare::Gt,
                    ">=" => Compare::Ge,
                    "==" => Compare::Eq,
                    "!=" => Compare::Ne,
                    _ => {
                        return Err(op
                            .site
                            .error("expected a comparison; if requires a Boolean condition"))
                    }
                };
                conjunction.push((left, compare, self.expression()?));
                if !self.eat("&&") {
                    break;
                }
            }
            disjunction.push(conjunction);
            if !self.eat("||") {
                return Ok(disjunction);
            }
        }
    }
    fn expression(&mut self) -> Result<Expression<'a>, Error> {
        if self.nesting == 0 {
            self.operators = 0;
        }
        if self.nesting > 64 {
            return Err(self.current().site.error("expression nested too deeply"));
        }
        self.nesting += 1;
        let expression = self.sum();
        self.nesting -= 1;
        expression
    }
    fn sum(&mut self) -> Result<Expression<'a>, Error> {
        let mut left = self.product()?;
        loop {
            let op = match self.current().text {
                "+" => Arithmetic::Add,
                "-" => Arithmetic::Subtract,
                _ => return Ok(left),
            };
            let site = self.operator()?;
            left = Expression::Arithmetic(op, site, Box::new(left), Box::new(self.product()?));
        }
    }
    fn product(&mut self) -> Result<Expression<'a>, Error> {
        let mut left = self.operand()?;
        loop {
            let op = match self.current().text {
                "*" => Arithmetic::Multiply,
                "/" => Arithmetic::Divide,
                "%" => Arithmetic::Remainder,
                _ => return Ok(left),
            };
            let site = self.operator()?;
            left = Expression::Arithmetic(op, site, Box::new(left), Box::new(self.operand()?));
        }
    }
    fn operator(&mut self) -> Result<Site, Error> {
        let site = self.bump().site;
        self.operators += 1;
        if self.operators > 256 {
            return Err(site.error("too many operators in one expression"));
        }
        Ok(site)
    }
    fn operand(&mut self) -> Result<Expression<'a>, Error> {
        let token = self.current();
        if self.eat("(") {
            let inner = self.expression()?;
            self.expect(")")?;
            return Ok(inner);
        }
        let negative = self.eat("-");
        if negative
            || self
                .current()
                .text
                .starts_with(|c: char| c.is_ascii_digit())
        {
            let digits = self.bump();
            let number = digits
                .text
                .parse::<i128>()
                .ok()
                .filter(|n| *n >= 0)
                .and_then(|n| i64::try_from(if negative { -n } else { n }).ok())
                .ok_or_else(|| {
                    token
                        .site
                        .error("expected an integer literal within Int64 range")
                })?;
            return Ok(Expression::Number(number, token.site));
        }
        if matches!(token.text, "Int32" | "Int64") {
            self.bump();
            self.expect(".")?;
            let min = if self.eat("min") {
                true
            } else {
                self.expect("max")?;
                false
            };
            let value = match (token.text, min) {
                ("Int32", true) => i32::MIN.into(),
                ("Int32", false) => i32::MAX.into(),
                (_, true) => i64::MIN,
                (_, false) => i64::MAX,
            };
            return Ok(Expression::Number(value, token.site));
        }
        let name = self.name()?;
        if self.at("(") {
            return Ok(Expression::Call(name, self.list(Self::expression)?));
        }
        Ok(Expression::Name(name))
    }
}

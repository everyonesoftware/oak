mod c;
mod check;
pub mod editor;
mod ir;
mod model;
mod syntax;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub struct Site {
    pub line: usize,
    pub column: usize,
}
impl Site {
    fn error(self, message: impl Into<String>) -> Error {
        Error {
            site: self,
            message: message.into(),
        }
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Error {
    pub site: Site,
    pub message: String,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}:{}: {}",
            self.site.line, self.site.column, self.message
        )
    }
}
impl std::error::Error for Error {}

pub fn compile_to_c(source: &str) -> Result<String, Error> {
    let parsed = syntax::parse(source)?;
    let checked = check::check(&parsed)?;
    Ok(c::emit(&checked))
}

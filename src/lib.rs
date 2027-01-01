mod c;
mod check;
mod diagnose;
mod ir;
mod model;
mod syntax;

pub use check::Note;
pub use diagnose::{diagnose, Diagnostic};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Debug)]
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
    compile_named_to_c(source, "<source>")
}

/// `name` is how failed runtime checks refer to the source file.
pub fn compile_named_to_c(source: &str, name: &str) -> Result<String, Error> {
    let parsed = syntax::parse(source)?;
    let checked = check::check(&parsed, &mut Vec::new())?;
    Ok(c::emit(&checked, name))
}

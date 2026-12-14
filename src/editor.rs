use std::collections::HashMap;

use serde::Serialize;

use crate::model::Type;
use crate::syntax::{self, Block, Statement, Token};
use crate::{check, Error, Site};

#[derive(Serialize)]
pub struct Analysis<'a> {
    diagnostics: Vec<Error>,
    symbols: Vec<Symbol<'a>>,
    references: Vec<Reference>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Function,
    Parameter,
    Local,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Symbol<'a> {
    name: &'a str,
    kind: Kind,
    site: Site,
    #[serde(skip_serializing_if = "Option::is_none")]
    end: Option<Site>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible_from: Option<Site>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visible_until: Option<Site>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    documentation: Option<String>,
    inferred: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    parameters: Option<Vec<String>>,
}

#[derive(Serialize)]
struct Reference {
    site: Site,
    symbol: usize,
}

pub fn analyze(source: &str) -> Analysis<'_> {
    let (functions, syntax_error) = syntax::parse_recovering(source);
    let diagnostic = syntax_error.or_else(|| check::check(&functions).err());
    let facts = check::facts(&functions);
    let mut outline = Outline {
        lines: source.lines().collect(),
        bindings: facts.bindings,
        symbols: Vec::new(),
    };
    for function in &functions {
        let parameters: Vec<_> = function
            .parameters
            .iter()
            .map(|(ty, name)| format!("{}: {ty}", name.text))
            .collect();
        outline.symbols.push(Symbol {
            name: function.name.text,
            kind: Kind::Function,
            site: function.name.site,
            end: Some(function.body.end),
            visible_from: None,
            visible_until: None,
            detail: Some(format!(
                "function {}({}) -> {}",
                function.name.text,
                parameters.join(", "),
                function.result
            )),
            documentation: outline.documentation(function.start),
            inferred: false,
            parameters: Some(parameters),
        });
        for &(_, name) in &function.parameters {
            outline.binding(
                name,
                Kind::Parameter,
                function.body.start,
                function.body.limit,
                false,
            );
        }
        outline.block(&function.body);
    }
    let indices: HashMap<_, _> = outline
        .symbols
        .iter()
        .enumerate()
        .map(|(index, symbol)| (symbol.site, index))
        .collect();
    let references = facts
        .references
        .into_iter()
        .map(|(site, declaration)| Reference {
            site,
            symbol: indices[&declaration],
        })
        .collect();
    Analysis {
        diagnostics: diagnostic.into_iter().collect(),
        symbols: outline.symbols,
        references,
    }
}

struct Outline<'a> {
    lines: Vec<&'a str>,
    bindings: HashMap<Site, Option<Type>>,
    symbols: Vec<Symbol<'a>>,
}

impl<'a> Outline<'a> {
    fn documentation(&self, start: Site) -> Option<String> {
        let (previous, current) = self.lines.split_at(start.line - 1);
        if !current.first()?.get(..start.column - 1)?.trim().is_empty() {
            return None;
        }
        let mut doc: Vec<_> = previous
            .iter()
            .rev()
            .map_while(|line| {
                let text = line.trim_start().strip_prefix("///")?;
                if text.starts_with('/') {
                    return None;
                }
                Some(text.strip_prefix(' ').unwrap_or(text))
            })
            .collect();
        doc.reverse();
        (!doc.is_empty()).then(|| doc.join("\n"))
    }

    fn binding(&mut self, name: Token<'a>, kind: Kind, from: Site, until: Site, inferred: bool) {
        if let Some(ty) = self.bindings.get(&name.site) {
            self.symbols.push(Symbol {
                name: name.text,
                kind,
                site: name.site,
                end: matches!(kind, Kind::Local).then_some(from),
                visible_from: Some(from),
                visible_until: Some(until),
                detail: ty.map(|ty| format!("{}: {ty}", name.text)),
                documentation: self.documentation(name.site),
                inferred,
                parameters: None,
            });
        }
    }

    fn block(&mut self, block: &Block<'a>) {
        for statement in &block.statements {
            match statement {
                Statement::Define(name, annotation, _, end) => {
                    self.binding(*name, Kind::Local, *end, block.limit, annotation.is_none());
                }
                Statement::If(_, branch) => self.block(branch),
                _ => (),
            }
        }
    }
}

use crate::{Span, shex_parser_error::ParseError as ShExParseError};
use nom::error::{ErrorKind, FromExternalError};
use rudof_rdf::rdf_core::RDFError;
use std::{
    fmt::Debug,
    num::{ParseFloatError, ParseIntError},
};
use thiserror::Error;

/// A [`ShExParseError`] at a certain location
#[derive(Debug, Error)]
#[error("Parse error on line {}, column {}: {}\nat {}{}",
  .line, .column,
  .source,
  .fragment,
  format_parse_error_context(.context))]
pub struct LocatedParseError {
    #[source]
    pub source: Box<ShExParseError>,
    pub line: u32,
    pub column: usize,
    pub fragment: String,
    pub context: Vec<LocatedParseError>,
    /// The place in the text, in bytes.
    pub(crate) offset: usize,
}

/// The part of a line that an error shows, in characters before and after its place.
const SHOWN: usize = 80;

impl LocatedParseError {
    /// Completes the column and the fragment with the text that the parser read. This takes as long as the line,
    /// and the parser drops most of its errors, so it is only done for the ones that leave it.
    pub(crate) fn locate(mut self, text: &str) -> Self {
        let (before, after) = text.split_at(self.offset);
        let before = before.rsplit('\n').next().unwrap_or_default();
        self.column = before.chars().count() + 1;
        if !after.is_empty() {
            let after = after.split('\n').next().unwrap_or_default();
            let start = before.char_indices().nth_back(SHOWN - 1).map_or(0, |(at, _)| at);
            let end = after.char_indices().nth(SHOWN).map_or(after.len(), |(at, _)| at);
            let line = format!("{}{}", &before[start..], &after[..end]);
            self.fragment = format!("\"{line}\"\n{}^", "-".repeat(3 + self.column.min(SHOWN + 1)));
        }
        self.context = self.context.into_iter().map(|error| error.locate(text)).collect();
        self
    }

    /// Append another [`LocatedParseError`] as context to this error.
    pub(crate) fn append(&mut self, other: LocatedParseError) {
        self.context.push(other)
    }
}

pub(crate) fn format_parse_error_context(context: &[LocatedParseError]) -> String {
    let mut fragments = Vec::new();

    for error in context {
        let error_string = format!("{error}");
        for line in error_string.split('\n') {
            fragments.push(format!("{}{line}", " ".repeat(2)));
        }
    }

    if fragments.is_empty() {
        String::new()
    } else {
        format!("\nContext:\n{}", fragments.join("\n"))
    }
}

impl nom::error::ParseError<Span<'_>> for LocatedParseError {
    fn from_error_kind(input: Span<'_>, kind: ErrorKind) -> Self {
        ShExParseError::SyntaxError(kind.description().to_owned()).at(input)
    }

    fn append(input: Span<'_>, kind: ErrorKind, other: Self) -> Self {
        let mut error = ShExParseError::SyntaxError(kind.description().to_owned()).at(input);
        error.append(other);
        error
    }
}

impl FromExternalError<Span<'_>, ParseIntError> for LocatedParseError {
    fn from_external_error(input: Span<'_>, _kind: ErrorKind, e: ParseIntError) -> Self {
        ShExParseError::ParseIntError {
            str: input.fragment().to_string(),
            err: e,
        }
        .at(input)
    }
}

impl FromExternalError<Span<'_>, ParseFloatError> for LocatedParseError {
    fn from_external_error(input: Span<'_>, _kind: ErrorKind, e: ParseFloatError) -> Self {
        ShExParseError::ParseFloatError {
            str: input.fragment().to_string(),
            err: e,
        }
        .at(input)
    }
}

impl FromExternalError<Span<'_>, RDFError> for LocatedParseError {
    fn from_external_error(input: Span<'_>, _kind: ErrorKind, e: RDFError) -> Self {
        ShExParseError::RDFError(e).at(input)
    }
}

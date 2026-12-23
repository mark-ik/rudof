use std::fmt::{Display, Formatter};

/// The condition specified by sh:languageIn is that the allowed language tags
/// for each value node are limited by a given list of basic language ranges.
///
/// https://www.w3.org/TR/shacl/#LanguageInConstraintComponent
#[derive(Debug, Clone)]
pub struct LanguageIn {
    langs: Vec<String>,
}

impl LanguageIn {
    pub fn new(langs: Vec<String>) -> Self {
        LanguageIn { langs }
    }

    pub fn langs(&self) -> &[String] {
        &self.langs
    }
}

impl Display for LanguageIn {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "LanguageIn: [{}]", self.langs().join(", "))
    }
}

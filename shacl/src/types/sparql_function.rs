use rudof_iri::IriS;
use rudof_rdf::rdf_core::vocabs::{RdfVocabulary, SparqlVocab};
use std::fmt::{Display, Formatter};
use std::ops::RangeInclusive;

/// A function or an operator of SPARQL that a node expression can call, such as `sparql:concat`.
///
/// See <https://www.w3.org/TR/shacl12-node-expr/#sparql-functions>.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparqlFunction(&'static str);

/// The names of the functions by the number of arguments that they take.
const FUNCTIONS: &[(RangeInclusive<usize>, &[&str])] = &[
    (0..=0, &["now", "rand", "struuid", "uuid"]),
    (0..=1, &["bnode"]),
    (
        1..=1,
        &[
            "abs",
            "bound",
            "ceil",
            "datatype",
            "day",
            "encode-for-uri",
            "floor",
            "hasLang",
            "hasLangdir",
            "hours",
            "iri",
            "isBlank",
            "isIRI",
            "isLiteral",
            "isNumeric",
            "isTriple",
            "isURI",
            "lang",
            "langdir",
            "lcase",
            "logical-not",
            "md5",
            "minutes",
            "month",
            "object",
            "predicate",
            "round",
            "seconds",
            "sha1",
            "sha256",
            "sha384",
            "sha512",
            "str",
            "strlen",
            "subject",
            "timezone",
            "tz",
            "ucase",
            "unary-minus",
            "unary-plus",
            "uri",
            "year",
        ],
    ),
    (
        2..=2,
        &[
            "contains",
            "divide",
            "equals",
            "greater-than",
            "greater-than-or-equal",
            "langMatches",
            "less-than",
            "less-than-or-equal",
            "logical-and",
            "logical-or",
            "multiply",
            "not-equals",
            "plus",
            "sameTerm",
            "sameValue",
            "strafter",
            "strbefore",
            "strdt",
            "strends",
            "strlang",
            "strstarts",
            "subtract",
        ],
    ),
    (2..=3, &["regex", "substr"]),
    (3..=3, &["if", "strlangdir", "triple"]),
    (3..=4, &["replace"]),
    (0..=usize::MAX, &["coalesce", "concat"]),
];

impl SparqlFunction {
    pub fn from_iri(iri: &IriS) -> Option<Self> {
        let name = iri.as_str().strip_prefix(SparqlVocab::BASE)?;
        Self::all().find(|function| function.0 == name)
    }

    pub(crate) fn all() -> impl Iterator<Item = Self> {
        FUNCTIONS
            .iter()
            .flat_map(|(_, names)| names.iter().map(|name| Self(name)))
    }

    /// The name in the namespace of [`SparqlVocab`].
    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn iri(self) -> IriS {
        IriS::new_unchecked(&format!("{}{}", SparqlVocab::BASE, self.0))
    }

    /// Whether the function takes `count` arguments.
    pub fn takes(self, count: usize) -> bool {
        FUNCTIONS
            .iter()
            .any(|(counts, names)| counts.contains(&count) && names.contains(&self.0))
    }
}

impl Display for SparqlFunction {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "sparql:{}", self.0)
    }
}

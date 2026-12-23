use rudof_iri::IriS;
use rudof_rdf::rdf_core::term::Object;
use rudof_rdf::rdf_core::vocabs::ShaclVocab;
#[cfg(feature = "sparql-constraints")]
use rudof_rdf::rdf_core::vocabs::{RdfVocabulary, ShaclNodeExprVocab};
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};

/// The functions that a shapes graph defines for its node expressions, by their IRI.
///
/// See <https://www.w3.org/TR/shacl12-node-expr/#custom-node-expressions>.
pub type Functions<E> = BTreeMap<IriS, Function<E>>;

/// A function that evaluates its `body`, a node expression that reads the arguments with `shnex:arg`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function<E> {
    pub kind: FunctionKind,
    pub parameters: Vec<FunctionParameter>,
    pub body: E,
}

/// How a function takes its arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionKind {
    /// As a list of nodes.
    List,
    /// As node expressions, each the value of a parameter.
    Named,
}

impl FunctionKind {
    /// The class of the functions of this kind, and the class of the expressions that call one.
    pub(crate) fn classes(self) -> [IriS; 2] {
        match self {
            Self::List => [
                ShaclVocab::sh_list_parameter_expression_function(),
                ShaclVocab::sh_list_parameter_expression(),
            ],
            Self::Named => [
                ShaclVocab::sh_named_parameter_expression_function(),
                ShaclVocab::sh_named_parameter_expression(),
            ],
        }
    }
}

/// A `sh:parameter` of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionParameter {
    pub node: Object,
    pub path: IriS,
    /// Whether a node with a value for `path` is a call of the function.
    pub key: bool,
    pub optional: bool,
}

#[cfg(feature = "sparql-constraints")]
impl FunctionParameter {
    /// The place, from 0, of its argument in a call of a list parameter function.
    pub(crate) fn index(&self) -> Option<usize> {
        let name = self.path.as_str().strip_prefix(ShaclNodeExprVocab::BASE)?;
        name.strip_prefix("arg")?.parse().ok()
    }
}

/// The arguments of a call of a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arguments<E> {
    List(Vec<E>),
    /// Each with the path of its parameter.
    Named(Vec<(IriS, E)>),
}

impl<E> Arguments<E> {
    pub(crate) fn try_map<T, Err>(&self, mut f: impl FnMut(&E) -> Result<T, Err>) -> Result<Arguments<T>, Err> {
        Ok(match self {
            Self::List(arguments) => Arguments::List(arguments.iter().map(f).collect::<Result<_, _>>()?),
            Self::Named(arguments) => {
                let arguments = arguments
                    .iter()
                    .map(|(path, argument)| Ok((path.clone(), f(argument)?)));
                Arguments::Named(arguments.collect::<Result<_, _>>()?)
            },
        })
    }

    pub(crate) fn iter(&self) -> Box<dyn Iterator<Item = &E> + '_> {
        match self {
            Self::List(arguments) => Box::new(arguments.iter()),
            Self::Named(arguments) => Box::new(arguments.iter().map(|(_, argument)| argument)),
        }
    }
}

impl<E: Display> Display for Arguments<E> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        let arguments: Vec<_> = match self {
            Self::List(arguments) => arguments.iter().map(ToString::to_string).collect(),
            Self::Named(arguments) => arguments.iter().map(|(path, e)| format!("{path} = {e}")).collect(),
        };
        write!(f, "({})", arguments.join(", "))
    }
}

/// The argument that a `shnex:arg` reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgKey {
    /// Its place in the list of arguments, from 0.
    Index(isize),
    /// The path of its parameter.
    Parameter(IriS),
}

impl Display for ArgKey {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Index(index) => write!(f, "{index}"),
            Self::Parameter(path) => write!(f, "{path}"),
        }
    }
}

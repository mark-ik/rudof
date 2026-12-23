use crate::error::IRError;
use crate::ir::{IRSchema, Scope};
use crate::types::ArgKey;
use crate::validator::engine::Engine;
use rudof_rdf::rdf_core::NeighsRDF;
use std::fmt::{Debug, Display, Formatter};

/// `shnex:arg`: an argument of the custom function whose body has this expression.
#[derive(Debug, Clone)]
pub struct Arg {
    key: ArgKey,
}

impl Arg {
    pub fn new(key: ArgKey) -> Self {
        Self { key }
    }

    pub fn key(&self) -> &ArgKey {
        &self.key
    }

    pub fn evaluate<Rdf: NeighsRDF + Debug>(
        &self,
        store: &Rdf,
        focus: Option<&Rdf::Term>,
        scope: &Scope<'_, Rdf::Term>,
        runner: &mut dyn Engine<Rdf>,
        ir: &IRSchema,
    ) -> Result<Vec<Rdf::Term>, IRError> {
        match (&self.key, scope) {
            (ArgKey::Index(index), Scope::Arguments(arguments)) => {
                let argument = usize::try_from(*index).ok().and_then(|index| arguments.get(index));
                Ok(argument.cloned().flatten().into_iter().collect())
            },
            (ArgKey::Parameter(path), Scope::Expressions(arguments)) => {
                match arguments.iter().find(|(parameter, _)| parameter == path) {
                    // The argument does not see the scope of the call
                    Some((_, argument)) => argument.evaluate(store, focus, &Scope::default(), runner, ir),
                    None => Ok(Vec::new()),
                }
            },
            _ => Ok(Vec::new()),
        }
    }
}

impl Display for Arg {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "Arg({})", self.key)
    }
}

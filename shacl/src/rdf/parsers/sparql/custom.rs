use super::basic::query_at;
use crate::ast::ASTComponent;
#[cfg(feature = "sparql-constraints")]
use crate::ir::components::BasicSparql;
use crate::ir::components::SparqlInvocation;
use crate::rdf::error::ShaclParserError;
use crate::rdf::parsers::constraint::{Constraint, one_value_as, overrides_of};
use crate::rdf::parsers::non_shape::message;
use crate::rdf::parsers::prefixes::{declaring_graphs, prefixes_of};
use crate::rdf::parsers::utils::term_is_true;
use crate::types::MessageMap;
use oxrdf::Variable;
use prefixmap::PrefixMap;
use rudof_iri::{IriS, iri};
use rudof_rdf::rdf_core::parser::rdf_node_parser::RDFNodeParse;
use rudof_rdf::rdf_core::parser::rdf_node_parser::constructors::ParseBudget;
use rudof_rdf::rdf_core::term::{Object, Triple};
use rudof_rdf::rdf_core::vocabs::{RdfVocab, ShaclVocab};
use rudof_rdf::rdf_core::{FocusRDF, RDFError};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

type DefinitionTriple = (Object, IriS, Object);

struct Parameter {
    path: IriS,
    optional: bool,
}

struct Validator {
    ask: bool,
    query: String,
    message: Option<MessageMap>,
    prefixes: Option<PrefixMap>,
}

struct Component {
    id: IriS,
    parameters: BTreeMap<String, Parameter>,
    ask: Option<Validator>,
    node: Option<Validator>,
    property: Option<Validator>,
}

pub(crate) struct CustomComponents {
    components: Vec<Component>,
    definitions: Vec<DefinitionTriple>,
}

impl CustomComponents {
    pub(crate) fn parse<RDF: FocusRDF>(rdf: &mut RDF) -> Result<Self, ShaclParserError> {
        let roots = instances(rdf, iri!("http://www.w3.org/ns/shacl#ConstraintComponent"))?;
        if roots.is_empty() {
            return Ok(Self {
                components: Vec::new(),
                definitions: Vec::new(),
            });
        }
        let ask_classes = instances(rdf, iri!("http://www.w3.org/ns/shacl#SPARQLAskValidator"))?;
        let select_classes = instances(rdf, iri!("http://www.w3.org/ns/shacl#SPARQLSelectValidator"))?;
        let mut components = Vec::new();
        let mut retained = Vec::new();
        for root in roots {
            let root_term = RDF::subject_as_term(&root);
            let mut ask = validators(
                rdf,
                &root_term,
                iri!("http://www.w3.org/ns/shacl#validator"),
                &ask_classes,
                true,
            )?;
            let mut node = validators(
                rdf,
                &root_term,
                iri!("http://www.w3.org/ns/shacl#nodeValidator"),
                &select_classes,
                false,
            )?;
            let mut property = validators(
                rdf,
                &root_term,
                iri!("http://www.w3.org/ns/shacl#propertyValidator"),
                &select_classes,
                false,
            )?;
            if ask.is_empty() && node.is_empty() && property.is_empty() {
                continue;
            }
            let Object::Iri(id) = RDF::subject_as_node(&root)? else {
                return Err(malformed("a SPARQL constraint component must have an IRI").into());
            };
            let parameters = parameters(rdf, &root_term)?;
            rdf.set_focus(&root_term);
            let component_message = message().parse_focused(rdf)?;
            for validator in ask.iter_mut().chain(&mut node).chain(&mut property) {
                if validator.message.is_none() {
                    validator.message.clone_from(&component_message);
                }
            }
            #[cfg(feature = "sparql-constraints")]
            for (validators, is_property) in [(&ask, false), (&node, false), (&property, true)] {
                for validator in validators {
                    let declared = parameters
                        .iter()
                        .map(|(name, parameter)| (name.clone(), (parameter.path.clone(), None)))
                        .collect();
                    BasicSparql::new(validator.query.clone())
                        .with_invocation(SparqlInvocation {
                            component: id.clone(),
                            ask: validator.ask,
                            parameters: declared,
                        })
                        .with_prefixes(validator.prefixes.clone())
                        .check_declaration(is_property)
                        .map_err(|error| malformed(format!("component {id}: {error}")))?;
                }
            }
            components.push(Component {
                id,
                parameters,
                ask: ask.into_iter().next(),
                node: node.into_iter().next(),
                property: property.into_iter().next(),
            });
            retained.push(root);
        }
        components.sort_by(|left, right| left.id.as_str().cmp(right.id.as_str()));
        let definitions = definition_triples(rdf, retained)?;
        Ok(Self {
            components,
            definitions,
        })
    }

    /// A custom parameter can be the only indication that a subject is a shape.
    /// Keep the declarations even when the shape cannot invoke the component.
    pub(crate) fn candidates<RDF: FocusRDF>(&mut self, rdf: &RDF) -> Result<HashSet<RDF::Subject>, ShaclParserError> {
        let paths: HashSet<_> = self
            .components
            .iter()
            .flat_map(|component| component.parameters.values().map(|parameter| &parameter.path))
            .collect();
        let mut candidates = HashSet::new();
        for path in paths {
            for triple in rdf.triples_with_predicate(&path.clone().into()).map_err(lookup_error)? {
                let (subject, predicate, value) = triple.into_components();
                self.definitions.push((
                    RDF::subject_as_node(&subject)?,
                    predicate.into(),
                    RDF::term_as_object(&value)?,
                ));
                candidates.insert(subject);
            }
        }
        Ok(candidates)
    }

    pub(crate) fn invocations<RDF: FocusRDF>(
        &self,
        rdf: &mut RDF,
        shape: &RDF::Term,
        is_property: bool,
        budget: &Arc<ParseBudget>,
    ) -> Result<Vec<Constraint>, RDFError> {
        let mut result = Vec::new();
        for component in &self.components {
            let mut arguments = Vec::new();
            for (name, parameter) in &component.parameters {
                let values = rdf.objects_for(shape, &parameter.path.clone().into())?;
                if values.len() > 1 && component.parameters.len() > 1 {
                    return Err(malformed(format!(
                        "shape {shape} has multiple values for {} of component {}",
                        parameter.path, component.id
                    )));
                }
                if values.is_empty() && !parameter.optional {
                    continue;
                }
                let values = if values.is_empty() {
                    vec![None]
                } else {
                    values
                        .iter()
                        .map(|value| RDF::term_as_object(value).map(Some))
                        .collect::<Result<_, _>>()?
                };
                arguments.push((name, &parameter.path, values));
            }
            if arguments.len() != component.parameters.len() {
                continue;
            }
            let preferred = if is_property {
                &component.property
            } else {
                &component.node
            };
            let Some(validator) = preferred.as_ref().or(component.ask.as_ref()) else {
                continue;
            };
            let mut bindings = BTreeMap::new();
            for (name, path, values) in &arguments {
                if values.len() == 1 {
                    bindings.insert((*name).clone(), ((*path).clone(), values[0].clone()));
                }
            }
            if let [(name, path, values)] = arguments.as_slice() {
                // A one-parameter component declares a constraint for each value.
                for value in values {
                    let parameters = BTreeMap::from([((*name).clone(), ((*path).clone(), value.clone()))]);
                    result.push(component.invoke(validator, parameters, rdf, shape, budget)?);
                }
            } else {
                result.push(component.invoke(validator, bindings, rdf, shape, budget)?);
            }
        }
        Ok(result)
    }

    pub(crate) fn into_definitions(self) -> Vec<DefinitionTriple> {
        self.definitions
    }
}

impl Component {
    fn invoke<RDF: FocusRDF>(
        &self,
        validator: &Validator,
        parameters: BTreeMap<String, (IriS, Option<Object>)>,
        rdf: &mut RDF,
        shape: &RDF::Term,
        budget: &Arc<ParseBudget>,
    ) -> Result<Constraint, RDFError> {
        let triples: Vec<_> = parameters
            .values()
            .filter_map(|(path, value)| Some((path.clone(), value.clone()?.into())))
            .collect();
        let overrides = overrides_of(rdf, shape, triples, budget)?;
        let component = ASTComponent::CustomSparql {
            invocation: SparqlInvocation {
                component: self.id.clone(),
                ask: validator.ask,
                parameters,
            },
            query: validator.query.clone(),
            message: validator.message.clone(),
            prefixes: validator.prefixes.clone(),
        };
        Ok((component, overrides))
    }
}

fn instances<RDF: FocusRDF>(rdf: &RDF, class: IriS) -> Result<HashSet<RDF::Subject>, ShaclParserError> {
    let class: RDF::Term = class.into();
    Ok(rdf.shacl_instances_of(&class).map_err(lookup_error)?.collect())
}

fn validators<RDF: FocusRDF>(
    rdf: &mut RDF,
    component: &RDF::Term,
    predicate: IriS,
    typed: &HashSet<RDF::Subject>,
    ask: bool,
) -> Result<Vec<Validator>, RDFError> {
    let mut nodes: Vec<_> = rdf.objects_for(component, &predicate.into())?.into_iter().collect();
    nodes.sort_by_cached_key(ToString::to_string);
    let mut validators = Vec::new();
    for node in nodes {
        if !typed.contains(&RDF::term_as_subject(&node)?) {
            continue;
        }
        rdf.set_focus(&node);
        let query_predicate = if ask {
            iri!("http://www.w3.org/ns/shacl#ask")
        } else {
            ShaclVocab::sh_select()
        };
        let query = query_at(rdf, &query_predicate)?;
        let message = message().parse_focused(rdf)?;
        let prefixes = Some(prefixes_of(rdf, &node)?).filter(|prefixes| !prefixes.is_empty());
        validators.push(Validator {
            ask,
            query,
            message,
            prefixes,
        });
    }
    Ok(validators)
}

fn parameters<RDF: FocusRDF>(rdf: &mut RDF, component: &RDF::Term) -> Result<BTreeMap<String, Parameter>, RDFError> {
    let mut parameters = BTreeMap::new();
    let parameter = iri!("http://www.w3.org/ns/shacl#parameter");
    let optional = iri!("http://www.w3.org/ns/shacl#optional");
    for node in rdf.objects_for(component, &parameter.into())? {
        let mut paths = rdf.objects_for(&node, &ShaclVocab::sh_path().into())?.into_iter();
        let Some(path) = paths.next() else {
            return Err(malformed(format!("parameter {node} has no sh:path")));
        };
        let Object::Iri(path) = RDF::term_as_object(&path)? else {
            return Err(malformed(format!("parameter {node} must have an IRI sh:path")));
        };
        if paths.next().is_some() {
            return Err(malformed(format!("parameter {node} has multiple sh:path values")));
        }
        let name = parameter_name(path.as_str())
            .ok_or_else(|| malformed(format!("invalid parameter name in {path}")))?
            .to_owned();
        if matches!(
            name.as_str(),
            "this" | "shapesGraph" | "currentShape" | "path" | "PATH" | "value"
        ) {
            return Err(malformed(format!("reserved parameter name {name}")));
        }
        rdf.set_focus(&node);
        let is_optional = one_value_as(rdf, &optional, term_is_true::<RDF>)?.unwrap_or(false);
        if parameters
            .insert(
                name.clone(),
                Parameter {
                    path,
                    optional: is_optional,
                },
            )
            .is_some()
        {
            return Err(malformed(format!("duplicate parameter name {name} on {component}")));
        }
    }
    if parameters.values().all(|parameter| parameter.optional) {
        return Err(malformed(format!(
            "component {component} must have a required parameter"
        )));
    }
    Ok(parameters)
}

fn parameter_name(path: &str) -> Option<&str> {
    let suffix = path
        .char_indices()
        .rev()
        .find(|&(_, c)| {
            !(nc_start(c)
                || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}'))
        })
        .map_or(0, |(offset, c)| offset + c.len_utf8());
    let scheme = path.find(':')? + 1;
    let offset = path[suffix..]
        .char_indices()
        .map(|(offset, c)| (suffix + offset, c))
        .find_map(|(offset, c)| (nc_start(c) && offset != scheme).then_some(offset))?;
    let name = &path[offset..];
    Variable::new(name).ok().map(|_| name)
}

fn nc_start(c: char) -> bool {
    matches!(c, 'A'..='Z' | '_' | 'a'..='z' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' |
        '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' |
        '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' |
        '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' |
        '\u{10000}'..='\u{EFFFF}')
}

fn definition_triples<RDF: FocusRDF>(
    rdf: &RDF,
    mut pending: Vec<RDF::Subject>,
) -> Result<Vec<DefinitionTriple>, ShaclParserError> {
    let validators = [
        iri!("http://www.w3.org/ns/shacl#validator"),
        iri!("http://www.w3.org/ns/shacl#nodeValidator"),
        iri!("http://www.w3.org/ns/shacl#propertyValidator"),
    ];
    let links = [
        iri!("http://www.w3.org/ns/shacl#parameter"),
        ShaclVocab::sh_declare(),
        RdfVocab::rdf_type(),
        iri!("http://www.w3.org/2000/01/rdf-schema#subClassOf"),
    ];
    let mut seen = HashSet::new();
    let mut definitions = Vec::new();
    while let Some(subject) = pending.pop() {
        if !seen.insert(subject.clone()) {
            continue;
        }
        for triple in rdf.triples_with_subject(&subject).map_err(lookup_error)? {
            let (source, predicate, term) = triple.into_components();
            let predicate: IriS = predicate.into();
            let value = RDF::term_as_object(&term)?;
            let is_validator = validators.contains(&predicate);
            if is_validator {
                let graphs = declaring_graphs(rdf, &term)?;
                pending.extend(graphs.iter().filter_map(|graph| RDF::term_as_subject(graph).ok()));
            }
            if (is_validator || links.contains(&predicate) || matches!(value, Object::BlankNode(_)))
                && let Ok(target) = RDF::term_as_subject(&term)
            {
                pending.push(target);
            }
            definitions.push((RDF::subject_as_node(&source)?, predicate, value));
        }
    }
    Ok(definitions)
}

fn lookup_error(error: impl std::fmt::Display) -> ShaclParserError {
    ShaclParserError::TriplesLookupError(error.to_string())
}

fn malformed(msg: impl Into<String>) -> RDFError {
    RDFError::ParseFailError { msg: msg.into() }
}

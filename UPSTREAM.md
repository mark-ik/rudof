# mark-ik/rudof provenance and patch ledger

`mark-ik/rudof` is the family's fork of [rudof](https://github.com/rudof-project/rudof),
kept under the upstream licence with the upstream authors. Mere's engine split
rules it: one fork for every rudof crate the family takes (engine-split D150),
grown to close SHACL-SPARQL (D151), on the Oxigraph fork's `oxiri` 0.3.1 (D155).

## Base

- Branch `mark-ik/main`, cut from upstream's release tag `0.3.39` (`52770ad45`)
  and merged with `0.3.50` (`5b47bece6`).
- Takes each upstream release by merging its tag (D150, "Every release"). A merge
  and not a rebase: Mere names the fork by commit, and older commits of Mere and
  their recorded locks have to keep finding theirs.

## Family patches over the base

Oldest first. None has an upstream source.

| Commit | Purpose |
|---|---|
| 07bba613 | Native builds without `sparql` leave out oxigraph, tokio and reqwest; `rudof_iri/http` is off by default and turned on by `rudof_rdf/sparql`; proptest moves to dev-dependencies. |
| bba37020 | `shacl/sparql-constraints` carries `sh:sparql` support apart from the `sparql` feature. |
| 6b57304d | A root `[patch.crates-io]` takes Oxigraph's crates from `mark-ik/oxigraph` so the workspace holds one `oxiri` (0.3.1); `OxrdfIriParseError` loses its `#[from]`. |
| f6d71103 | `toml` 1; `dashmap` and rudof_iri's all-target `getrandom` row dropped; the wasm `getrandom` rows move to the workspace's 0.4 with `wasm_js`. |
| 9eeed853 | Lock update; thiserror 2 and spareval's sha1 0.11 edges kept as upstream's lock has them. |
| b9ff1550 | The dependency rows Mere's SHACL adapter shares are at the family's versions. |
| a845b19e | SPARQL constraints run on the parsed query: variables are pre-bound as SHACL's appendix A says, restricted queries are refused, and custom constraint components (`sh:ConstraintComponent`, SELECT and ASK validators) work. A store can take an algebra query and can name blank nodes and triple terms through a term function. |
| de6cbe12 | `tabled` with ANSI support and without its derive macros. |
| the 0.3.50 merge | rudof's own in-memory store has the term function too (`urn:rudof:term`), so upstream's suite runner exercises the pre-binding above. `shacl::rules` is left out of a build that has `sparql-constraints` without `sparql`, whose store cannot answer SPARQL. |
| ca050284 | `ShaclConfig` has an `edition`, 1.2 by default, for the places where the two editions of SHACL disagree, and `conformance_disallows` for the severities that make the data not conform. A report that conforms can have results. |
| ef8a8db4 | A reifier in the shapes graph can declare the severity, message and deactivation of one constraint. |
| 8e15ed27 | The writer of a compiled shapes graph writes its lists as lists, and literals with their datatype and language. |
| 00841828 | A value node that could not be checked is an error of the validation. It used to be left out, as if it conformed. |
| 16e4fef3 | `sh:class`, `sh:datatype` and `sh:nodeKind` take a list of IRIs, and `sh:TripleTerm` is a node kind. |
| 6c0af158 | `sh:equals`, `sh:disjoint`, `sh:lessThan` and `sh:lessThanOrEquals` take a property path. Values are compared as the `<` of SPARQL does, where dates, durations and `xsd:int` were compared by their text. |
| d1d71be8 | `sh:singleLine`, `sh:memberShape`, `sh:minListLength`, `sh:maxListLength`, `sh:uniqueMembers`, `sh:someValue`, `sh:rootClass` and `sh:uniqueValuesFor`. |
| d323efb7 | `sh:uniqueLang` counts the text direction of a literal. |
| 7fc65665 | `sh:closed sh:ByTypes`. A closed property shape looks at the values of its path, where it looked at its focus nodes. |
| d98e5c44 | `sh:reifierShape` and `sh:reificationRequired` report value nodes, with the results of the reifier shape as details. |
| 516b1439 | `sh:shape` in the data makes a node a target of that shape. Validation of an endpoint by shape sends one more query for it. |
| e02f52b7 | `sh:condition` on a shape. |
| 3139bd73 | A node with only one parameter, or of a subclass of `sh:NodeShape` or `sh:PropertyShape`, is found as a shape. |
| d2fd864b | A shape with a malformed or repeated parameter is an error. The parameter used to be dropped, or one of its values picked at random. |
| 39f7765c | Node expression functions that a shapes graph defines (`sh:bodyExpression`, `shnex:arg`), and node expressions without a focus node. An evaluation has limits for its depth and its steps. |
| b176505a | `shnex:pathValues` includes the values that `sh:values` and `sh:defaultValue` derive. |
| ef3c2fb6 | The functions and operators of SPARQL as node expressions (`sparql:plus` and the others). |
| 64cf7afb | One reader for `sh:prefixes` and `sh:declare`, with imports, for every query of a shapes graph. |
| 9097826a | The queries of node expressions run on the parsed query with pre-bound variables too, and every query can call the functions of the shapes graph. `QueryRDF` has `query_select_algebra` and `query_ask_algebra`, which take the functions, in place of the term function above. |
| 5cf1edc8 | The first query builds the SPARQL store of an in-memory graph. Without `ensure_store` a query had no results and no error, which made the queries of inference rules useless. |
| 05b7bd0b | The report of a shape that refers to itself does not depend on the order of the threads. An outcome that relies on an assumed one stays out of the shared cache until the assumption has proved right. |
| 0f65b670 | A triple term violates `sh:pattern`, `sh:minLength`, `sh:maxLength` and the ranges in both engines. |
| 7bdb923a | A caller that knows whether a node conforms can say so (`NativeEngine::with_verdicts`). It is asked where only that counts, as for `sh:node`. The `sh:detail` of a result has nothing about such a node. |
| 62346976 | ShEx: a value that every triple constraint refuses is no match. It used to be left out, so an expression that needs no value accepted its node. |
| 97a86c3f | ShEx: the semantic actions of groups and of shapes run once their group or shape has matched. The compiler dropped them. |
| a1a1925f | ShExC keeps the cardinalities, labels, annotations and actions inside of parentheses. |
| 66b4379c | A prefixed name is its namespace followed by its local part. A `/` came between the two if the namespace ended in neither `/` nor `#`. |
| ab96954a | ShExC is written with a cardinality of exactly one, which ShExJ tells from none. |
| 0ee59d05 | The results of `sh:uniqueLang` have the same messages and the same order in each run. |
| a58d1e67 | ShEx: with more than 64 ways to give the values of a node to the triple constraints, the matcher goes through how many values each constraint gets. It used to try every way, with one more call on the stack for each value. |
| 886a8cd8 | The unit tests of `shacl` and its W3C suite pass on Windows. |
| 5694f13e | ShEx: a group with a cardinality that is part of another repeated group matches the values of several matches of the outer one. |
| b49bbc45 | ShExC: decimal numbers such as `0.05`, counts out of range, names that end with a dot or have an escaped sign, and inner shapes that extend others are read as they are written. A count of two or more is written as `{2,*}`. |
| a4b73e47 | ShExC: reading takes a time that grows with the length of the text, where each level of nesting took four times as long and an error went through its whole line. More than 64 levels are an error. |
| 3cab6d7f | ShEx: the compiler takes a time that grows with the size of the schema, and ends for triple expressions that include themselves. Labels in inner shapes and inclusions in `start` work, and a reference with and without `NOT` counts as a negated one. A schema has at most 512 levels, and its inclusions add at most 2^18 parts. |
| 2851140a | ShEx: `ResolveMethod::Given` has the schemas that others can import, so that no file and no server is asked. |
| 0a28c589 | ShEx: one search checks a shape that extends others, by how many triples each constraint gets. It follows the definition in the draft, where the two ways before it gave other answers for what comes after an `AND`, for abstract shapes, for circles through a `NOT` and for `CLOSED`. A caller can stop a check (`ValidatorConfig::with_stop`) and can check one node without the texts of a report (`Engine::check`). |
| 7b45f4f0 | ShEx: `MININCLUSIVE` and its siblings compare the numbers of every numeric datatype after promotion. A double that no decimal can hold was less than every number, and an `xsd:int` was no number. |
| 08c44815 | ShEx and SHACL: a value of a value set, of `sh:hasValue` and of `sh:in` is the same RDF term. A literal of the data keeps its text. `"1"^^xsd:boolean` had become `true`. |
| e7d2fb22 | Numbers have the lexical forms of XSD, with any number of digits. `inf`, `nan` and `1_000` were numbers, and one with more than 28 or 38 digits was ill-typed. |
| e1d5041c | ShEx: `@~` stands for every language and `.` for every term, in all three syntaxes. |
| 3555b7b9 | ShEx: a date, a time or a duration needs a lexical form of XSD, as in the example for `xsd:date` in the specification. SHACL asks for this only with `xsd:dateTime`. |
| 569a9cf5 | ShExJ: a range of literals without its exclusions is an error. It ended the program. |
| 712e24f8 | A caller that knows whether a node conforms to a ShEx shape can say so (`ValidatorConfig::with_verdicts`). |
| fffde2ac | The compiled triple expression of a shape can be read (`RbeTable::expression`), and matched by how many values each set of constraints accepts (`RbeTable::fits`). |
| 4ee9cfa1 | ShExC: an import can have a prefixed name, which ended the program, and starts from the `BASE` of its schema. |
| e66a8f05 | ShEx: the semantic action of an inverse triple constraint sees the subject and the object of the triple. The two were exchanged. |
| 17efca78 | ShExJ: a shape can have its label itself, as ShEx 2.1 writes it, and a schema needs no `@context`. |
| 3dc852e2 | ShEx: the semantic actions of a shape run in the order of the schema. A check can have a registry of its own (`ValidatorConfig::with_semantic_actions`). |
| 7a5b2da9 | ShEx: a shape can lead back to itself through two `NOT`s. The inner one was settled before the cycle was, so that other nodes got a wrong yes. |
| 5e4b8658 | ShExC and shape maps: a name can begin with a letter that is not ASCII, as in `:Überschrift`. This ended the program. |
| 3c6a1e33 | ShEx: a shape that extends an `OR` without members, which only ShExJ can have, fails. This ended the program. |
| 4e28783e | A new blank node of the graph in memory has a random name. The names were numbers, so that a new one could be a node that the graph has: `_:a` is number 10. |
| 3e651080 | SHACL: a caller can stop a validation (`NativeEngine::with_stop`). Every rule asks for each value of a node. |
| fe769ffa | SHACL: results share what they have in common, and `max_results` ends a single constraint of a single node too. |

The rows from ca050284 to 7bdb923a close the gap to the SHACL 1.2 drafts, as they
are in `w3c/data-shapes` at e79670af (November 2026).
`shacl/tests/ignored.toml` has the one approved W3C test that fails,
`shapesGraph-001` of SHACL 1.0, which lets a processor refuse `$shapesGraph`.

The rows about ShEx follow its own suite, `shexSpec/shexTest` at 1d011178. All
1,309 validation tests, all 484 schemas and all 105 tests of wrong syntax pass.
Of the 19 schemas that ShEx forbids for their structure, two are accepted.
`EXTENDS` and `ABSTRACT` are not in ShEx 2.1. The fork follows the draft at
<https://shexspec.github.io/spec/>, and compares its answers with the definition
there over random schemas (`shex_validation/tests/extends_by_definition.rs`).
The suite says little about single values. `values_by_definition.rs` beside it has
their rules, with about 330 values that keep to them or do not.

## Known limits

- A query cannot call a function of the shapes graph inside `GRAPH`, because a
  function reads the default graph only.
- A query that calls such a function with other arguments on each run, such as
  `RAND()`, is an error.
- A store that only takes the text of a query, such as a SPARQL endpoint, cannot
  pre-bind a blank node or call a function of the shapes graph.
- The `CONSTRUCT` queries of inference rules do not call functions of the shapes
  graph, and `NOW()` can differ between two rules.
- The writer of a compiled shapes graph does not write the reifiers of constraints
  or the `sh:message` of a shape.
- With shapes that refer to themselves over data that goes in a circle, two things
  depend on the order of validation: what a result has as `sh:detail`, and the
  results that come through a circle of `sh:property`.
- The ShEx suite's `1focusRefANDSelfdot` and `Cycle2Extra` are accepted, as upstream
  decided: a shape that refers to itself without a triple constraint in between, and
  one that does so through a predicate in its `EXTRA`.
- A shape can extend others in at most 1,024 ways, counted over the choices that each
  `OR` among them leaves.
- A shape that extends a declaration in which only a branch of an `OR` extends another
  shape does not count as below that shape. The draft does not allow `EXTENDS` there,
  and the suite's `extends-abstract-or` has it.
- A group that repeats and has three or more triple constraints for the same values,
  such as `( :p . {2} ; :p . {3} ; :p . {4} )*`, takes a number of steps that grows
  with the square of the number of values.

## Taking a new release

1. Merge the tag into `mark-ik/main`; drop any patch upstream now carries.
2. Check that the `[patch.crates-io]` rows still name the Oxigraph line the family uses.
3. Run the crate tests (prefixmap, rudof_iri with and without `http`, rudof_rdf
   with and without `sparql`, shacl in its three feature sets), `cargo check -p rudof_lib`,
   shacl with `sparql-constraints` for `wasm32-unknown-unknown`, and the native
   closure check: no oxigraph, oxhttp, hyper, tokio, reqwest, rustls or ring with
   defaults off and `sparql-constraints` on.
4. Run `cargo test -p shacl --test shacl_testsuite`. It needs the W3C suites in
   `shacl/tests/data-shapes`, and `tests/ignored.toml` lists what fails.
5. Run `cargo test` for `rbe`, `shex_ast` and `shex_validation`, and the binary
   `shex_testsuite` over the four manifests of ShEx's suite. Some tests of `shex_ast`
   need that suite in `shex_testsuite/shexTest`.
6. Update this file.

`AGENTS.md` and `.claude/` are upstream's and describe how to contribute there.
Work on this fork follows the family's own instructions.

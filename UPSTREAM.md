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
5. Update this file.

`AGENTS.md` and `.claude/` are upstream's and describe how to contribute there.
Work on this fork follows the family's own instructions.

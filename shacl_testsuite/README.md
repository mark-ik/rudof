# shacl_testsuite

A runner for the W3C SHACL test manifests (`sht:Validate` and `sht:EvalNodeExpr` entries). It also writes an [EARL](https://www.w3.org/TR/EARL10-Schema/) implementation report for rudof.

This crate is part of [rudof](https://github.com/rudof-project/rudof). It is not published to crates.io.

## Setup

The test suites are git submodules in `shacl/tests/data-shapes/`. Run this command in the repository root:

```sh
git submodule update --init --recursive
```

## Usage

Run the tests of the crate:

```sh
cargo test -p shacl_testsuite
```

Write an EARL report for a test suite:

```sh
cargo run -p shacl_testsuite --bin earl_report -- \
  --suite shacl/tests/data-shapes/data-shapes-test-suite \
  --edition 1.0 \
  --out shacl_testsuite/reports/rudof-shacl-earl.ttl
```

| Option | Description |
| --- | --- |
| `--suite <PATH>` | The root folder of the test suite. |
| `--out <PATH>` | The Turtle file for the EARL report. |
| `--edition <EDITION>` | The edition of SHACL that the suite tests, `1.0` or `1.2` (the default). |

## Internals

| Item | Purpose |
| --- | --- |
| `manifest::Manifest`, `ManifestWalker` | Read the manifests and walk the test entries. |
| `TestInstance` | One test entry. |
| `runner::run_outcome`, `run_outcome_with`, `TestOutcome` | Run one test and give its result. |
| `TestSuiteError` | The error type. |

The `earl_report` binary uses [`rudof_earl`](https://crates.io/crates/rudof_earl) to build the report.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/rudof-project/rudof/blob/master/LICENSE-APACHE) or [MIT license](https://github.com/rudof-project/rudof/blob/master/LICENSE-MIT), at your option.

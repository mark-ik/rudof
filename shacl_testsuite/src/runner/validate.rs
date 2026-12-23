use crate::TestSuiteError;
use crate::manifest::{TestInstance, ValidateManifest};
use shacl::error::IRError;
use shacl::types::Severity;
use shacl::validator::processor::{DataValidation, ShaclProcessor};
use shacl::validator::report::ValidationReport;
use shacl::validator::{ShaclConfig, ShaclValidationMode};
use sparql_service::RdfData;
use std::path::Path;

/// Runs a `sht:Validate` manifest with both [`Native`](ShaclValidationMode::Native) and
/// [`Sparql`](ShaclValidationMode::Sparql)
pub fn validate_runner(path: String) -> Result<(), TestSuiteError> {
    test(path.clone(), ShaclValidationMode::Native)?;
    test(path, ShaclValidationMode::Sparql)
}

fn test(path: String, mode: ShaclValidationMode) -> Result<(), TestSuiteError> {
    let mut manifest = ValidateManifest::new(Path::new(&path))?;
    let tests = manifest.collect_tests()?;

    for test in tests {
        if let Some(message) = mismatch(&test, &mode, &ShaclConfig::default())? {
            println!("❌ Test failed");
            println!("{message}");
            return Err(TestSuiteError::NotEquals);
        }
    }

    Ok(())
}

/// Runs one test instance under one mode
pub(crate) fn mismatch(
    test: &TestInstance<RdfData>,
    mode: &ShaclValidationMode,
    config: &ShaclConfig,
) -> Result<Option<String>, TestSuiteError> {
    let Some(expected) = &test.report else {
        // A failure in any step is the expected outcome
        return Ok(validate(test, mode, config)
            .ok()
            .map(|report| format!("Expected a failure, got the report:\n{:#?}", report.results())));
    };
    // A test that expects sh:conformanceDisallows validates with those severities
    let disallows: Vec<Severity> = expected.conformance_disallows().iter().map(Severity::from).collect();
    let config = &match disallows.as_slice() {
        [] => config.clone(),
        _ => config.clone().with_conformance_disallows(Some(disallows)),
    };
    let report = validate(test, mode, config)?.without_details();
    let expected = expected.clone().without_details();

    if report != expected {
        Ok(Some(format!(
            "Expected report:\n{:#?}\nActual report:\n{:#?}",
            expected.results(),
            report.results()
        )))
    } else {
        Ok(None)
    }
}

/// Runs the rules that `sh:entailment` selects on the data graph, and validates the result
fn validate(
    test: &TestInstance<RdfData>,
    mode: &ShaclValidationMode,
    config: &ShaclConfig,
) -> Result<ValidationReport, TestSuiteError> {
    let test_shapes = test
        .shapes
        .clone()
        .map_err(TestSuiteError::TestShapesParsing)?
        .try_into()
        .map_err(|e: IRError| TestSuiteError::TestShapesCompilation(e.to_string()))?;
    let mut data = test.data.clone();
    shacl::rules::entail(&test_shapes, &mut data).map_err(|e| TestSuiteError::Validation(e.to_string()))?;
    let mut validator: DataValidation = data.into();
    validator
        .validate(&test_shapes, mode, config)
        .map_err(|e| TestSuiteError::Validation(e.to_string()))
}

use crate::TestSuiteError;
use crate::manifest::NodeExprManifest;
use std::path::Path;

/// Runs every `sht:EvalNodeExpr` entry of a node expression test manifest
pub fn node_expr_runner(path: String) -> Result<(), TestSuiteError> {
    let mut manifest = NodeExprManifest::new(Path::new(&path))?;
    let tests = manifest.collect_tests()?;

    for test in tests {
        let actual = manifest.evaluate(&test)?;

        if !test.accepts(&actual) {
            println!("❌ {}", test.label);
            println!("Expected:\n{:#?}", test.expected);
            println!("Actual:\n{actual:#?}");
            return Err(TestSuiteError::NotEquals);
        }
    }

    Ok(())
}

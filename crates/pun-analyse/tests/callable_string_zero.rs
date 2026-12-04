use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

// `'0'` beside a callable string stays its own member unless the string carries an explicit non-falsy accessory to
// drop (`callable-string&non-falsy-string|'0'` is `callable-string`), while `'0'|non-falsy-string` is still
// `non-empty-string`: PHPStan 2.3.5's errors on zero.php at level 9
#[test]
fn zero_beside_a_callable_string_stays_in_the_union() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/callable-string-zero");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
            .unwrap();
    let want: Vec<_> = (oracle["errors"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut project = Project::new(vec![root.join("zero.php")], Vec::new());
    project.level = 9;
    let got: Vec<_> = (run(&project).unwrap().into_iter())
        .map(|e| (e.line, e.identifier, e.message))
        .collect();
    assert_eq!(got, want);
}

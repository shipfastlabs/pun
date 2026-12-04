use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

// The falsey scope of `(A || B) && (C || D)` holds only that one side is false (#202). A side proves itself true by a
// value that fails its falsey narrowing, not by its truthy narrowing, which leaves a disjunction's subject unnarrowed;
// a non-null string does not prove `$x` truthy, an int proves `is_int($x)`: PHPStan 2.3.5's errors on branches.php at
// level 6
#[test]
fn falsey_conjunction_of_disjunctions_keeps_either_side_possible() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/or-and-false-branch");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
            .unwrap();
    let mut want: Vec<_> = (oracle["errors"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["file"].as_str().unwrap().to_owned(),
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut project = Project::new(vec![root.join("branches.php")], Vec::new());
    project.level = 6;
    let prefix = format!("{}/", root.display());
    let mut got: Vec<_> = (run(&project).unwrap().into_iter())
        .map(|e| {
            let file = e.file.strip_prefix(&prefix).unwrap_or(&e.file).to_owned();
            (file, e.line, e.identifier, e.message)
        })
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

// Thirteen different conditions on `$x` would negate into 2^13 clauses, above the 4096 `negation_complexity` with
// which negate_formula() stops: no holder is built, and `$y` keeps its declared `int|null` (derived by hand). PHPStan
// 2.3.5 intersects the conditions and dumps `int`: a sound loss of precision, chosen over an unbounded negation.
#[test]
fn falsey_conjunction_holder_is_bounded_by_negation_complexity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/or-and-false-branch");
    let mut project = Project::new(vec![root.join("bounded.php")], Vec::new());
    project.level = 6;
    let got: Vec<_> = (run(&project).unwrap().into_iter())
        .map(|e| (e.line, e.identifier, e.message))
        .collect();
    assert_eq!(
        got,
        vec![(
            90,
            "phpstan.dumpType".to_owned(),
            "Dumped type: int|null".to_owned()
        )]
    );
}

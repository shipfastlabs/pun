use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

// PHPStan resolves `string&callable` (in either order, and with a non-empty or non-falsy accessory) to
// `callable-string`, keeps the explicit accessory in the description, narrows `is_string()` on a `callable` to
// `callable-string`, and cannot resolve `lowercase-callable-string` or `uppercase-callable-string`, so those
// parameters stay `string`: PHPStan 2.3.5's errors on the fixture at level 9
#[test]
fn string_and_callable_intersect_into_callable_string() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/callable-string-intersections");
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
    let files = [
        "accessories.php",
        "intersections.php",
        "narrowing.php",
        "truthiness.php",
        "unresolvable.php",
    ];
    let mut project = Project::new(
        files.iter().map(|file| root.join(file)).collect(),
        Vec::new(),
    );
    project.level = 9;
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

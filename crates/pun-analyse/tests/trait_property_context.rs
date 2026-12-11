use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

// A class whose parent already has a non-private property keeps the parent's declaration over the one a trait brings
// (BetterReflection), so OverridingPropertyRule finds no PHPDoc type to compare in the trait's context, even when the
// trait's `@var` (or its template, bound by the class's own `@use`) differs from the parent's; the parent's `@final`
// still counts there. PHPStan 2.3.5's errors on traits.php at level 8, each with the file it names, which carries a
// trait's class context.
#[test]
fn a_trait_property_a_parent_already_has_is_not_an_override() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/trait-property-context");
    let file = root.join("traits.php");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
            .unwrap();
    let mut want: Vec<_> = (oracle["errors"].as_array().unwrap().iter())
        .map(|e| {
            (
                root.join(e["file"].as_str().unwrap())
                    .to_string_lossy()
                    .into_owned(),
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut project = Project::new(vec![file], Vec::new());
    project.level = 8;
    let mut got: Vec<_> = (run(&project).unwrap().into_iter())
        .map(|e| (e.file, e.line, e.identifier, e.message))
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

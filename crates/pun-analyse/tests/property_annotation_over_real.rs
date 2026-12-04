use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

type Error = (i64, String, String, Option<String>);

// PHPStan 2.3.5's errors on `file` at level 6 (`expected`), and Pun's.
fn errors(file: &str, expected: &str) -> (Vec<Error>, Vec<Error>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/property-annotation-over-real");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join(expected)).unwrap()).unwrap();
    let want = (oracle["errors"].as_array().unwrap().iter())
        .map(|e| {
            (
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
                e["tip"].as_str().map(str::to_owned),
            )
        })
        .collect();
    let mut project = Project::new(vec![root.join(file)], Vec::new());
    project.level = 6;
    let got = (run(&project).unwrap().into_iter())
        .map(|e| (e.line, e.identifier, e.message, e.tip))
        .collect();
    (got, want)
}

// A `@property*` tag over a real property of the same name, as PHPStan's `PhpClassReflectionExtension` resolves it:
// the tag is found as `findClassReflectionWithProperty()` finds it (own tags, traits in `use` order, the parent, the
// interfaces), and applies only when the class it counts as declared by is at least as close to the accessed class as
// the property's declaration (a property from a trait counts at the trait, or at the ancestor closest to the root that
// uses a trait the class uses again), and not when a non-public property is accessed inside its declaring class. The
// tag's readable type governs reads when it fits the native type (mixed when there is none); otherwise the native type
// and the tag are decided as a native type and its PHPDoc. A distinct `@property-write` type governs writes unless it
// is `never`, and a `@property-write` tag alone reads as `never`. A cyclic hierarchy ends the walk.
#[test]
fn a_property_tag_over_a_real_property_follows_phpstan() {
    let (got, want) = errors("properties.php", "expected-phpstan.json");
    assert_eq!(got, want);
}

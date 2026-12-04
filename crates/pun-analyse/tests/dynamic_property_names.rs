use std::path::Path;

use pun_analyse::{analyse, reports};
use pun_phpstan::config::{Options, resolve};
use serde_json::Value;

// A dynamic property name is checked for each of its constant strings (AccessPropertiesCheck::check()), and a write
// through an expression name, or to a holder that does not surely have the property, remembers exactly the assigned
// type under the printed fetch, where `->{'name'}` prints as `->name` (AssignHandler's fallback,
// Printer::pObjectProperty()): PHPStan 2.3.5's errors on names.php, level max
#[test]
fn dynamic_property_names_follow_their_constant_strings_and_assignments() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dynamic-property-names");
    let root = dir.to_string_lossy().into_owned();
    let config = resolve(&Options {
        config: Some(format!("{root}/phpstan.neon")),
        ..Options::for_project(&root)
    })
    .unwrap();
    let expected: Value =
        serde_json::from_slice(&std::fs::read(dir.join("expected-phpstan.json")).unwrap()).unwrap();
    let mut want: Vec<_> = (expected["errors"].as_array().unwrap().iter())
        .filter(|e| reports(e["identifier"].as_str().unwrap()))
        .map(|e| {
            (
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut got: Vec<_> = (analyse(&dir, &config).unwrap().into_iter())
        .map(|e| (e.line, e.identifier, e.message))
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

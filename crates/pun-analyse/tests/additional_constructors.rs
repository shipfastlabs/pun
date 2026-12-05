use std::path::Path;

use pun_analyse::{analyse, reports};
use pun_phpstan::config::{Options, resolve};
use serde_json::Value;

// `additionalConstructors`: a listed method counts as a constructor of the class that declares it, a trait's method
// included, and of each class whose method has it as prototype (`Bootable::start` covers its implementations,
// `ViaClassName::start` alone doesn't). The class is compared as written, so `app\lowercase` and `\App\LeadingSlash`
// match nothing, and `prePare` counts for the uninitialized check but not for the assignment, as in ConstructorsHelper.
// A listed method gets the constructor's checks: a read before the assignment, a second assignment, one not on `$this`.
// PHPStan 2.3.5's errors at level max, with and without the parameter.
fn check(neon: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/additional-constructors");
    let root = dir.to_string_lossy().into_owned();
    let config = resolve(&Options {
        config: Some(format!("{root}/{neon}.neon")),
        ..Options::for_project(&root)
    })
    .unwrap();
    let expected: Value =
        serde_json::from_slice(&std::fs::read(dir.join(format!("expected-{neon}.json"))).unwrap())
            .unwrap();
    let mut want: Vec<_> = (expected["errors"].as_array().unwrap().iter())
        .filter(|e| reports(e["identifier"].as_str().unwrap()))
        .map(|e| {
            (
                e["file"].as_str().unwrap().to_owned(),
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_owned(),
                e["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut got: Vec<_> = (analyse(&dir, &config).unwrap().into_iter())
        .map(|e| {
            let file = Path::new(&e.file)
                .strip_prefix(&dir)
                .map_or_else(|_| e.file.clone(), |f| f.to_string_lossy().into_owned());
            (file, e.line, e.identifier, e.message)
        })
        .collect();
    want.sort();
    got.sort();
    assert_eq!(got, want, "{neon}");
}

#[test]
fn an_additional_constructor_initializes_and_assigns_readonly_properties() {
    check("phpstan");
}

#[test]
fn without_additional_constructors_only_the_constructor_does() {
    check("without");
}

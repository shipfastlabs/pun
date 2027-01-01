//! An omitted template default takes the class's other arguments, as PHPStan 2.4 fills it (shipfastlabs/pun#584),
//! such as `Box<Child>` for `@template TResult of TModel|null = TModel|null`. expected-phpstan.json is PHPStan 2.4.1's
//! output at level 6: PHPStan 2.3.5, which the other tests pin, appends the default as written.

use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

#[test]
fn an_omitted_default_takes_the_other_arguments() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/template-default-arguments");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
            .unwrap();
    let mut project = Project::new(vec![root.join("defaults.php")], Vec::new());
    project.level = 6;
    let mut got: Vec<_> = run(&project)
        .unwrap()
        .into_iter()
        .map(|e| (e.line, e.identifier, e.message))
        .collect();
    got.sort();
    let mut want: Vec<_> = oracle["files"]["defaults.php"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["line"].as_i64().unwrap(),
                e["identifier"].as_str().unwrap().to_string(),
                e["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    want.sort();
    assert_eq!(got, want);
}

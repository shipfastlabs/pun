use std::path::Path;

use pun_analyse::{Project, run};
use serde_json::Value;

/// `@var MorphTo<Model, $this>` inside a class method resolves `$this` to the enclosing class and
/// chaining fluent/forwarded methods returning `$this`/`static` does not enter infinite expansion
/// recursion (#325). Also covers global `@var MorphTo<Model, static>` as an unexpanded receiver.
#[test]
fn morph_to_this_var_tag_resolves_and_chains_without_overflow() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/morph-to-this");
    let oracle: Value =
        serde_json::from_slice(&std::fs::read(root.join("expected-phpstan.json")).unwrap())
            .unwrap();

    let mut project = Project::new(
        vec![root.join("morph.php"), root.join("global.php")],
        Vec::new(),
    );
    project.level = 8;

    let mut got: Vec<_> = run(&project)
        .unwrap()
        .into_iter()
        .map(|e| {
            let file = Path::new(&e.file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            (file, e.line, e.identifier, e.message)
        })
        .collect();
    got.sort();

    let mut want = Vec::new();
    for file in ["morph.php", "global.php"] {
        for msg in oracle["files"][file]["messages"].as_array().unwrap() {
            want.push((
                file.to_string(),
                msg["line"].as_i64().unwrap(),
                msg["identifier"].as_str().unwrap().to_string(),
                msg["message"].as_str().unwrap().to_string(),
            ));
        }
    }
    want.sort();

    assert_eq!(want.len(), 8);
    assert_eq!(got, want);
}

use std::path::Path;

// Spreading an iterable whose key is mixed (`iterable<V>`, `Traversable<V>`) builds `array<V>` with `(int|string)`
// keys (PHPStan's InitializerExprTypeResolver::getArrayType()), so a generic built from it infers its value type;
// int-keyed and string-keyed spreads and a callback of the wrong type stay as PHPStan reports them.
#[test]
fn spreading_an_iterable_with_mixed_keys_keeps_its_values() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spread-iterable");
    let mut project = pun_analyse::Project::new(vec![root.join("spread.php")], vec![]);
    project.level = 10;
    project.php_version = pun_analyse::PhpVersion::from_id(80400);
    let got: Vec<_> = pun_analyse::run(&project)
        .unwrap()
        .into_iter()
        .map(|e| serde_json::json!([e.line, e.identifier, e.message, e.tip, e.can_be_ignored]))
        .collect();
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/spread-iterable/expected-phpstan.json"
    ))
    .unwrap();
    assert!(oracle["errors"].as_array().unwrap().is_empty());
    let want: Vec<_> = oracle["files"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|file| file["messages"].as_array().unwrap())
        .map(|e| {
            serde_json::json!([
                e["line"],
                e["identifier"],
                e["message"],
                e.get("tip").unwrap_or(&serde_json::Value::Null),
                e["ignorable"]
            ])
        })
        .collect();
    assert_eq!(got, want);
}

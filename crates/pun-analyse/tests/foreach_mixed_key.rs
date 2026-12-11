use std::path::Path;

// A foreach over an array whose key parameter is mixed iterates `(int|string)` keys (PHPStan's
// ArrayType::getIterableKeyType()), while precise keys and a plain mixed iterator keep their reports.
#[test]
fn foreach_keys_of_a_mixed_key_array_are_benevolent_array_keys() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/foreach-mixed-key");
    let mut project = pun_analyse::Project::new(vec![root.join("keys.php")], vec![]);
    project.level = 10;
    project.php_version = pun_analyse::PhpVersion::from_id(80400);
    let got: Vec<_> = pun_analyse::run(&project)
        .unwrap()
        .into_iter()
        .map(|e| serde_json::json!([e.line, e.identifier, e.message, e.tip, e.can_be_ignored]))
        .collect();
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "fixtures/foreach-mixed-key/expected-phpstan.json"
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

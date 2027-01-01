//! Type strings in a project scope and `decideType()`, against PHPStan 2.3.1
//! (`php scripts/export-phpstan-symbols.php probes` writes the fixtures).

use std::collections::HashMap;
use std::sync::Arc;

use crate::common::fixture;
use pun_phpstan::phpdoc;
use pun_phpstan::resolve::{
    Scope, const_expr, has_global_alias, key_or_value_of, resolve_in, resolve_late, resolve_str,
    with_type_aliases,
};
use pun_phpstan::symbols::{self, Class, Template};
use pun_phpstan::types::{Level, Type, ancestor_args, decide_type, is_super_type_of};

struct InClass<'a>(&'a str);

impl Scope for InClass<'_> {
    fn class(&self) -> Option<&str> {
        Some(self.0)
    }
    fn parent(&self) -> Option<String> {
        (self.0 == "PunProbe\\Child").then(|| "PunProbe\\Coll".to_string())
    }
    fn resolve_name(&self, name: &str) -> String {
        qualify(name)
    }
    fn constant_names(&self, name: &str) -> Vec<String> {
        constant_names(name)
    }
}

struct InNamespace;

impl Scope for InNamespace {
    fn parent(&self) -> Option<String> {
        None
    }
    fn resolve_name(&self, name: &str) -> String {
        qualify(name)
    }
    fn constant_names(&self, name: &str) -> Vec<String> {
        constant_names(name)
    }
}

fn qualify(name: &str) -> String {
    match name.strip_prefix('\\') {
        Some(full) => full.to_string(),
        None => format!("PunProbe\\{name}"),
    }
}

fn constant_names(name: &str) -> Vec<String> {
    match name.strip_prefix('\\') {
        Some(full) => vec![full.to_string()],
        None => vec![format!("PunProbe\\{name}"), name.to_string()],
    }
}

fn template(name: &str) -> Template {
    Template {
        name: name.to_string(),
        bound: "mixed".to_string(),
        default: None,
        variance: "invariant",
    }
}

fn class(name: &str) -> Option<Arc<Class>> {
    let class =
        |name: &str, ancestors: &[&str], templates, constants: &[(&str, &str)], generics| Class {
            name: name.to_string(),
            ancestors: ancestors
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
            templates,
            cases: Vec::new(),
            case_values: Vec::new(),
            is_interface: false,
            is_trait: false,
            is_abstract: false,
            is_enum: false,
            is_final: false,
            properties: Vec::new(),
            allows_dynamic_properties: false,
            constants: constants
                .iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
            methods: HashMap::new(),
            iterable: None,
            generics,
            property_docs: HashMap::new(),
        };
    match name {
        "PunProbe\\Coll" => Some(Arc::new(class(
            name,
            &[],
            vec![template("TKey"), template("TValue")],
            &[("A", "1"), ("B", "'b'")],
            HashMap::new(),
        ))),
        "PunProbe\\Child" => Some(Arc::new(class(
            name,
            &["PunProbe\\Coll"],
            vec![template("T")],
            &[("C", "2")],
            HashMap::from([(
                "PunProbe\\Coll".to_string(),
                vec![
                    "int".to_string(),
                    "__template<T, 'class PunProbe\\Child', mixed>".to_string(),
                ],
            )]),
        ))),
        "PunProbe\\Plain" => Some(Arc::new(class(
            name,
            &["PunProbe\\Coll"],
            Vec::new(),
            &[],
            HashMap::new(),
        ))),
        "PunProbe\\Suit" => Some(Arc::new(Class {
            cases: vec!["Hearts".to_string()],
            is_enum: true,
            is_final: true,
            ..class(name, &[], Vec::new(), &[("X", "1")], HashMap::new())
        })),
        "PunProbe\\Backed" | "PunProbe\\One" => {
            let values: &[(&str, &str)] = if name.ends_with("Backed") {
                &[("A", "'a'"), ("B", "'b'")]
            } else {
                &[("X", "1")]
            };
            Some(Arc::new(Class {
                cases: values.iter().map(|(n, _)| n.to_string()).collect(),
                case_values: values
                    .iter()
                    .map(|(n, v)| (n.to_string(), v.to_string()))
                    .collect(),
                is_enum: true,
                is_final: true,
                ..class(
                    name,
                    &["UnitEnum", "BackedEnum"],
                    Vec::new(),
                    &[],
                    HashMap::new(),
                )
            }))
        }
        "PunProbe\\Tr" => Some(Arc::new(Class {
            is_trait: true,
            is_abstract: false,
            ..class(name, &[], Vec::new(), &[], HashMap::new())
        })),
        "PunProbe\\Defaults" => Some(Arc::new(class(
            name,
            &[],
            vec![
                template("A"),
                template("B"),
                Template {
                    default: Some("int".to_string()),
                    ..template("C")
                },
                template("D"),
            ],
            &[],
            HashMap::new(),
        ))),
        _ => None,
    }
}

struct WithTemplates;

impl Scope for WithTemplates {
    fn class(&self) -> Option<&str> {
        Some("PunProbe\\Child")
    }
    fn parent(&self) -> Option<String> {
        Some("PunProbe\\Coll".to_string())
    }
    fn resolve_name(&self, name: &str) -> String {
        qualify(name)
    }
    fn template(&self, name: &str) -> Option<Type> {
        let bound = match name {
            "T" => "mixed",
            "U" => "int|string",
            "V" => "Countable",
            _ => return None,
        };
        Some(resolve_str(
            &format!("__template<{name}, 'function probe()', {bound}>"),
            None,
        ))
    }
}

struct Late;

impl Scope for Late {
    fn parent(&self) -> Option<String> {
        None
    }
    fn resolve_name(&self, name: &str) -> String {
        qualify(name)
    }
    fn template(&self, name: &str) -> Option<Type> {
        let bound = match name {
            "E" => "BackedEnum",
            "F" => "PunProbe\\Backed",
            "G" => "array<int, string>",
            _ => return None,
        };
        Some(resolve_str(
            &format!("__template<{name}, 'function probe()', {bound}>"),
            None,
        ))
    }
}

#[test]
fn project_scope() {
    let f = fixture("type-scope.json");
    let mut failures = Vec::new();
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let input = row[1].as_str().unwrap();
            let want = row[2].as_str().unwrap();
            let node = phpdoc::parse(input).unwrap();
            let ty = match row[0].as_str() {
                Some("templates") => resolve_in(&node, &WithTemplates),
                Some("resolved") => resolve_late(&resolve_in(&node, &InNamespace)),
                Some("late") => match resolve_in(&node, &Late) {
                    Type::Object(name, args, _) => key_or_value_of(&args[0], name == "value-of"),
                    t => t,
                },
                Some(class) => resolve_in(&node, &InClass(class)),
                None => resolve_in(&node, &InNamespace),
            };
            let got = ty.describe(Level::Precise);
            if got != want {
                failures.push(format!("{} {input}: want {want}, got {got}", row[0]));
            }
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn decide_types() {
    let f = fixture("type-decide.json");
    let mut failures = Vec::new();
    for row in f.as_array().unwrap() {
        let native = row[0].as_str();
        let phpdoc = row[1].as_str();
        let want = row[2].as_str().unwrap();
        let native_type = native.map_or(Type::Mixed { explicit: false }, |n| resolve_str(n, None));
        let got =
            decide_type(native_type, phpdoc.map(|p| resolve_str(p, None))).describe(Level::Precise);
        if got != want {
            failures.push(format!("{native:?} / {phpdoc:?}: want {want}, got {got}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn project_super_types() {
    let f = fixture("type-project-super.json");
    let mut failures = Vec::new();
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let [a, b, want] = [0, 1, 2].map(|i| row[i].as_str().unwrap());
            let resolve = |s: &str| resolve_in(&phpdoc::parse(s).unwrap(), &InNamespace);
            let got = format!("{:?}", is_super_type_of(&resolve(a), &resolve(b)));
            if got != want {
                failures.push(format!("{a} isSuperTypeOf {b}: want {want}, got {got}"));
            }
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn add_and_remove_null() {
    let f = fixture("type-null.json");
    let mut failures = Vec::new();
    for row in f.as_array().unwrap() {
        let [input, added, removed] = [0, 1, 2].map(|i| row[i].as_str().unwrap());
        let ty = resolve_str(input, None);
        let got = [
            ty.clone().add_null().describe(Level::Precise),
            ty.remove_null().describe(Level::Precise),
        ];
        if got != [added, removed] {
            failures.push(format!("{input}: want {added} / {removed}, got {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn project_iterables_and_ancestors() {
    let f = fixture("type-project.json");
    let mut failures = Vec::new();
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let input = row[0].as_str().unwrap();
            let ty = resolve_in(&phpdoc::parse(input).unwrap(), &InNamespace);
            let ancestor = match &ty {
                Type::Object(name, _, _) if name == "PunProbe\\Coll" => {
                    Some(ty.describe(Level::Precise))
                }
                Type::Object(name, args, _) => symbols::lookup(name)
                    .and_then(|c| ancestor_args(&c, "PunProbe\\Coll", args))
                    .map(|args| {
                        Type::Object("PunProbe\\Coll".to_string(), args, false)
                            .describe(Level::Precise)
                    }),
                _ => None,
            };
            let got = (
                ty.iterable_key_type().describe(Level::Precise),
                ty.iterable_value_type().describe(Level::Precise),
                ancestor,
            );
            let want = (
                row[1].as_str().unwrap().to_string(),
                row[2].as_str().unwrap().to_string(),
                row[3].as_str().map(str::to_string),
            );
            if got != want {
                failures.push(format!("{input}: want {want:?}, got {got:?}"));
            }
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn traverse() {
    fn map(t: &Type) -> Type {
        if matches!(t, Type::Int | Type::IntRange(..) | Type::ConstInt(_)) {
            Type::String
        } else {
            t.traverse(&map)
        }
    }
    let f = fixture("type-traverse.json");
    let mut failures = Vec::new();
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let [input, want] = [0, 1].map(|i| row[i].as_str().unwrap());
            let ty = resolve_in(&phpdoc::parse(input).unwrap(), &WithTemplates);
            let got = map(&ty).describe(Level::Precise);
            if got != want {
                failures.push(format!("{input}: want {want}, got {got}"));
            }
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn tag_value_prefix() {
    let value = "array<int, string> $x text";
    let (node, offset) = phpdoc::parse_prefix(value).unwrap();
    assert_eq!(node, phpdoc::parse("array<int, string>").unwrap());
    assert_eq!(value[offset..].trim_start(), "$x text");
    assert!(phpdoc::parse_prefix("*NEVER* $x").is_err());
}

#[test]
fn pseudo_type_keywords_imported_or_namespaced() {
    struct Imported;
    impl Scope for Imported {
        fn parent(&self) -> Option<String> {
            None
        }
        fn resolve_name(&self, name: &str) -> String {
            qualify(name)
        }
        fn has_use_alias(&self, name: &str) -> bool {
            name == "integer"
        }
        fn in_namespace(&self) -> bool {
            true
        }
    }
    let describe =
        |s: &str| resolve_in(&phpdoc::parse(s).unwrap(), &Imported).describe(Level::Precise);
    assert_eq!(describe("integer"), "PunProbe\\integer");
    assert_eq!(describe("scalar"), "bool|float|int|string");
}

#[test]
fn object_class_names() {
    let f = fixture("type-object-class-names.json");
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let input = row[0].as_str().unwrap();
            let want: Vec<String> = row[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap().to_string())
                .collect();
            let ty = resolve_in(&phpdoc::parse(input).unwrap(), &InNamespace);
            assert_eq!(ty.object_class_names(), want, "{input}");
        }
        let f = fixture("type-object-class-names-compounds.json");
        for row in f.as_array().unwrap() {
            let types: Vec<_> = row["types"]
                .as_array()
                .unwrap()
                .iter()
                .map(|input| {
                    resolve_in(
                        &phpdoc::parse(input.as_str().unwrap()).unwrap(),
                        &InNamespace,
                    )
                })
                .collect();
            let ty = match row["kind"].as_str().unwrap() {
                "template" => Type::Template(Box::new(pun_phpstan::types::Template {
                    scope: "function classConstants()".into(),
                    name: "T".into(),
                    bound: if types.len() == 1 {
                        types[0].clone()
                    } else {
                        Type::Union(types)
                    },
                    default: None,
                    argument: false,
                })),
                "union" => Type::Union(types),
                "benevolent" => Type::Benevolent(types),
                "intersection" => Type::Intersection(types),
                other => panic!("unknown oracle constructor {other}"),
            };
            let want: Vec<_> = row["names"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap())
                .collect();
            assert_eq!(ty.object_class_names(), want, "{row}");
        }
    });
}

#[test]
fn constant_expressions() {
    let f = fixture("type-const-expr.json");
    let mut failures = Vec::new();
    symbols::with_classes(&class, || {
        for row in f.as_array().unwrap() {
            let input = row[1].as_str().unwrap();
            let want = row[2].as_str().unwrap();
            let tags = phpdoc::tags(format!("/** @method void m($a = {input}) */")).unwrap();
            let phpdoc::TagValue::Method { params, .. } = &tags[0].value else {
                panic!("{input}: no method tag");
            };
            let default = params[0].default.as_ref().unwrap();
            let ty = match row[0].as_str() {
                Some(class) => const_expr(default, &InClass(class)),
                None => const_expr(default, &InNamespace),
            };
            let got = ty.describe(Level::Precise);
            if got != want {
                failures.push(format!("{} {input}: want {want}, got {got}", row[0]));
            }
        }
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn global_type_aliases() {
    let f = fixture("type-global-aliases.json");
    for row in f.as_array().unwrap() {
        let aliases: Vec<(String, String)> = row[0]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
            .collect();
        let input = row[1].as_str().unwrap();
        let got = with_type_aliases(&aliases, || {
            assert!(has_global_alias("PunAlias"));
            resolve_in(&phpdoc::parse(input).unwrap(), &InNamespace).describe(Level::Precise)
        });
        assert_eq!(got, row[2].as_str().unwrap(), "{input}");
    }
    assert!(!has_global_alias("PunAlias"));
}

/// PHPStan 2.4.1's `dumpType()` with these `typeAliases`; `mixed` there is the *ERROR* of a parameter.
#[test]
fn global_type_aliases_with_parameters() {
    let aliases: Vec<(String, String)> = [
        ("PunPair<A of int|string, B = A>", "array{A, B}"),
        ("PunBox<T>", "array{value: T}"),
        ("PunPlain", "list<int>"),
    ]
    .map(|(name, ty)| (name.to_string(), ty.to_string()))
    .to_vec();
    for (input, expected) in [
        ("PunPair<int>", "array{int, int}"),
        ("PunPair<int, bool>", "array{int, bool}"),
        ("PunBox<PunBox<int>>", "array{value: array{value: int}}"),
        ("PunPlain", "list<int>"),
        ("PunPair<bool>", "*ERROR*"),
        ("PunBox<int, int>", "*ERROR*"),
        ("PunBox", "*ERROR*"),
    ] {
        let got = with_type_aliases(&aliases, || {
            assert!(has_global_alias("PunPair") && !has_global_alias("PunPai"));
            resolve_in(&phpdoc::parse(input).unwrap(), &InNamespace).describe(Level::Precise)
        });
        assert_eq!(got, expected, "{input}");
    }
}

#[test]
fn project_function_names_are_callable() {
    let callable = |s: &str| Type::ConstString(s.as_bytes().to_vec()).is_callable();
    let provider = |name: &str| name == "PunProbe\\f";
    symbols::with_functions(&provider, || {
        assert!(callable("PunProbe\\f").yes());
        assert!(callable("\\PunProbe\\f").yes());
        assert!(callable("PunProbe\\g").no());
    });
    assert!(callable("PunProbe\\f").no());
}

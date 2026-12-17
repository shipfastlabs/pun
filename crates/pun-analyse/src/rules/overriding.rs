//! OverridingMethodRule and ConsistentConstructorRule (InClassMethodNode), with MethodPrototypeFinder,
//! MethodVisibilityComparisonHelper, MethodParameterComparisonHelper and BetterReflection's
//! `ReflectionMethod::getPrototype()` (the tentative return types). User classes come from Mago's codex, built-in
//! ones from PHPStan's reflection (data/native-methods.json, written by scripts/export-native-methods.php).
//! checkPhpDocMethodSignatures (MethodSignatureRule) and checkMissingOverrideMethodAttribute are off below level 3.
//! ponytail: PHP 8.1 and up only, so the helpers' PHP 7 branches (no contravariance, covariance, tentative return
//! types or abstract trait methods) are left out; the trait walk still breaks competing declarations by name.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_codex::metadata::flags::MetadataFlags;
use mago_codex::metadata::function_like::FunctionLikeMetadata;
use mago_codex::metadata::parameter::FunctionLikeParameterMetadata;
use mago_codex::symbol::SymbolKind;
use mago_codex::visibility::Visibility;
use mago_syntax::cst::*;
use pun_phpstan::resolve::resolve_str;
use pun_phpstan::symbols;
use pun_phpstan::types::{
    Level, Tri, Type, decide_type, infer_template_types, intersect, is_super_type_of, mixed,
    resolve_template_types, union,
};
use serde_json::Value;
use serde_json::value::RawValue;

use super::declarations::has_tag;
use super::declared::{self, default_is_null, original_name};

pub(super) const ANCESTRY: usize = 64;
use super::Checker;
use crate::bitset::BitSet;

const TENTATIVE_TIP: &str = "Make it covariant, or use the #[\\ReturnTypeWillChange] attribute to temporarily suppress the error.";

struct Param {
    name: String,
    native: Type,
    optional: bool,
    variadic: bool,
    by_ref: bool,
}

struct NativeMethod {
    name: String,
    visibility: Visibility,
    is_static: bool,
    is_abstract: bool,
    is_final: bool,
    final_doc: bool,
    builtin: bool,
    variants: usize,
    params: Vec<Param>,
    ret: Type,
    tentative: Option<Type>,
    prototype: Option<String>,
    will_change: bool,
}

pub(super) struct NativeClass {
    pub(super) name: String,
    pub(super) parent: Option<String>,
    interfaces: Vec<String>,
    methods: HashMap<String, NativeMethod>,
    pub(super) properties: HashMap<String, NativeProperty>,
    pub(super) constant_types: HashMap<String, Type>,
}

pub(super) struct NativeProperty {
    pub(super) is_public: bool,
    pub(super) is_static: bool,
    pub(super) readonly: bool,
    pub(super) is_abstract: bool,
    pub(super) is_final: bool,
    pub(super) final_doc: bool,
    pub(super) virtual_: bool,
    pub(super) hooks: (bool, bool),
    pub(super) readable: bool,
    pub(super) writable: bool,
    pub(super) native: Option<Type>,
}

fn native_class(v: &Value) -> NativeClass {
    let name = v["name"].as_str().unwrap_or_default().to_string();
    let ty = |t: &Value| {
        t.as_str()
            .map_or_else(mixed, |s| resolve_str(s, Some(&name)))
    };
    let methods = v["methods"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(lower, m)| {
            let flag = |k: &str| m[k].as_bool().unwrap_or(false);
            let params = m["params"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| Param {
                    name: p[0].as_str().unwrap_or_default().to_string(),
                    native: ty(&p[1]),
                    optional: p[2].as_bool().unwrap_or(false),
                    variadic: p[3].as_bool().unwrap_or(false),
                    by_ref: p[4].as_bool().unwrap_or(false),
                })
                .collect();
            let method = NativeMethod {
                name: m["name"].as_str().unwrap_or_default().to_string(),
                visibility: match m["visibility"].as_str() {
                    Some("private") => Visibility::Private,
                    Some("protected") => Visibility::Protected,
                    _ => Visibility::Public,
                },
                is_static: flag("static"),
                is_abstract: flag("abstract"),
                is_final: flag("final"),
                final_doc: flag("finalDoc"),
                builtin: m["builtin"].as_bool().unwrap_or(true),
                variants: m["variants"].as_u64().unwrap_or(1) as usize,
                params,
                ret: ty(&m["return"]),
                tentative: m.get("tentative").map(ty),
                prototype: m["prototype"].as_str().map(str::to_string),
                will_change: flag("willChange"),
            };
            (lower.clone(), method)
        })
        .collect();
    let properties = v["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(n, p)| {
            let flag = |k: &str| p[k].as_bool().unwrap_or(false);
            let hook = |h: &str| {
                p["hooks"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == h))
            };
            let property = NativeProperty {
                is_public: p["visibility"] != "protected",
                is_static: flag("static"),
                readonly: flag("readonly"),
                is_abstract: flag("abstract"),
                is_final: flag("final"),
                final_doc: flag("finalDoc"),
                virtual_: flag("virtual"),
                hooks: (hook("get"), hook("set")),
                readable: p["readable"].as_bool().unwrap_or(true),
                writable: p["writable"].as_bool().unwrap_or(true),
                native: p["type"].as_str().map(|s| resolve_str(s, Some(&name))),
            };
            (n.clone(), property)
        })
        .collect();
    NativeClass {
        properties,
        parent: v["parent"].as_str().map(str::to_string),
        interfaces: v["interfaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        methods,
        constant_types: v["constantTypes"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(n, t)| Some((n.clone(), resolve_str(t.as_str()?, Some(&name)))))
            .collect(),
        name,
    }
}

/// data/native-methods.json's classes for the PHP version, each built on first use: a run reads a few dozen of them,
/// and building all of them up front cost about 7% of a small project's time and a large share of its peak memory.
pub(super) struct NativeClasses(HashMap<String, (&'static RawValue, OnceLock<NativeClass>)>);

impl NativeClasses {
    pub(super) fn get(&self, lower: &str) -> Option<&NativeClass> {
        let (raw, class) = self.0.get(lower)?;
        Some(class.get_or_init(|| {
            native_class(&serde_json::from_str(raw.get()).expect("data/native-methods.json"))
        }))
    }
}

pub(super) fn natives(php_version: u32) -> NativeClasses {
    #[derive(serde::Deserialize)]
    struct Data {
        #[serde(borrow)]
        classes: HashMap<String, &'static RawValue>,
        #[serde(borrow)]
        php84: HashMap<String, &'static RawValue>,
    }
    let mut data: Data = serde_json::from_str(include_str!("../../data/native-methods.json"))
        .expect("data/native-methods.json");
    if php_version < 80500 {
        data.classes.extend(data.php84);
    }
    NativeClasses(
        data.classes
            .into_iter()
            .filter(|(_, v)| v.get() != "null")
            .map(|(k, v)| (k, (v, OnceLock::new())))
            .collect(),
    )
}

#[derive(Clone, Copy)]
pub(super) enum Class<'a> {
    User(&'a ClassLikeMetadata),
    Builtin(&'a NativeClass),
}

#[derive(Clone, Copy)]
enum Found<'a> {
    User {
        declaring: &'a ClassLikeMetadata,
        implementing: Class<'a>,
        f: &'a FunctionLikeMetadata,
        name: mago_word::Word,
        visibility: Visibility,
    },
    Builtin {
        declaring: &'a NativeClass,
        m: &'a NativeMethod,
    },
}

struct Facts {
    declaring: String,
    accepts_named_arguments: bool,
    name: String,
    visibility: Visibility,
    is_static: bool,
    is_abstract: bool,
    final_by_keyword: bool,
    is_final: bool,
    builtin: bool,
    variants: usize,
    params: Vec<Param>,
    ret: Type,
    will_change: bool,
}

fn optional_flags(defaults: impl ExactSizeIterator<Item = bool> + DoubleEndedIterator) -> BitSet {
    let mut out = BitSet::new(defaults.len());
    let mut optional = true;
    for (i, d) in defaults.enumerate().rev() {
        optional &= d;
        out.set(i, optional);
    }
    out
}

fn has_attribute(f: &FunctionLikeMetadata, name: &[u8]) -> bool {
    f.attributes
        .iter()
        .any(|a| a.name.as_bytes().eq_ignore_ascii_case(name))
}

impl<'a> Checker<'a, '_> {
    pub(super) fn reflected(&self, name: &str) -> Option<Class<'a>> {
        if let Some(k) = self
            .codebase
            .get_class_like(name.as_bytes())
            .filter(|k| !k.flags.is_built_in())
        {
            return Some(Class::User(k));
        }
        self.natives
            .classes
            .get(&name.to_ascii_lowercase())
            .map(Class::Builtin)
    }

    fn native_method(&self, class: Class<'a>, lower: &str) -> Option<Found<'a>> {
        match class {
            Class::User(k) => {
                let id = k.declaring_method_ids.get(&mago_word::word(lower))?;
                let f = self.codebase.get_method_by_id(id)?;
                if f.flags.contains(MetadataFlags::MAGIC_METHOD) {
                    return None;
                }
                match self.reflected(&String::from_utf8_lossy(id.get_class_name().as_bytes()))? {
                    Class::User(declaring) => {
                        let implementing = k
                            .appearing_method_ids
                            .get(&mago_word::word(lower))
                            .and_then(|a| {
                                self.reflected(&String::from_utf8_lossy(
                                    a.get_class_name().as_bytes(),
                                ))
                            })
                            .unwrap_or(Class::User(declaring));
                        Some(Found::User {
                            declaring,
                            implementing,
                            f,
                            name: mago_word::word(lower),
                            visibility: self
                                .codebase
                                .get_method_visibility(k.name.as_bytes(), lower.as_bytes())
                                .unwrap_or(Visibility::Public),
                        })
                    }
                    builtin => self.native_method(builtin, lower),
                }
            }
            Class::Builtin(b) => {
                if let Some(m) = b.methods.get(lower) {
                    return Some(Found::Builtin { declaring: b, m });
                }
                b.parent
                    .iter()
                    .chain(&b.interfaces)
                    .filter_map(|p| self.reflected(p))
                    .find_map(|p| self.native_method(p, lower))
            }
        }
    }

    fn immediate_interfaces(&self, class: Class<'a>) -> Vec<Class<'a>> {
        let names: Vec<String> = match class {
            Class::User(k) => {
                let is_enum = k.kind == SymbolKind::Enum;
                let mut names: Vec<String> = k
                    .direct_parent_interfaces
                    .iter()
                    .map(|i| String::from_utf8_lossy(i.as_bytes()).into_owned())
                    .filter(|n| {
                        !is_enum
                            || !(n.starts_with("__internal_do_not_use__")
                                || n == "unitenum"
                                || n == "backedenum")
                    })
                    .collect();
                names.sort();
                if names.len() > 1
                    && let Some((_, order)) = self
                        .file_facts(k.span.file_id)
                        .and_then(|facts| facts.declarations.parents.get(&k.span.start.offset))
                {
                    let order: Vec<String> = order
                        .iter()
                        .map(|n| String::from_utf8_lossy(n).to_ascii_lowercase())
                        .collect();
                    names.sort_by_key(|n| {
                        order
                            .iter()
                            .position(|written| written == n)
                            .unwrap_or(usize::MAX)
                    });
                }
                if is_enum {
                    names.push("UnitEnum".to_string());
                    names.extend(k.enum_type.is_some().then(|| "BackedEnum".to_string()));
                }
                names
            }
            Class::Builtin(b) => b.interfaces.clone(),
        };
        let interfaces: Vec<_> = names.iter().filter_map(|n| self.reflected(n)).collect();
        let mut indirect = self
            .parent_class(class)
            .map(|p| self.native_interface_names(p))
            .unwrap_or_default();
        for interface in &interfaces {
            indirect.extend(self.native_interface_names(*interface));
        }
        interfaces
            .into_iter()
            .filter(|i| !indirect.contains(&class_display(self, *i).to_ascii_lowercase()))
            .collect()
    }

    fn native_interface_names(&self, class: Class<'a>) -> HashSet<String> {
        let mut names = HashSet::new();
        let mut pending = vec![class];
        let mut seen = HashSet::new();
        while let Some(class) = pending.pop() {
            match class {
                Class::User(k) => names.extend(
                    k.all_parent_interfaces
                        .iter()
                        .map(|i| i.to_string().to_ascii_lowercase()),
                ),
                Class::Builtin(b) => {
                    if seen.insert(&b.name) {
                        for name in &b.interfaces {
                            names.insert(name.to_ascii_lowercase());
                            pending.extend(self.reflected(name));
                        }
                        pending.extend(self.parent_class(class));
                    }
                }
            }
        }
        names
    }

    pub(super) fn parent_class(&self, class: Class<'a>) -> Option<Class<'a>> {
        match class {
            Class::User(k) => {
                self.reflected(&String::from_utf8_lossy(k.direct_parent_class?.as_bytes()))
            }
            Class::Builtin(b) => self.reflected(b.parent.as_deref()?),
        }
    }

    fn br_prototype(&self, implementing: Class<'a>, lower: &str) -> Option<Found<'a>> {
        self.br_prototype_at(implementing, lower, 0)
    }

    fn br_prototype_at(
        &self,
        implementing: Class<'a>,
        lower: &str,
        depth: usize,
    ) -> Option<Found<'a>> {
        if depth > ANCESTRY {
            return None;
        }
        if let Class::Builtin(b) = implementing {
            let p = self.reflected(b.methods.get(lower)?.prototype.as_deref()?)?;
            return self.native_method(p, lower);
        }
        for i in self.immediate_interfaces(implementing) {
            if let Some(m) = self.native_method(i, lower) {
                return Some(m);
            }
        }
        let parent = self.native_method(self.parent_class(implementing)?, lower)?;
        let prototype = if self.found_abstract(parent) {
            parent
        } else if self.found_visibility(parent).is_private() {
            return None;
        } else {
            self.br_prototype_at(implementing_of(parent), lower, depth + 1)
                .unwrap_or(parent)
        };
        (lower != "__construct" || self.found_abstract(prototype)).then_some(prototype)
    }

    /// ConstructorsHelper::getConstructors() without the class's own constructor: the methods of
    /// `additionalConstructors` that class `k` declares itself (a trait's counts), and whose prototype is declared by
    /// the class the entry names, `Bootable::start` covering every `start()` that implements it. Each is named as the
    /// entry writes it.
    pub(super) fn additional_constructors_of(&self, k: &'a ClassLikeMetadata) -> Vec<String> {
        let mut constructors = Vec::new();
        for entry in self.additional_constructors {
            let (class_name, method_name) = entry.split_once("::").unwrap_or((entry, ""));
            let lower = method_name.to_ascii_lowercase();
            let Some(method) = self.native_method(Class::User(k), &lower) else {
                continue;
            };
            if !matches!(implementing_of(method), Class::User(i) if i.name == k.name) {
                continue;
            }
            let prototype = self.br_prototype(Class::User(k), &lower).unwrap_or(method);
            if class_display(self, implementing_of(prototype)) == class_name {
                constructors.push(method_name.to_string());
            }
        }
        constructors
    }

    fn found_abstract(&self, found: Found<'a>) -> bool {
        match found {
            Found::User { declaring, f, .. } => self.method_abstract(declaring, f),
            Found::Builtin { m, .. } => m.is_abstract,
        }
    }

    fn found_visibility(&self, found: Found<'a>) -> Visibility {
        match found {
            Found::User { visibility, .. } => visibility,
            Found::Builtin { m, .. } => m.visibility,
        }
    }

    pub(super) fn localize(
        &self,
        t: &Type,
        declaring: &ClassLikeMetadata,
        k: &ClassLikeMetadata,
    ) -> Type {
        let t = if declaring.kind == SymbolKind::Trait {
            let name = original_name(declaring);
            let class = original_name(k);
            let map = |t: &Type| -> Type {
                fn go(t: &Type, name: &str, class: &str) -> Type {
                    match t {
                        Type::Object(n, args, exact) if n.eq_ignore_ascii_case(name) => {
                            Type::Object(class.to_string(), args.clone(), *exact)
                        }
                        Type::Static(n, args) if n.eq_ignore_ascii_case(name) => {
                            Type::Static(class.to_string(), args.clone())
                        }
                        _ => t.traverse(&|t| go(t, name, class)),
                    }
                }
                go(t, &name, &class)
            };
            map(t)
        } else {
            t.clone()
        };
        self.with_ancestor_args(&t, k)
    }

    fn instantiate(&self, t: &Type, declaring: &ClassLikeMetadata, k: &ClassLikeMetadata) -> Type {
        let t = self.localize(t, declaring, k);
        let name = original_name(declaring);
        let Some(args) = self.ancestor_args(k, &name) else {
            return t;
        };
        let templates = declared::class_templates(self, declaring)
            .into_iter()
            .map(|t| Type::Template(Box::new(t)))
            .collect();
        let map = infer_template_types(
            &Type::Object(name.clone(), templates, false),
            &Type::Object(name, args, false),
        );
        resolve_template_types(&t, &map)
    }

    fn with_ancestor_args(&self, t: &Type, k: &ClassLikeMetadata) -> Type {
        match t {
            Type::Static(n, args) if args.is_empty() => match self.ancestor_args(k, n) {
                Some(args) => Type::Static(n.clone(), args),
                None => t.clone(),
            },
            _ => t.traverse(&|t| self.with_ancestor_args(t, k)),
        }
    }

    fn ancestor_args(&self, k: &ClassLikeMetadata, name: &str) -> Option<Vec<Type>> {
        let s = symbols::lookup(&original_name(k))?;
        let (_, args) = s
            .generics
            .iter()
            .find(|(a, _)| a.eq_ignore_ascii_case(name))?;
        Some(args.iter().map(|a| resolve_str(a, None)).collect())
    }

    fn native_variadic(&self, p: &FunctionLikeParameterMetadata) -> bool {
        p.flags.is_variadic()
            && self.file_contents(p.span.file_id).is_none_or(|contents| {
                let head =
                    &contents[p.span.start.offset as usize..p.name_span.start.offset as usize];
                let head = head
                    .iter()
                    .rposition(|b| *b == b']')
                    .map_or(head, |i| &head[i + 1..]);
                head.windows(3).any(|w| w == b"...")
            })
    }

    fn facts(&self, found: Found<'a>, k: &ClassLikeMetadata) -> Facts {
        match found {
            Found::Builtin { declaring, m } => Facts {
                declaring: declaring.name.clone(),
                accepts_named_arguments: true,
                name: m.name.clone(),
                visibility: m.visibility,
                is_static: m.is_static,
                is_abstract: m.is_abstract,
                final_by_keyword: m.is_final,
                is_final: m.final_doc,
                builtin: m.builtin,
                variants: m.variants,
                params: m
                    .params
                    .iter()
                    .map(|p| Param {
                        name: p.name.clone(),
                        native: self.with_ancestor_args(&p.native, k),
                        optional: p.optional,
                        variadic: p.variadic,
                        by_ref: p.by_ref,
                    })
                    .collect(),
                ret: self.with_ancestor_args(&m.ret, k),
                will_change: m.will_change,
            },
            Found::User {
                declaring,
                implementing,
                f,
                name,
                visibility,
            } => {
                let ty = |t: &Type| self.localize(t, declaring, k);
                let meta = f.method_metadata.as_ref();
                let final_by_keyword = meta.is_some_and(|m| m.is_final)
                    && f.name_span
                        .and_then(|name| self.has_modifier(f.span, name, b"final"))
                        .unwrap_or(true);
                let doc_final = declared::doc_at(self, f.span)
                    .is_some_and(|(_, entry, _)| has_tag(&entry.names, &["@final"]));
                let optional = optional_flags(
                    f.parameters
                        .iter()
                        .map(|p| p.flags.has_default() || self.native_variadic(p)),
                );
                let owner = if declaring.kind.is_trait() {
                    match implementing {
                        Class::User(k) => k,
                        Class::Builtin(_) => declaring,
                    }
                } else {
                    declaring
                };
                let reflected_name = self
                    .codebase
                    .get_method_original_name(owner.name.as_bytes(), name.as_bytes())
                    .unwrap_or(f.original_name);
                Facts {
                    declaring: declared::original_name(owner),
                    accepts_named_arguments: declared::reflected_accepts_named(
                        self,
                        owner,
                        &name.to_string(),
                    ),
                    name: String::from_utf8_lossy(reflected_name.as_bytes()).into_owned(),
                    visibility,
                    is_static: meta.is_some_and(|m| m.is_static),
                    is_abstract: self.method_abstract(declaring, f),
                    final_by_keyword,
                    is_final: final_by_keyword || doc_final,
                    builtin: false,
                    variants: 1,
                    params: f
                        .parameters
                        .iter()
                        .zip(optional.iter())
                        .map(|(p, optional)| {
                            let native = p
                                .type_declaration_metadata
                                .as_ref()
                                .map_or_else(mixed, |t| {
                                    ty(&declared::from_tunion(self, &t.type_union, declaring))
                                });
                            let null_default = !p.flags.is_promoted_property()
                                && p.default_type
                                    .as_ref()
                                    .is_some_and(|d| d.type_union.is_null());
                            Param {
                                name: String::from_utf8_lossy(&p.name.0.as_bytes()[1..])
                                    .into_owned(),
                                native: if null_default {
                                    native.add_null()
                                } else {
                                    native
                                },
                                optional,
                                variadic: self.native_variadic(p),
                                by_ref: p.flags.is_by_reference(),
                            }
                        })
                        .collect(),
                    ret: f
                        .return_type_declaration_metadata
                        .as_ref()
                        .map_or_else(mixed, |t| {
                            ty(&declared::from_tunion(self, &t.type_union, declaring))
                        }),
                    will_change: has_attribute(f, b"ReturnTypeWillChange"),
                }
            }
        }
    }

    fn declaring_display(&self, k: &ClassLikeMetadata, found: Found<'a>) -> String {
        let name = match found {
            Found::User {
                declaring,
                implementing,
                ..
            } if declaring.kind.is_trait() => class_display(self, implementing),
            Found::User { declaring, .. } => self.display(declaring),
            Found::Builtin { declaring, .. } => declaring.name.clone(),
        };
        self.ancestor_display(k, &name)
    }

    pub(super) fn ancestor_display(&self, k: &ClassLikeMetadata, name: &str) -> String {
        match self.ancestor_args(k, name) {
            Some(args) => format!(
                "{name}<{}>",
                args.iter()
                    .map(|a| a.describe(Level::TypeOnly))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            None => name.to_string(),
        }
    }

    fn find_prototype(
        &self,
        k: &'a ClassLikeMetadata,
        lower: &str,
    ) -> Option<(Found<'a>, bool, Found<'a>)> {
        let class = Class::User(k);
        for i in self.immediate_interfaces(class) {
            if let Some(m) = self.native_method(i, lower) {
                return Some((m, true, m));
            }
        }
        for t in self.traits(k) {
            if let Some(m) = self.native_method(Class::User(t), lower)
                && self.found_abstract(m)
            {
                return Some((m, false, m));
            }
        }
        let method = self.native_method(self.parent_class(class)?, lower)?;
        if self.found_visibility(method).is_private() {
            return None;
        }
        let mut prototype = method;
        if lower == "__construct" {
            let real = self
                .br_prototype(implementing_of(method), lower)
                .unwrap_or(method);
            if !self.found_abstract(real) {
                return None;
            }
            if let Some(m) = self
                .all_interfaces(self.parent_class(class)?)
                .into_iter()
                .find_map(|i| self.native_method(i, lower))
            {
                prototype = m;
            }
        }
        Some((prototype, true, method))
    }

    fn traits(&self, k: &'a ClassLikeMetadata) -> Vec<&'a ClassLikeMetadata> {
        let mut out = Vec::new();
        let mut current = Some(k);
        let mut classes = HashSet::new();
        let mut traits = HashSet::new();
        while let Some(k) = current
            && classes.insert(k.name)
        {
            let direct = |k: &ClassLikeMetadata| {
                let mut names: Vec<_> = k.direct_trait_names().collect();
                names.sort();
                names
                    .into_iter()
                    .filter_map(|t| self.codebase.get_class_like(t.as_bytes()))
                    .collect::<VecDeque<_>>()
            };
            let mut pending = direct(k);
            while let Some(t) = pending.pop_front() {
                if !traits.insert(t.name) {
                    continue;
                }
                out.push(t);
                pending.extend(direct(t));
            }
            current = k
                .direct_parent_class
                .and_then(|p| self.codebase.get_class_like(p.as_bytes()));
        }
        out
    }

    pub(super) fn all_interfaces(&self, class: Class<'a>) -> Vec<Class<'a>> {
        let immediate = self.immediate_interfaces(class);
        let mut out = immediate.clone();
        let mut seen: HashSet<_> = out.iter().map(|i| class_display(self, *i)).collect();
        for parent in std::iter::successors(self.parent_class(class), |p| self.parent_class(*p))
            .take(ANCESTRY)
        {
            for interface in self.immediate_interfaces(parent) {
                if seen.insert(class_display(self, interface)) {
                    out.push(interface);
                }
                self.collect_interfaces(interface, &mut out, &mut seen);
            }
        }
        for interface in immediate {
            self.collect_interfaces(interface, &mut out, &mut seen);
        }
        out
    }

    fn collect_interfaces(
        &self,
        interface: Class<'a>,
        out: &mut Vec<Class<'a>>,
        seen: &mut HashSet<String>,
    ) {
        let mut pending = vec![interface];
        let mut collected = HashSet::new();
        let mut steps = 0;
        while let Some(c) = pending.pop()
            && steps <= ANCESTRY * ANCESTRY
        {
            steps += 1;
            for i in self.immediate_interfaces(c) {
                let name = class_display(self, i);
                if collected.insert(name.clone()) {
                    if seen.insert(name) {
                        out.push(i);
                    }
                    pending.push(i);
                }
            }
        }
    }
}

fn implementing_of(found: Found) -> Class {
    match found {
        Found::User { implementing, .. } => implementing,
        Found::Builtin { declaring, .. } => Class::Builtin(declaring),
    }
}

type Message = (&'static str, String, Option<&'static str>, bool);

fn compatible(a: &Type, b: &Type, mixed_explicitness: bool) -> bool {
    match (a, b) {
        (Type::Mixed { explicit }, Type::Mixed { explicit: other }) if mixed_explicitness => {
            !explicit || *other
        }
        (Type::Mixed { .. }, _) => true,
        _ => is_super_type_of(a, b).yes(),
    }
}

fn compare_visibility(
    prototype: &Facts,
    prototype_class: &str,
    method: &Facts,
    method_class: &str,
) -> Option<Message> {
    let message = if prototype.visibility.is_public() {
        if method.visibility.is_public() {
            return None;
        }
        format!(
            "{} method {method_class}::{}() overriding public method {prototype_class}::{}() should also be public.",
            if method.visibility.is_private() {
                "Private"
            } else {
                "Protected"
            },
            method.name,
            prototype.name,
        )
    } else if method.visibility.is_private() {
        format!(
            "Private method {method_class}::{}() overriding protected method {prototype_class}::{}() should be protected or public.",
            method.name, prototype.name,
        )
    } else {
        return None;
    };
    Some(("method.visibility", message, None, false))
}

fn compare_parameters(
    prototype: &Facts,
    prototype_class: &str,
    method: &Facts,
    method_class: &str,
    ignorable: bool,
    collected: &mut Vec<String>,
) -> Vec<Message> {
    let mut out = Vec::new();
    let mut push = |id: &'static str, message: String| out.push((id, message, None, ignorable));
    let (pname, mname) = (&prototype.name, &method.name);
    let params = &method.params;
    let mut after_variadic = false;
    for (i, pp) in prototype.params.iter().enumerate() {
        let n = i + 1;
        let Some(mp) = params.get(i) else {
            push(
                "parameter.missing",
                format!(
                    "Method {method_class}::{mname}() overrides method {prototype_class}::{pname}() but misses parameter #{n} ${}.",
                    pp.name
                ),
            );
            continue;
        };
        if prototype.accepts_named_arguments && pp.name != mp.name {
            collected.push(super::named_argument::rename(
                &prototype.declaring,
                pname,
                &method.declaring,
                &pp.name,
                &mp.name,
            ));
        }
        let these = format!(
            "Parameter #{n} ${} of method {method_class}::{mname}()",
            mp.name
        );
        let that = format!(
            "parameter #{n} ${} of method {prototype_class}::{pname}()",
            pp.name
        );
        if !pp.by_ref {
            if mp.by_ref {
                push(
                    "parameter.byRef",
                    format!(
                        "{these} is passed by reference but {that} is not passed by reference."
                    ),
                );
            }
        } else if !mp.by_ref {
            push(
                "parameter.notByRef",
                format!("{these} is not passed by reference but {that} is passed by reference."),
            );
        }
        if pp.variadic {
            after_variadic = true;
            if !mp.variadic {
                if !mp.optional {
                    if params.len() != n {
                        push("parameter.notOptional", format!("{these} is not optional."));
                        continue;
                    }
                    push(
                        "parameter.notVariadic",
                        format!("{these} is not variadic but {that} is variadic."),
                    );
                    continue;
                } else if params.len() == n {
                    push("parameter.notVariadic", format!("{these} is not variadic."));
                }
            }
        } else if mp.variadic {
            for (j, rest) in prototype.params[i..].iter().enumerate() {
                if is_super_type_of(&mp.native, &rest.native).yes() {
                    continue;
                }
                push(
                    "method.childParameterType",
                    format!(
                        "Parameter #{n} ...${} ({}) of method {method_class}::{mname}() is not contravariant with parameter #{} ${} ({}) of method {prototype_class}::{pname}().",
                        mp.name,
                        mp.native.describe(Level::TypeOnly),
                        i + j + 1,
                        rest.name,
                        rest.native.describe(Level::TypeOnly),
                    ),
                );
            }
            break;
        }
        if pp.optional && !mp.optional {
            push(
                "parameter.notOptional",
                format!("{these} is required but {that} is optional."),
            );
        }
        if !compatible(&mp.native, &pp.native, false) {
            push(
                "method.childParameterType",
                format!(
                    "Parameter #{n} ${} ({}) of method {method_class}::{mname}() is not contravariant with parameter #{n} ${} ({}) of method {prototype_class}::{pname}().",
                    mp.name,
                    mp.native.describe(Level::TypeOnly),
                    pp.name,
                    pp.native.describe(Level::TypeOnly),
                ),
            );
        }
    }
    let last = params.len().saturating_sub(1);
    for (j, mp) in params.iter().enumerate().skip(prototype.params.len()) {
        let these = format!(
            "Parameter #{} ${} of method {method_class}::{mname}()",
            j + 1,
            mp.name
        );
        if j == last && after_variadic && !mp.variadic {
            push("parameter.notVariadic", format!("{these} is not variadic."));
        } else if !mp.optional {
            push("parameter.notOptional", format!("{these} is not optional."));
        }
    }
    out
}

fn analysed(c: &Checker, m: &Method, name: &str, k: &ClassLikeMetadata) -> Facts {
    let lower = name.to_ascii_lowercase();
    let aliased = c.in_trait().and_then(|_| {
        k.trait_visibility_map
            .get(&mago_word::word(&lower))
            .copied()
    });
    let visibility = if let Some(v) = aliased {
        v
    } else if m.modifiers.contains_private() {
        Visibility::Private
    } else if m.modifiers.contains_protected() {
        Visibility::Protected
    } else {
        Visibility::Public
    };
    let params = &m.parameter_list.parameters;
    let optional = optional_flags(
        params
            .iter()
            .map(|p| p.default_value.is_some() || p.ellipsis.is_some()),
    );
    let native_ret = m
        .return_type_hint
        .as_ref()
        .map_or_else(mixed, |r| declared::native(c, &r.hint, Some(k)));
    let ret = match lower.as_str() {
        "__construct" | "__destruct" | "__unset" | "__wakeup" | "__clone" | "__set"
        | "__unserialize" => Type::Void,
        "__tostring" => Type::String,
        "__isset" => Type::Bool,
        "__sleep" => Type::array(Type::Int, Type::String),
        "__set_state" => intersect(vec![Type::ObjectWithoutClass, native_ret]),
        "__debuginfo" => intersect(vec![
            union(vec![
                Type::array(
                    Type::Mixed { explicit: true },
                    Type::Mixed { explicit: true },
                ),
                Type::Null,
            ]),
            native_ret,
        ]),
        "__serialize" => Type::array(
            Type::Mixed { explicit: true },
            Type::Mixed { explicit: true },
        ),
        _ => native_ret,
    };
    fn static_to_object(t: &Type) -> Type {
        match t {
            Type::Static(n, args) => Type::Object(n.clone(), args.clone(), false),
            _ => t.traverse(&static_to_object),
        }
    }
    Facts {
        declaring: declared::original_name(k),
        accepts_named_arguments: true,
        name: name.to_string(),
        visibility,
        is_static: m.modifiers.contains_static(),
        is_abstract: m.modifiers.contains_abstract(),
        final_by_keyword: false,
        is_final: false,
        builtin: false,
        variants: 1,
        params: params
            .iter()
            .zip(optional.iter())
            .map(|(p, optional)| {
                let native = p
                    .hint
                    .as_ref()
                    .map_or_else(mixed, |h| declared::native(c, h, Some(k)));
                Param {
                    name: String::from_utf8_lossy(&p.variable.name[1..]).into_owned(),
                    native: if default_is_null(p) && !p.is_promoted_property() {
                        native.add_null()
                    } else {
                        native
                    },
                    optional,
                    variadic: p.ellipsis.is_some(),
                    by_ref: p.ampersand.is_some(),
                }
            })
            .collect(),
        ret: if k.flags.is_final() {
            static_to_object(&ret)
        } else {
            ret
        },
        will_change: false,
    }
}

fn attribute(c: &Checker, m: &Method, name: &str) -> bool {
    m.attribute_lists
        .iter()
        .flat_map(|l| l.attributes.iter())
        .any(|a| c.resolved(&a.name).eq_ignore_ascii_case(name))
}

pub(super) fn method<'arena>(c: &mut Checker<'_, 'arena>, m: &Method<'arena>, name: &str) {
    let k = c
        .class_scope()
        .expect("a method is walked inside its class-like");
    let mut collected = Vec::new();
    let messages = declared::with_classes(c, || {
        let mut out = Vec::new();
        if c.method_rules.overriding_method {
            out = overriding_method(c, m, name, k, &mut collected);
            if out.is_empty() && c.level >= 3 {
                out = method_signature(c, m, name, k);
            }
        }
        if c.method_rules.consistent_constructor {
            out.extend(consistent_constructor(c, m, name, k, &mut collected));
        }
        out
    });
    for record in collected {
        c.report(m, super::named_argument::ID, record, None);
    }
    for (id, message, tip, ignorable) in messages {
        let count = c.errors.len();
        if ignorable {
            c.report(m, id, message, tip);
        } else if id == "method.visibility" {
            c.report_non_ignorable(m.name, id, message, tip);
        } else {
            c.report_non_ignorable(m, id, message, tip);
        }
        if id == "method.override" {
            c.fixable_since(count);
        }
    }
}

fn overriding_method<'a>(
    c: &Checker<'a, '_>,
    m: &Method,
    name: &str,
    k: &'a ClassLikeMetadata,
    collected: &mut Vec<String>,
) -> Vec<Message> {
    let lower = name.to_ascii_lowercase();
    let method = analysed(c, m, name, k);
    let class = c.display(k);
    let Some((prototype, check_visibility, inheritance)) = c.find_prototype(k, &lower) else {
        if lower == "__construct"
            && let Some(parent) = c.parent_class(Class::User(k))
            && let Some(constructor) = c.native_method(parent, "__construct")
        {
            let parent_display = match parent {
                Class::User(p) => c.ancestor_display(k, &c.display(p)),
                Class::Builtin(p) => c.ancestor_display(k, &p.name),
            };
            let facts = c.facts(constructor, k);
            if facts.final_by_keyword {
                return vec![(
                    "method.parentMethodFinal",
                    format!(
                        "Method {class}::{name}() overrides final method {parent_display}::{}().",
                        facts.name
                    ),
                    None,
                    false,
                )];
            }
            if facts.is_final {
                return vec![(
                    "method.parentMethodFinalByPhpDoc",
                    format!(
                        "Method {class}::{name}() overrides @final method {parent_display}::{}().",
                        facts.name
                    ),
                    None,
                    true,
                )];
            }
            if method.is_abstract && !facts.is_abstract {
                return vec![(
                    "method.abstractOverridingNonAbstract",
                    format!(
                        "Cannot make non-abstract method {}::{}() abstract in class {class}.",
                        c.declaring_display(k, constructor),
                        facts.name
                    ),
                    None,
                    false,
                )];
            }
        }
        if attribute(c, m, "Override") {
            return vec![(
                "method.override",
                format!(
                    "Method {class}::{name}() has #[\\Override] attribute but does not override any method."
                ),
                None,
                false,
            )];
        }
        return Vec::new();
    };
    let mut out = Vec::new();
    let inheritance_facts = c.facts(inheritance, k);
    let inheritance_class = c.declaring_display(k, inheritance);
    if inheritance_facts.final_by_keyword {
        out.push((
            "method.parentMethodFinal",
            format!(
                "Method {class}::{name}() overrides final method {inheritance_class}::{}().",
                inheritance_facts.name
            ),
            None,
            false,
        ));
    } else if inheritance_facts.is_final {
        out.push((
            "method.parentMethodFinalByPhpDoc",
            format!(
                "Method {class}::{name}() overrides @final method {inheritance_class}::{}().",
                inheritance_facts.name
            ),
            None,
            true,
        ));
    }
    let facts = c.facts(prototype, k);
    let prototype_class = c.declaring_display(k, prototype);
    let pname = &facts.name;
    if facts.is_static {
        if !method.is_static {
            out.push((
                "method.nonStatic",
                format!("Non-static method {class}::{name}() overrides static method {prototype_class}::{pname}()."),
                None,
                false,
            ));
        }
    } else if method.is_static {
        out.push((
            "method.static",
            format!("Static method {class}::{name}() overrides non-static method {prototype_class}::{pname}()."),
            None,
            false,
        ));
    }
    if method.is_abstract && !facts.is_abstract {
        out.push((
            "method.abstractOverridingNonAbstract",
            format!("Cannot make non-abstract method {prototype_class}::{pname}() abstract in class {class}."),
            None,
            false,
        ));
    }
    if check_visibility {
        out.extend(compare_visibility(
            &facts,
            &prototype_class,
            &method,
            &class,
        ));
    }
    if facts.variants != 1 {
        return out;
    }
    let real = c.br_prototype(Class::User(k), &lower);
    let tentative = match real {
        Some(Found::Builtin { m, .. }) => m.tentative.clone(),
        _ => None,
    };
    if let (Some(real), Some(tentative)) = (real, &tentative)
        && !attribute(c, m, "ReturnTypeWillChange")
        && !facts.will_change
        && !compatible(tentative, &method.ret, true)
    {
        out.push((
            "method.tentativeReturnType",
            format!(
                "Return type {} of method {class}::{name}() is not covariant with tentative return type {} of method {}::{}().",
                method.ret.describe(Level::TypeOnly),
                tentative.describe(Level::TypeOnly),
                c.declaring_display(k, real),
                c.facts(real, k).name,
            ),
            Some(TENTATIVE_TIP),
            false,
        ));
    }
    out.extend(compare_parameters(
        &facts,
        &prototype_class,
        &method,
        &class,
        false,
        collected,
    ));
    let report_return = real.is_none() || tentative.is_none() || !facts.builtin;
    if report_return && !compatible(&facts.ret, &method.ret, true) {
        out.push((
            "method.childReturnType",
            format!(
                "Return type {} of method {class}::{name}() is not covariant with return type {} of method {prototype_class}::{pname}().",
                method.ret.describe(Level::TypeOnly),
                facts.ret.describe(Level::TypeOnly),
            ),
            None,
            false,
        ));
    }
    out
}

fn method_signature<'a>(
    c: &Checker<'a, '_>,
    m: &Method,
    name: &str,
    k: &'a ClassLikeMetadata,
) -> Vec<Message> {
    let lower = name.to_ascii_lowercase();
    let is_static = m.modifiers.contains_static();
    if lower == "__construct"
        || (is_static && !c.on(crate::rules::Switches::STATIC_METHOD_SIGNATURES))
        || m.modifiers.contains_private()
    {
        return Vec::new();
    }
    let report_maybes = c.on(crate::rules::Switches::MAYBES_IN_METHOD_SIGNATURES);
    let impure = c.on(crate::rules::Switches::METHOD_PURITY_OVERRIDE)
        && declared::method_purity(c, k, lower.as_bytes()).0 == Some(false);
    let mut parents: Vec<Found> = Vec::new();
    if let Some(parent) = c.parent_class(Class::User(k))
        && let Some(found) = c.native_method(parent, &lower)
        && c.found_visibility(found) != Visibility::Private
    {
        parents.push(found);
    }
    parents.extend(
        c.all_interfaces(Class::User(k))
            .into_iter()
            .filter_map(|i| c.native_method(i, &lower)),
    );
    for t in c.traits(k) {
        if let Some(f) = c.codebase.get_method(t.name.as_bytes(), lower.as_bytes())
            && f.method_metadata.as_ref().is_some_and(|mm| mm.is_abstract)
        {
            parents.push(Found::User {
                declaring: t,
                implementing: Class::User(t),
                f,
                name: f.name,
                visibility: f
                    .method_metadata
                    .as_ref()
                    .map_or(Visibility::Public, |m| m.visibility),
            });
        }
    }
    let class = c.display(k);
    let method = analysed(c, m, name, k);
    let (own_docs, own_return) =
        match super::missing_types::declaring(c, mago_span::HasSpan::span(m)) {
            Some(declaring) => declared::method_phpdoc_signature(c, m, declaring, k),
            None => Default::default(),
        };
    let own_params: Vec<(Type, Option<Type>)> = m
        .parameter_list
        .parameters
        .iter()
        .zip(&method.params)
        .map(|(p, facts)| {
            let phpdoc = own_docs.get(&facts.name).cloned().map(|t| {
                if default_is_null(p) && !declared::has_template(&t) {
                    t.add_null()
                } else {
                    t
                }
            });
            (facts.native.clone(), phpdoc)
        })
        .collect();
    let mut out = Vec::new();
    for found in parents {
        let parent = format!(
            "{}::{}()",
            c.declaring_display(k, found),
            c.facts(found, k).name
        );
        if impure && let Some(message) = purity_message(c, found, &lower, &class, name, &parent) {
            out.push(message);
        }
        let facts = c.facts(found, k);
        if facts.variants != 1 {
            continue;
        }
        let (parent_docs, parent_return) = match found {
            Found::User {
                declaring,
                implementing,
                f,
                ..
            } => {
                let owner = match implementing {
                    Class::User(owner) if declaring.kind.is_trait() => owner,
                    _ => declaring,
                };
                let rename = |t: Type| {
                    if declaring.kind.is_trait() {
                        self_to(&t, declaring, owner)
                    } else {
                        t
                    }
                };
                // a trait's abstract method is resolved in the class implementing it, with the trait's templates as
                // the class's `@use` gives them
                let (docs, ret) = (declaring.kind.is_trait()
                    && matches!(implementing, Class::User(t) if t.name == declaring.name))
                .then(|| declared::trait_phpdoc_signature(c, f, declaring, k))
                .flatten()
                .unwrap_or_else(|| declared::reflected_phpdoc_signature(c, f, owner, &facts.name));
                let docs: Vec<Option<Type>> = f
                    .parameters
                    .iter()
                    .map(|p| {
                        let name = String::from_utf8_lossy(&p.name.0.as_bytes()[1..]).into_owned();
                        docs.get(&name).map(|t| {
                            let null_default = p
                                .default_type
                                .as_ref()
                                .is_some_and(|d| d.type_union.is_null());
                            let t = if null_default && !declared::has_template(t) {
                                t.clone().add_null()
                            } else {
                                t.clone()
                            };
                            c.instantiate(&rename(t), owner, k)
                        })
                    })
                    .collect();
                (docs, ret.map(|t| c.instantiate(&rename(t), owner, k)))
            }
            Found::Builtin { .. } => (Vec::new(), None),
        };
        // PhpDocsResolver::transformStaticType() moves `static` in the method's own types to the class too
        let returned = transform_static(
            &decide_type(
                method.ret.clone(),
                own_return.as_ref().map(Type::resolve_to_bounds),
            ),
            k,
        );
        let original_parent = decide_type(
            facts.ret.clone(),
            parent_return.as_ref().map(Type::resolve_to_bounds),
        );
        let parent_returned = transform_static(&original_parent, k);
        let compatible = if (returned.is_void().yes()
            && matches!(parent_returned, Type::Mixed { .. }))
            || parent_returned.is_void().yes()
        {
            Tri::Yes
        } else {
            is_super_type_of(&parent_returned, &returned)
        };
        if compatible.no() || (!compatible.yes() && report_maybes) {
            out.push((
                "method.childReturnType",
                format!(
                    "Return type ({}) of method {class}::{name}() should be {} with return type ({}) of method {parent}",
                    decide_type(method.ret.clone(), own_return.clone()).describe(Level::Value),
                    if compatible.no() { "compatible" } else { "covariant" },
                    original_parent.describe(Level::Value),
                ),
                None,
                true,
            ));
        }
        for (i, ((native, phpdoc), parent_param)) in
            own_params.iter().zip(&facts.params).enumerate()
        {
            let parent_doc = parent_docs.get(i).cloned().flatten();
            let own = transform_static(
                &decide_type(native.clone(), phpdoc.as_ref().map(Type::resolve_to_bounds)),
                k,
            );
            let original_parent = decide_type(
                parent_param.native.clone(),
                parent_doc.as_ref().map(Type::resolve_to_bounds),
            );
            let result = is_super_type_of(&own, &transform_static(&original_parent, k));
            if result.yes() || (!result.no() && !report_maybes) {
                continue;
            }
            out.push((
                "method.childParameterType",
                format!(
                    "Parameter #{} ${} ({}) of method {class}::{name}() should be {} with parameter ${} ({}) of method {parent}",
                    i + 1,
                    method.params[i].name,
                    decide_type(native.clone(), phpdoc.clone()).describe(Level::Value),
                    if result.no() { "compatible" } else { "contravariant" },
                    parent_param.name,
                    original_parent.describe(Level::Value),
                ),
                None,
                true,
            ));
        }
    }
    out
}

fn self_to(t: &Type, trait_: &ClassLikeMetadata, owner: &ClassLikeMetadata) -> Type {
    let name = declared::original_name(trait_);
    let to = declared::original_name(owner);
    match t {
        Type::This(n) if n.eq_ignore_ascii_case(&name) => Type::This(to),
        Type::Static(n, args) if n.eq_ignore_ascii_case(&name) => Type::Static(to, args.clone()),
        Type::Object(n, args, exact) if n.eq_ignore_ascii_case(&name) => {
            Type::Object(to, args.clone(), *exact)
        }
        _ => t.traverse(&|t| self_to(t, trait_, owner)),
    }
}

fn transform_static(t: &Type, k: &ClassLikeMetadata) -> Type {
    let name = declared::original_name(k);
    // GenericStaticType::changeBaseClass(): a class without templates drops the parent's type arguments
    let generic = !k.template_types.is_empty();
    match t {
        Type::Static(_, args) if k.flags.is_final() => {
            Type::Object(name, if generic { args.clone() } else { Vec::new() }, false)
        }
        Type::Static(_, args) => Type::Static(
            name,
            if generic {
                args.iter().map(|a| transform_static(a, k)).collect()
            } else {
                Vec::new()
            },
        ),
        Type::This(_) if k.flags.is_final() => Type::Object(name, Vec::new(), false),
        Type::This(_) => Type::This(name),
        _ => t.traverse(&|t| transform_static(t, k)),
    }
}

fn purity_message(
    c: &Checker,
    found: Found,
    lower: &str,
    class: &str,
    name: &str,
    parent: &str,
) -> Option<Message> {
    let (pure, unless_callable, unless_passed) = match found {
        Found::User { declaring, .. } => declared::method_purity(c, declaring, lower.as_bytes()),
        Found::Builtin { declaring, .. } => {
            let pure = symbols::class(&declaring.name)
                .and_then(|class| class.methods.get(lower))
                .and_then(|method| match method.side_effects.as_str() {
                    "No" => Some(true),
                    "Yes" => Some(false),
                    _ => None,
                });
            (pure, false, false)
        }
    };
    let (id, message) = if pure == Some(true) {
        (
            "method.impure",
            format!("Impure method {class}::{name}() overrides pure method {parent}."),
        )
    } else if unless_callable {
        (
            "method.impureOverridePureUnlessCallable",
            format!(
                "Impure method {class}::{name}() overrides method {parent} marked @pure-unless-callable-is-impure."
            ),
        )
    } else if unless_passed {
        (
            "method.impureOverridePureUnlessParameterPassed",
            format!(
                "Impure method {class}::{name}() overrides method {parent} marked @pure-unless-parameter-passed."
            ),
        )
    } else {
        return None;
    };
    Some((id, message, None, true))
}

fn consistent_constructor<'a>(
    c: &Checker<'a, '_>,
    m: &Method,
    name: &str,
    k: &'a ClassLikeMetadata,
    collected: &mut Vec<String>,
) -> Vec<Message> {
    if !name.eq_ignore_ascii_case("__construct") {
        return Vec::new();
    }
    let mut current = c.parent_class(Class::User(k));
    let mut depth = 0;
    let constructor = loop {
        let Some(Class::User(p)) = current else {
            return Vec::new();
        };
        depth += 1;
        if depth > ANCESTRY {
            return Vec::new();
        }
        let tags = c.class_tags(p);
        if has_tag(
            &tags,
            &[
                "@consistent-constructor",
                "@phpstan-consistent-constructor",
                "@psalm-consistent-constructor",
            ],
        ) && let Some(f) = c.native_method(Class::User(p), "__construct")
        {
            break (c.facts(f, k), c.declaring_display(k, f));
        }
        current = c.parent_class(Class::User(p));
    };
    let (facts, declaring) = constructor;
    let method = analysed(c, m, name, k);
    let class = c.display(k);
    let mut out = compare_parameters(&facts, &declaring, &method, &class, true, collected);
    out.extend(compare_visibility(&facts, &declaring, &method, &class));
    out
}

pub(super) fn inherited_case(c: &mut Checker, m: &Method, name: &str) {
    if !c
        .strict
        .contains(crate::StrictRules::MATCHING_INHERITED_METHOD_NAMES)
    {
        return;
    }
    let k = c
        .class_scope()
        .expect("a method is walked inside its class-like");
    let class = Class::User(k);
    let lower = name.to_ascii_lowercase();
    let mut ancestors: Vec<(Class, &str)> = c
        .parent_class(class)
        .map(|p| (p, "parent"))
        .into_iter()
        .collect();
    let mut seen = Vec::new();
    for i in c.all_interfaces(class) {
        let display = class_display(c, i);
        if !seen.contains(&display) {
            seen.push(display);
            ancestors.push((i, "interface"));
        }
    }
    let messages = declared::with_classes(c, || {
        let mut messages = Vec::new();
        for (ancestor, kind) in ancestors {
            let Some(found) = c.native_method(ancestor, &lower) else {
                continue;
            };
            let found_name = c.facts(found, k).name;
            if found_name != name {
                messages.push(format!(
                    "Method {}::{name}() does not match {kind} method name: {}::{found_name}().",
                    c.display(k),
                    c.ancestor_display(k, &class_display(c, ancestor))
                ));
            }
        }
        messages
    });
    for message in messages {
        c.report(m, "method.nameCase", message, None);
    }
}

fn class_display(c: &Checker, class: Class) -> String {
    match class {
        Class::User(p) => c.display(p),
        Class::Builtin(b) => b.name.clone(),
    }
}

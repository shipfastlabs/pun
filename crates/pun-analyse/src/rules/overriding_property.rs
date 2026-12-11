use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_codex::metadata::property::PropertyMetadata;
use mago_codex::symbol::SymbolKind;
use mago_codex::visibility::Visibility;
use mago_span::{HasSpan, Position, Span};
use pun_phpstan::types::{Level, Type, decide_type, is_super_type_of, mixed, recommended_level};

use super::Checker;
use super::declarations::has_tag;
use super::declared;
use super::overriding::{ANCESTRY, Class};
use super::properties::{PropertyNode, is_virtual};

struct Prototype {
    class: String,
    is_public: bool,
    is_private: bool,
    is_static: bool,
    readonly: bool,
    is_abstract: bool,
    final_by_keyword: bool,
    is_final: bool,
    is_virtual: bool,
    hooks: (bool, bool),
    readable: bool,
    writable: bool,
    native: Option<Type>,
    /// A promoted property's PHPDoc type: the `@var` above its parameter, else its constructor's `@param`.
    promoted_doc: Option<Type>,
}

fn accessible(is_static: bool, is_virtual: bool, hook: bool) -> bool {
    is_static || !is_virtual || hook
}

pub(super) fn declaration_readonly(c: &Checker, at: Span) -> bool {
    c.file_facts(at.file_id)
        .is_some_and(|facts| facts.declarations.readonly.contains(&at.start.offset))
}

pub(super) fn declaration_interfaces<'a>(
    c: &Checker<'a, '_>,
    k: &ClassLikeMetadata,
) -> Vec<&'a ClassLikeMetadata> {
    let Some(facts) = c.file_facts(k.span.file_id) else {
        return Vec::new();
    };
    let parents = facts
        .declarations
        .parents
        .get(&k.span.start.offset)
        .filter(|(interface, _)| *interface);
    parents
        .into_iter()
        .flat_map(|(_, names)| names)
        .filter_map(|name| {
            c.codebase
                .get_class_like(name)
                .filter(|i| i.kind == SymbolKind::Interface)
        })
        .collect()
}

impl<'a> Checker<'a, '_> {
    pub(super) fn declaration(&self, p: &PropertyMetadata) -> Option<(Span, Span)> {
        let name = p.name_span?;
        if let Some(span) = p.span {
            return Some((span, name));
        }
        let start = *self
            .file_facts(name.file_id)?
            .declarations
            .starts
            .get(&name.start.offset)?;
        Some((
            Span::new(name.file_id, Position::new(start), name.end),
            name,
        ))
    }

    pub(super) fn declared_property(
        &self,
        class: &'a ClassLikeMetadata,
        name: &[u8],
    ) -> Option<(
        &'a ClassLikeMetadata,
        &'a ClassLikeMetadata,
        &'a PropertyMetadata,
    )> {
        let origin = self
            .codebase
            .get_declaring_property_class(class.name.as_bytes(), name)?;
        let origin = self.codebase.get_class_like(origin.as_bytes())?;
        let property = origin.properties.get(&mago_word::word(name))?;
        let declaring = if origin.kind == SymbolKind::Trait {
            let appearing = class.appearing_property_ids.get(&mago_word::word(name))?;
            self.codebase.get_class_like(appearing.as_bytes())?
        } else {
            origin
        };
        Some((declaring, origin, property))
    }

    pub(super) fn property_hooks(
        &self,
        class: &ClassLikeMetadata,
        own: (bool, bool),
        name: &[u8],
    ) -> (bool, bool) {
        self.property_hooks_at(class, own, name, 0)
    }

    fn property_hooks_at(
        &self,
        class: &ClassLikeMetadata,
        own: (bool, bool),
        name: &[u8],
        depth: usize,
    ) -> (bool, bool) {
        if (own.0 && own.1) || depth > ANCESTRY {
            return own;
        }
        let parent = class
            .direct_parent_class
            .and_then(|p| self.codebase.get_class_like(p.as_bytes()))
            .and_then(|p| self.declared_property(p, name));
        match parent {
            Some((d, _, p)) => {
                let inherited = self.property_hooks_at(d, hook_names(p), name, depth + 1);
                (own.0 || inherited.0, own.1 || inherited.1)
            }
            None => own,
        }
    }

    pub(super) fn native_readable(
        &self,
        class: &'a ClassLikeMetadata,
        name: &[u8],
    ) -> Option<(String, bool)> {
        let (declaring, _, p) = self.declared_property(class, name)?;
        if p.read_visibility == Visibility::Private && declaring.name != class.name {
            return None;
        }
        let virtual_ = self.property_virtual(declaring, p, name);
        let hooks = self.property_hooks(declaring, hook_names(p), name);
        Some((
            self.display(declaring),
            accessible(p.flags.is_static(), virtual_, hooks.0),
        ))
    }

    pub(super) fn property_virtual(
        &self,
        class: &ClassLikeMetadata,
        p: &PropertyMetadata,
        name: &[u8],
    ) -> bool {
        self.property_virtual_at(class, p, name, 0)
    }

    fn property_virtual_at(
        &self,
        class: &ClassLikeMetadata,
        p: &PropertyMetadata,
        name: &[u8],
        depth: usize,
    ) -> bool {
        p.flags.is_virtual_property()
            && (depth > ANCESTRY
                || class
                    .direct_parent_class
                    .and_then(|parent| self.codebase.get_class_like(parent.as_bytes()))
                    .and_then(|parent| self.declared_property(parent, name))
                    .is_none_or(|(d, _, p)| self.property_virtual_at(d, p, name, depth + 1)))
    }

    fn native_property(
        &self,
        class: Class<'a>,
        name: &str,
        k: &ClassLikeMetadata,
    ) -> Option<Prototype> {
        match class {
            Class::Builtin(mut b) => loop {
                if let Some(p) = b.properties.get(name) {
                    return Some(Prototype {
                        class: self.ancestor_display(k, &b.name),
                        is_public: p.is_public,
                        is_private: false,
                        is_static: p.is_static,
                        readonly: p.readonly,
                        is_abstract: p.is_abstract,
                        final_by_keyword: p.is_final,
                        is_final: p.final_doc,
                        is_virtual: p.virtual_,
                        hooks: p.hooks,
                        readable: p.readable,
                        writable: p.writable,
                        native: p.native.clone(),
                        promoted_doc: None,
                    });
                }
                b = self
                    .natives
                    .classes
                    .get(&b.parent.as_deref()?.to_ascii_lowercase())?;
            },
            Class::User(u) => {
                let dollar = format!("${name}");
                let (declaring, origin, p) = self.declared_property(u, dollar.as_bytes())?;
                let declaration = self.declaration(p);
                let modifier = |m: &[u8]| {
                    declaration
                        .and_then(|(span, at)| self.has_modifier(span, at, m))
                        .unwrap_or(false)
                };
                let class_readonly = declaring
                    .name_span
                    .and_then(|at| self.has_modifier(declaring.span, at, b"readonly"))
                    .unwrap_or(false);
                let private_set = p.write_visibility == Visibility::Private
                    && p.read_visibility != Visibility::Private;
                let final_by_keyword = modifier(b"final") || private_set;
                let doc_final = declaration
                    .and_then(|(span, _)| declared::doc_at(self, span))
                    .is_some_and(|(_, entry, _)| has_tag(&entry.names, &["@final"]));
                let is_static = p.flags.is_static();
                let is_virtual = self.property_virtual(declaring, p, dollar.as_bytes());
                let hooks = self.property_hooks(declaring, hook_names(p), dollar.as_bytes());
                let native = p.type_declaration_metadata.as_ref().map(|t| {
                    self.localize(
                        &declared::from_tunion(self, &t.type_union, origin),
                        origin,
                        declaring,
                    )
                });
                let promoted_doc = (p.flags.is_promoted_property())
                    .then(|| {
                        declared::own_property_doc(self, declaring, p, name.as_bytes()).or_else(
                            || {
                                let constructor = self
                                    .codebase
                                    .get_method(declaring.name.as_bytes(), b"__construct")?;
                                let (mut params, _) = declared::reflected_phpdoc_signature(
                                    self,
                                    constructor,
                                    declaring,
                                    "__construct",
                                );
                                params.remove(name)
                            },
                        )
                    })
                    .flatten();
                // A trait's property is declared by the class that uses it.
                let shown = if declaring.kind == SymbolKind::Trait {
                    crate::codebase::trait_property_class(
                        self.codebase,
                        u,
                        declaring,
                        dollar.as_bytes(),
                        p.read_visibility == Visibility::Private,
                    )
                    .0
                } else {
                    declaring
                };
                Some(Prototype {
                    class: self.ancestor_display(k, &self.display(shown)),
                    is_public: p.read_visibility == Visibility::Public,
                    is_private: p.read_visibility == Visibility::Private,
                    is_static,
                    readonly: modifier(b"readonly") || class_readonly,
                    is_abstract: modifier(b"abstract") || declaring.kind == SymbolKind::Interface,
                    final_by_keyword,
                    is_final: final_by_keyword || doc_final,
                    is_virtual,
                    hooks,
                    readable: accessible(is_static, is_virtual, hooks.0),
                    writable: accessible(is_static, is_virtual, hooks.1),
                    native,
                    promoted_doc,
                })
            }
        }
    }

    fn property_prototype(&self, k: &'a ClassLikeMetadata, name: &str) -> Option<Prototype> {
        if let Some(parent) = self.parent_class(Class::User(k))
            && let Some(p) = self.native_property(parent, name, k)
            && !p.is_private
        {
            return Some(p);
        }
        self.all_interfaces(Class::User(k))
            .into_iter()
            .find_map(|i| self.native_property(i, name, k))
    }
}

pub(super) fn hook_names(p: &PropertyMetadata) -> (bool, bool) {
    let has = |h: &[u8]| p.hooks.contains_key(&mago_word::word(h));
    (has(b"get"), has(b"set"))
}

const STUB_TIP: &str = "You can fix 3rd party PHPDoc types with stub files:\n   https://phpstan.org/user-guide/stub-files";

pub(super) fn check(c: &mut Checker, node: &PropertyNode, is_readonly: bool) {
    let k = c
        .class_scope()
        .expect("a property is walked inside its class");
    let mut errors = declared::with_classes(c, || errors(c, node, is_readonly, k));
    let type_errors = errors.iter().any(|(id, ..)| {
        matches!(
            *id,
            "property.missingNativeType" | "property.nativeType" | "property.extraNativeType"
        )
    });
    let phpdoc = (c.level >= 3 && !type_errors)
        .then(|| declared::with_classes(c, || phpdoc_error(c, node, k)))
        .flatten();
    let tip = phpdoc.as_ref().map(|_| STUB_TIP);
    errors.extend(phpdoc.map(|message| ("property.phpDocType", message, true)));
    for (identifier, message, ignorable) in errors {
        let count = c.errors.len();
        let tip = (identifier == "property.phpDocType")
            .then_some(tip)
            .flatten();
        if ignorable {
            c.report(node.at, identifier, message, tip);
        } else {
            c.report_non_ignorable(node.at, identifier, message, tip);
        }
        if identifier == "property.override" {
            c.fixable_since(count);
        }
    }
}

/// The PHPDoc half of OverridingPropertyRule (checkPhpDocMethodSignatures, level 3): the readable types of the
/// property and its prototype, with reportMaybesInPropertyPhpDocTypes at its default (off), so only a type that is
/// not covariant (or contravariant, for a write-only hooked prototype) is reported. A promoted property's type is its
/// parameter's in the constructor's signature: the `@var` above the parameter, else the constructor's `@param`, which
/// PhpClassReflectionExtension takes for the property.
fn phpdoc_error(c: &Checker, node: &PropertyNode, k: &ClassLikeMetadata) -> Option<String> {
    // BetterReflection keeps a non-private property a parent already has over the one a trait brings: the class's
    // property is then the parent's, whose PHPDoc type is the prototype's own, so there is nothing to compare
    if let Some(t) = c
        .in_trait()
        .and_then(|t| c.codebase.get_class_like(t.as_bytes()))
        && let Some(p) = t.properties.get(&mago_word::word(node.name))
        && crate::codebase::trait_property_class(
            c.codebase,
            k,
            t,
            node.name,
            p.read_visibility == Visibility::Private,
        )
        .0
        .name
            != k.name
    {
        return None;
    }
    let name = String::from_utf8_lossy(&node.name[1..]).into_owned();
    let prototype = c.property_prototype(k, &name)?;
    let doc = (prototype.promoted_doc.clone())
        .or_else(|| declared::inherited_property_doc(c, k, name.as_bytes(), 0));
    let theirs = match prototype.native {
        Some(native) => decide_type(native, doc),
        None => doc.unwrap_or_else(mixed),
    };
    let ours = match node.promoted {
        Some((m, i)) => {
            let declaring = super::missing_types::declaring(c, m.span())?;
            declared::method(c, m, declaring, k).params.swap_remove(i).1
        }
        None => declared::property(c, node.hint, node.decl?, name.as_bytes(), k),
    };
    // A template the ancestors' `@extends`/`@use` would resolve is left in the type: no verdict.
    if theirs == ours || declared::has_template(&theirs) {
        return None;
    }
    let level = recommended_level(&theirs, Some(&ours));
    let (variance, ok) = if c.php_version >= 80400
        && (prototype.is_virtual || prototype.is_abstract)
        && !prototype.readable
    {
        ("contravariant", is_super_type_of(&ours, &theirs).yes())
    } else {
        ("covariant", is_super_type_of(&theirs, &ours).yes())
    };
    (!ok).then(|| {
        format!(
            "PHPDoc type {} of property {}::${name} is not {variance} with PHPDoc type {} of overridden property {}::${name}.",
            ours.describe(level),
            c.display(k),
            theirs.describe(level),
            prototype.class
        )
    })
}

fn errors<'a>(
    c: &Checker<'a, '_>,
    node: &PropertyNode,
    is_readonly: bool,
    k: &'a ClassLikeMetadata,
) -> Vec<(&'static str, String, bool)> {
    let name = String::from_utf8_lossy(&node.name[1..]).into_owned();
    let class = c.display(k);
    let Some(prototype) = c.property_prototype(k, &name) else {
        let override_attribute = node
            .attributes
            .iter()
            .flat_map(|l| l.attributes.iter())
            .any(|a| c.resolved(&a.name).eq_ignore_ascii_case("override"));
        if override_attribute {
            return vec![(
                "property.override",
                format!(
                    "Property {class}::${name} has #[\\Override] attribute but does not override any property."
                ),
                false,
            )];
        }
        return vec![];
    };
    let proto = &prototype.class;
    let mut errors = Vec::new();
    let mut error = |identifier, message| errors.push((identifier, message, false));
    let is_static = node.is_static();
    if prototype.is_static {
        if !is_static {
            error(
                "property.nonStatic",
                format!(
                    "Non-static property {class}::${name} overrides static property {proto}::${name}."
                ),
            );
        }
    } else if is_static {
        error(
            "property.static",
            format!(
                "Static property {class}::${name} overrides non-static property {proto}::${name}."
            ),
        );
    }
    let hooks_supported = c.php_version >= 80400;
    if prototype.readonly {
        if !is_readonly {
            error(
                "property.readWrite",
                format!(
                    "Readwrite property {class}::${name} overrides readonly property {proto}::${name}."
                ),
            );
        }
    } else if is_readonly && (!hooks_supported || prototype.writable) {
        error(
            "property.readOnly",
            format!(
                "Readonly property {class}::${name} overrides readwrite property {proto}::${name}."
            ),
        );
    }
    if hooks_supported {
        let own = (
            node.hooks.iter().any(|h| h.name.value == b"get"),
            node.hooks.iter().any(|h| h.name.value == b"set"),
        );
        let hooks = c.property_hooks(k, own, node.name);
        let is_virtual = is_virtual(c, node);
        if prototype.readable && !accessible(is_static, is_virtual, hooks.0) {
            error(
                "property.notReadable",
                format!(
                    "Property {class}::${name} overriding readable property {proto}::${name} also has to be readable."
                ),
            );
        }
        if prototype.writable && !accessible(is_static, is_virtual, hooks.1) {
            error(
                "property.notWritable",
                format!(
                    "Property {class}::${name} overriding writable property {proto}::${name} also has to be writable."
                ),
            );
        }
        if node.has(|m| m.is_abstract()) && !prototype.is_abstract {
            for (hook, own, theirs) in [
                ("get", hooks.0, prototype.hooks.0),
                ("set", hooks.1, prototype.hooks.1),
            ] {
                if own && theirs {
                    error(
                        "property.abstractOverridingNonAbstractHook",
                        format!(
                            "Cannot make non-abstract method {proto}::${name}::{hook}() abstract in class {class}."
                        ),
                    );
                }
            }
        }
    }
    if prototype.is_public {
        if !node.is_public() {
            let visibility = if node.has(|m| m.is_private()) {
                "Private"
            } else {
                "Protected"
            };
            error(
                "property.visibility",
                format!(
                    "{visibility} property {class}::${name} overriding public property {proto}::${name} should also be public."
                ),
            );
        }
    } else if node.has(|m| m.is_private()) {
        error(
            "property.visibility",
            format!(
                "Private property {class}::${name} overriding protected property {proto}::${name} should be protected or public."
            ),
        );
    }
    if prototype.final_by_keyword {
        error(
            "property.parentPropertyFinal",
            format!("Property {class}::${name} overrides final property {proto}::${name}."),
        );
    } else if prototype.is_final {
        errors.push((
            "property.parentPropertyFinalByPhpDoc",
            format!("Property {class}::${name} overrides @final property {proto}::${name}."),
            true,
        ));
    }
    let native = node.hint.map(|h| declared::native(c, h, Some(k)));
    let describe = |t: &Type| t.describe(Level::TypeOnly);
    match (&prototype.native, native) {
        (Some(theirs), None) => errors.push((
            "property.missingNativeType",
            format!(
                "Property {class}::${name} overriding property {proto}::${name} ({0}) should also have native type {0}.",
                describe(theirs)
            ),
            false,
        )),
        (Some(theirs), Some(ours))
            if !(is_super_type_of(theirs, &ours).yes() && is_super_type_of(&ours, theirs).yes()) =>
        {
            let (variance, ok) = if hooks_supported
                && (prototype.is_virtual || prototype.is_abstract)
                && (!prototype.readable || !prototype.writable)
            {
                if !prototype.readable {
                    ("contravariant", is_super_type_of(&ours, theirs).yes())
                } else {
                    ("covariant", is_super_type_of(theirs, &ours).yes())
                }
            } else {
                ("the same as", false)
            };
            if !ok {
                let variance = if variance == "the same as" { variance.to_string() } else { format!("{variance} with") };
                errors.push((
                    "property.nativeType",
                    format!(
                        "Type {} of property {class}::${name} is not {variance} type {} of overridden property {proto}::${name}.",
                        describe(&ours),
                        describe(theirs)
                    ),
                    false,
                ));
            }
        }
        (None, Some(ours)) => errors.push((
            "property.extraNativeType",
            format!(
                "Property {class}::${name} ({}) overriding property {proto}::${name} should not have a native type.",
                describe(&ours)
            ),
            false,
        )),
        _ => {}
    }
    errors
}

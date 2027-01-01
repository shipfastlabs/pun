use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_span::{HasSpan, Span};
use mago_syntax::cst::*;
use mago_word::word;
use pun_phpstan::types::{Level, Tri, Type};

use super::super::reflection::Lookup;
use super::super::{Checker, calls, declared, property_access};
use super::flow::is_this;

pub(super) const IDENTIFIERS: &[&str] = &[
    "property.nonObject",
    "property.protected",
    "staticProperty.nonObject",
    "staticProperty.protected",
];

fn class_of(t: &Type) -> Option<&str> {
    match t {
        Type::Object(n, _, _) | Type::Static(n, _) | Type::This(n) | Type::EnumCase(n, _) => {
            Some(n)
        }
        Type::Closure(_) => Some("Closure"),
        _ => None,
    }
}

impl<'a> Checker<'a, '_> {
    fn lineage(
        &self,
        k: &'a ClassLikeMetadata,
    ) -> impl Iterator<Item = &'a ClassLikeMetadata> + '_ {
        std::iter::once(&k.name)
            .chain(k.all_parent_classes.iter())
            .chain(k.all_parent_interfaces.iter())
            .chain(k.used_traits.iter())
            .filter_map(|n| self.codebase.get_class_like(n.as_bytes()))
    }

    /// The `@mixin` types a property lookup reads. A mixin with the class's own span is Pun's forward of a Laravel
    /// contract (larastan/app.rs `contract_mixins()`), which Larastan's ContractsMethodsExtension and
    /// AuthsMethodsExtension give methods only.
    pub(super) fn mixins(&self, k: &'a ClassLikeMetadata) -> Vec<Type> {
        self.lineage(k)
            .flat_map(|a| a.mixins.iter().filter(move |m| m.span != a.span))
            .map(|m| self.to_phpstan(&m.type_union))
            .collect()
    }

    pub(super) fn required(&self, k: &'a ClassLikeMetadata) -> Vec<&'a ClassLikeMetadata> {
        self.lineage(k)
            .flat_map(|a| a.require_extends.iter().chain(a.require_implements.iter()))
            .filter_map(|n| self.codebase.get_class_like(n.as_bytes()))
            .collect()
    }

    fn class_has_property(&self, n: &str, property: &[u8], is_static: bool) -> Tri {
        let Lookup::Found(k) = self.class_like(n) else {
            return Tri::Yes;
        };
        let has = if is_static {
            property_access::native_property(self, k, property) == Some(true)
        } else {
            property_access::has_instance_property(self, k, property)
        };
        let xml = std::iter::once(&k.name)
            .chain(k.all_parent_classes.iter())
            .any(|n| n.as_bytes().eq_ignore_ascii_case(b"SimpleXMLElement"));
        let dynamic = !is_static && property_access::allows_dynamic_properties(self, k);
        // A mixin of classes (`@mixin Model&Authenticatable` too) answers through hasInstanceProperty(); any other
        // mixin (`@mixin T`) is not resolved, so it has every property. ClassReflection::hasInstanceProperty() asks
        // the mixins only when the class allows dynamic properties.
        let resolved = |t: &Type| match t {
            Type::Object(..) => true,
            Type::Intersection(ts) => ts.iter().all(|t| matches!(t, Type::Object(..))),
            _ => false,
        };
        let extended = || {
            dynamic
                && (self.mixins(k).iter())
                    .any(|t| !resolved(t) || self.mixin_has_property(t, property))
                || xml
                || self
                    .required(k)
                    .iter()
                    .any(|r| property_access::has_instance_property(self, r, property))
                || (self.class_reflection_extensions()).any(|e| e.has_property(self, k, property))
        };
        if has || !is_static && extended() {
            return Tri::Yes;
        }
        let is_final =
            k.flags.is_final() || k.original_name.as_bytes().starts_with(b"{anonymous-class:");
        if dynamic || !is_final {
            Tri::Maybe
        } else {
            Tri::No
        }
    }

    fn mixin_has_property(&self, t: &Type, property: &[u8]) -> bool {
        thread_local! {
            static IN_PROCESS: std::cell::RefCell<std::collections::HashSet<(String, Vec<u8>)>> = Default::default();
        }
        let key = (
            declared::with_classes(self, || t.describe(Level::TypeOnly)),
            property.to_vec(),
        );
        if !IN_PROCESS.with_borrow_mut(|p| p.insert(key.clone())) {
            return false;
        }
        let has = self.has_property(t, property, false).yes();
        IN_PROCESS.with_borrow_mut(|p| p.remove(&key));
        has
    }

    pub(in super::super) fn has_property(&self, t: &Type, property: &[u8], is_static: bool) -> Tri {
        t.query_members(&|t| match t {
            Type::ObjectShape(props) => match props.iter().find(|(n, ..)| !is_static && n.as_bytes() == &property[1..]) {
                Some((_, _, optional)) => if *optional { Tri::Maybe } else { Tri::Yes },
                None => Tri::No,
            },
            Type::ObjectWithoutClass | Type::Iterable(..) | Type::Callable(_) => Tri::Maybe,
            Type::Object(n, args, _)
                if !is_static
                    && self.larastan.is_some()
                    && n.eq_ignore_ascii_case("Illuminate\\Support\\HigherOrderCollectionProxy")
                    && matches!(args.as_slice(), [proxied, value, _] if proxied.constant_strings().len() == 1
                        && self.can_call_methods(value).yes()
                        && self.has_property(value, property, false).yes()) =>
            {
                Tri::Yes
            }
            t => class_of(t).map_or(Tri::No, |n| self.class_has_property(n, property, is_static)),
        })
    }

    /// The instance property `name` of `t` as PHPStan's reflection answers it for `ObjectShapeType`.
    pub(in super::super) fn object_property(
        &self,
        t: &Type,
        name: &str,
    ) -> pun_phpstan::types::ObjectProperty {
        let property = format!("${name}");
        // ObjectType::hasInstanceProperty() is maybe without a class reflection.
        if class_of(t).is_some_and(|n| self.class_like(n).found().is_none()) {
            return pun_phpstan::types::ObjectProperty {
                has: Tri::Maybe,
                has_static: false,
                found: None,
            };
        }
        let has = self.has_property(t, property.as_bytes(), false);
        pun_phpstan::types::ObjectProperty {
            has,
            has_static: self.has_property(t, property.as_bytes(), true).yes(),
            found: if has.no() {
                None
            } else {
                self.found_property(t, property.as_bytes())
            },
        }
    }

    /// `getInstanceProperty()` out of any class: a declared property the scope can read, then a `@property` tag of a
    /// class that allows dynamic properties, then Larastan's model property, then the declared property it can't.
    fn found_property(
        &self,
        t: &Type,
        property: &[u8],
    ) -> Option<pun_phpstan::types::FoundProperty> {
        let k = self.class_like(class_of(t)?).found()?;
        let native = self
            .codebase
            .get_declaring_property_class(k.name.as_bytes(), property)
            .and_then(|d| self.codebase.get_class_like(d.as_bytes()))
            .and_then(|d| Some((d, d.properties.get(&word(property))?)))
            .map(|(d, p)| pun_phpstan::types::FoundProperty {
                is_public: p.read_visibility.is_public(),
                is_static: p.flags.is_static(),
                is_readable: !p.flags.is_virtual_property() || p.hooks.contains_key(&word("get")),
                readable_type: declared::property_of(self, d, p, &property[1..]),
            });
        if native.as_ref().is_some_and(|n| n.is_public && !n.is_static) {
            return native;
        }
        self.magic_property(k, property).or(native)
    }

    /// The `@property` tag or Larastan model property `getInstanceProperty()` finds after the declared one.
    fn magic_property(
        &self,
        k: &ClassLikeMetadata,
        property: &[u8],
    ) -> Option<pun_phpstan::types::FoundProperty> {
        if property_access::allows_dynamic_properties(self, k)
            && let Some(p) = k
                .magic_property_ids
                .get(&word(property))
                .and_then(|d| self.codebase.get_magic_property(d.as_bytes(), property))
        {
            return Some(pun_phpstan::types::FoundProperty {
                is_public: true,
                is_static: false,
                is_readable: !p.flags.is_writeonly(),
                readable_type: p
                    .type_metadata
                    .as_ref()
                    .map_or_else(pun_phpstan::types::mixed, |t| {
                        self.to_phpstan(&t.type_union)
                    }),
            });
        }
        // ModelAccessorExtension and ModelPropertyExtension answer only for a model
        let larastan = self
            .larastan
            .filter(|_| super::super::larastan::is_model(self, k))?;
        let class = k.original_name.as_str_lossy().into_owned();
        let name = String::from_utf8_lossy(&property[1..]).into_owned();
        let ty = crate::laravel::accessor_type(self.codebase, &class, &name).or_else(|| {
            (larastan.models)
                .get(&class.to_ascii_lowercase())?
                .get(&name)
                .cloned()
        })?;
        Some(pun_phpstan::types::FoundProperty {
            is_public: true,
            is_static: false,
            is_readable: true,
            readable_type: self.to_phpstan(&ty),
        })
    }

    fn property_of(
        &self,
        t: &Type,
        property: &[u8],
    ) -> Option<(&'a ClassLikeMetadata, mago_codex::visibility::Visibility)> {
        match t {
            Type::Union(ts) | Type::Benevolent(ts) | Type::Intersection(ts) => {
                ts.iter().find_map(|t| self.property_of(t, property))
            }
            Type::Template(tt) => self.property_of(&tt.bound, property),
            t => {
                let k = self.class_like(class_of(t)?).found()?;
                let declaring = self
                    .codebase
                    .get_declaring_property_class(k.name.as_bytes(), property)?;
                let d = self.codebase.get_class_like(declaring.as_bytes())?;
                let visibility = d.properties.get(&word(property))?.read_visibility;
                // A trait's members belong to the class that uses it, which PHPStan's visibility check compares.
                let owner = if d.kind.is_trait() {
                    std::iter::successors(Some(k), |a| {
                        a.direct_parent_class
                            .and_then(|p| self.codebase.get_class_like(p.as_bytes()))
                    })
                    .take(super::super::overriding::ANCESTRY)
                    .find(|a| {
                        self.codebase
                            .class_uses_trait(a.name.as_bytes(), d.name.as_bytes())
                    })
                    .unwrap_or(d)
                } else {
                    d
                };
                Some((owner, visibility))
            }
        }
    }
}

pub(in super::super) fn property_fetch(
    c: &mut Checker,
    span: Span,
    object: &Expression,
    selector: &ClassLikeMemberSelector,
    nullsafe: bool,
    // `None` for a fetch being assigned: only its unknown classes are reported
    allowed: Option<bool>,
) {
    if !c.checks_expression(object) || !nullsafe && is_this(object) {
        return;
    }
    for (name, at) in c.property_names(selector) {
        property_fetch_named(c, span, object, selector, &name, at, nullsafe, allowed);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "AccessPropertiesCheck::processSingleProperty()'s inputs"
)]
fn property_fetch_named(
    c: &mut Checker,
    span: Span,
    object: &Expression,
    selector: &ClassLikeMemberSelector,
    name: &[u8],
    name_span: Span,
    nullsafe: bool,
    allowed: Option<bool>,
) {
    let name = String::from_utf8_lossy(name).into_owned();
    let property = format!("${name}");
    let property = property.as_bytes();
    // as for a method call: a `?->` earlier in the chain removes only the null it may short-circuit to
    let short_circuit = c.type_of(object).is_some_and(|t| t.has_nullsafe_null());
    let ty = c.phpstan_type(object).map(|t| {
        if nullsafe {
            super::receivers::non_null(t)
        } else if short_circuit && super::super::assign::contains_nullsafe(object) {
            t.remove_null()
        } else {
            t
        }
    });
    let mut unknown = Vec::new();
    let found = {
        let c = &*c;
        ty.and_then(|ty| {
            c.find_in(
                c.levels(),
                ty,
                &|t| {
                    c.can_access_properties(t).yes()
                        && (c.has_property(t, property, false).yes()
                            || c.has_property(t, property, true).yes())
                },
                Some(&mut unknown),
            )
        })
    };
    for class in unknown {
        c.report(
            object.unparenthesized(),
            "class.notFound",
            format!("Access to property ${name} on an unknown class {class}."),
            Some(super::super::DISCOVERING_SYMBOLS_TIP),
        );
    }
    let (Some(t), Some(allowed)) = (found, allowed) else {
        return;
    };
    let describe = |c: &Checker, t: &Type| {
        let t = match t {
            Type::Static(n, args) => Type::Object(n.clone(), args.clone(), false),
            Type::This(n) => Type::Object(n.clone(), vec![], false),
            t => t.clone(),
        };
        declared::with_classes(c, || t.describe(Level::TypeOnly))
    };
    let can = c.can_access_properties(&t);
    if can.no() || can.maybe() && !allowed {
        let message = format!("Cannot access property ${name} on {}.", describe(c, &t));
        c.report(name_span, "property.nonObject", message, None);
        return;
    }
    let has = c.has_property(&t, property, false);
    let has_static = c.has_property(&t, property, true);
    if has.maybe() && !has_static.yes() && allowed {
        return;
    }
    if !has.yes() {
        if c.has_fetch_type(object, selector) {
            return;
        }
        let names = t.object_class_names();
        if let [n] = names.as_slice()
            && let Lookup::Found(k) = c.class_like(n)
        {
            let mut parent = k
                .direct_parent_class
                .and_then(|n| c.codebase.get_class_like(n.as_bytes()));
            while let Some(p) = parent {
                if property_access::has_instance_property(c, p, property) {
                    let refused = p.properties.get(&word(property)).is_some_and(|x| {
                        !calls::can_call(
                            c,
                            c.class_scope(),
                            &String::from_utf8_lossy(p.name.as_bytes()),
                            x.read_visibility,
                        )
                    });
                    if refused {
                        let message = format!(
                            "Access to private property ${name} of parent class {}.",
                            c.display(p)
                        );
                        c.report(name_span, "property.private", message, None);
                    }
                    return;
                }
                parent = p
                    .direct_parent_class
                    .and_then(|n| c.codebase.get_class_like(n.as_bytes()));
            }
        }
        if c.dynamic_name_exists(object, selector, name.as_bytes()) {
            return;
        }
        if has_static.yes() {
            let declaring = names
                .iter()
                .find_map(|n| {
                    c.codebase
                        .get_declaring_property_class(n.as_bytes(), property)
                })
                .and_then(|d| c.codebase.get_class_like(d.as_bytes()))
                .map_or_else(|| describe(c, &t), |d| c.display(d));
            let message = format!("Non-static access to static property {declaring}::${name}.");
            c.report(name_span, "staticProperty.nonStaticAccess", message, None);
            return;
        }
        let message = format!(
            "Access to an undefined property {}::${name}.",
            describe(c, &t)
        );
        c.report(
            span,
            "property.notFound",
            message,
            Some(property_access::TIP),
        );
        return;
    }
    let Some((declaring, visibility)) = c.property_of(&t, property) else {
        return;
    };
    if calls::can_call(
        c,
        c.class_scope(),
        &String::from_utf8_lossy(declaring.name.as_bytes()),
        visibility,
    ) {
        return;
    }
    // ClassReflection::getInstanceProperty() of each member: every member of a union has to read the property, one
    // member of an intersection is enough, natively or through a `@property` tag or an extension
    let scope = c.class_scope().map(|s| s.name.as_bytes());
    let readable = t.query_members(&|m| {
        (class_of(m).and_then(|n| c.class_like(n).found())).map_or(Tri::No, |k| {
            Tri::from(
                crate::laravel::reads_native_property(
                    c.codebase,
                    k.name.as_bytes(),
                    property,
                    scope,
                ) || c.reads_magic_property(k, property),
            )
        })
    });
    if readable.yes() {
        return;
    }
    if allowed && !declaring.flags.is_final() {
        return;
    }
    let v = if visibility.is_private() {
        "private"
    } else {
        "protected"
    };
    let described = declared::with_classes(c, || t.describe(Level::TypeOnly));
    let message = format!("Access to {v} property {described}::${name}.");
    c.report(name_span, &format!("property.{v}"), message, None);
}

pub(super) fn typed_class(class: &Expression, spans: &mut Vec<Span>) {
    let class = super::flow::unparen(class);
    if !matches!(
        class,
        Expression::Identifier(_)
            | Expression::Self_(_)
            | Expression::Static(_)
            | Expression::Parent(_)
    ) {
        spans.push(class.span());
    }
}

pub(in super::super) fn static_property_fetch(
    c: &mut Checker,
    p: &StaticPropertyAccess,
    property: &[u8],
) {
    if !c.checks_expression(p.class) {
        return;
    }
    let name = String::from_utf8_lossy(&property[1..]).into_owned();
    let ty = c.phpstan_type(super::flow::unparen(p.class)).map(|t| {
        if super::super::assign::contains_nullsafe(p.class) {
            t.remove_null()
        } else {
            t
        }
    });
    let found = {
        let c = &*c;
        c.find_type_to_check_of(ty, &|t| {
            c.can_access_properties(t).yes() && c.has_property(t, property, true).yes()
        })
    };
    let Some(mut t) = found else {
        return;
    };
    if t.is_string().yes() {
        return;
    }
    let for_describe = match &t {
        Type::This(n) => Type::Object(n.clone(), vec![], false),
        t => t.clone(),
    };
    let described = declared::with_classes(c, || for_describe.describe(Level::TypeOnly));
    if let Type::Union(ts) = &t {
        t = pun_phpstan::types::union(
            ts.iter()
                .filter(|t| !t.is_string().yes())
                .cloned()
                .collect(),
        );
    }
    let at = p.property.span();
    let can = c.can_access_properties(&t);
    if !can.yes() {
        let message = format!("Cannot access static property ${name} on {described}.");
        c.report(at, "staticProperty.nonObject", message, None);
        return;
    }
    let has = c.has_property(&t, property, true);
    let names = t.object_class_names();
    let codebase = c.codebase;
    let declaring = names
        .iter()
        .find_map(|n| codebase.get_declaring_property_class(n.as_bytes(), property))
        .and_then(|d| codebase.get_class_like(d.as_bytes()));
    if !has.yes() {
        if let [n] = names.as_slice()
            && let Lookup::Found(k) = c.class_like(n)
        {
            let mut parent = k
                .direct_parent_class
                .and_then(|n| c.codebase.get_class_like(n.as_bytes()));
            while let Some(p) = parent {
                if property_access::native_property(c, p, property) == Some(true) {
                    let refused = p.properties.get(&word(property)).is_some_and(|x| {
                        !calls::can_call(
                            c,
                            c.class_scope(),
                            &String::from_utf8_lossy(p.name.as_bytes()),
                            x.read_visibility,
                        )
                    });
                    if refused {
                        let message = format!(
                            "Access to private static property ${name} of parent class {}.",
                            c.display(p)
                        );
                        c.report(at, "staticProperty.private", message, None);
                    }
                    return;
                }
                parent = p
                    .direct_parent_class
                    .and_then(|n| c.codebase.get_class_like(n.as_bytes()));
            }
        }
        if c.has_property(&t, property, false).yes() {
            let declaring = declaring.map_or_else(|| described.clone(), |d| c.display(d));
            let message = format!("Static access to instance property {declaring}::${name}.");
            c.report(at, "property.staticAccess", message, None);
            return;
        }
        let message = format!("Access to an undefined static property {described}::${name}.");
        c.report(at, "staticProperty.notFound", message, None);
        return;
    }
    let found =
        declaring.and_then(|d| Some((d, d.properties.get(&word(property))?.read_visibility)));
    let Some((d, visibility)) = found else { return };
    if calls::can_call(
        c,
        c.class_scope(),
        &String::from_utf8_lossy(d.name.as_bytes()),
        visibility,
    ) {
        return;
    }
    let v = if visibility.is_private() {
        "private"
    } else {
        "protected"
    };
    let message = format!("Access to {v} property ${name} of class {}.", c.display(d));
    c.report(at, &format!("staticProperty.{v}"), message, None);
}

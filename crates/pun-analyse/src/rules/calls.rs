use mago_span::HasSpan;
use mago_syntax::cst::*;

use mago_codex::metadata::class_like::ClassLikeMetadata;
use mago_codex::visibility::Visibility;

use super::class_names::{self, Pair};
use super::members;
use super::params;
use super::reflection::Lookup;
use super::{Checker, DISCOVERING_SYMBOLS_TIP};

pub(super) fn function_call<'arena>(c: &mut Checker<'_, 'arena>, call: &FunctionCall<'arena>) {
    if let Expression::Identifier(id) = call.function {
        let first_level = c.is_top_level(call.span());
        named_call(
            c,
            id,
            params::count(&call.argument_list),
            first_level,
            call.span(),
        );
    }
}

/// PHPStan's PipeTransformerVisitor makes `$x |> f(...)`, `$x |> $o->m(...)` and `$x |> C::m(...)` the calls `f($x)`,
/// `$o->m($x)` and `C::m($x)`, which the call rules then check with `$x` as the one argument.
pub(super) fn pipe<'arena>(c: &mut Checker<'_, 'arena>, pipe: &Pipe<'arena>) {
    let Expression::PartialApplication(application) = pipe.callable else {
        return;
    };
    let site = params::Site::piped(pipe);
    match application {
        PartialApplication::Function(f) if super::internal::is_callable(&f.argument_list) => {
            if let Expression::Identifier(id) = f.function {
                let first_level = c.is_top_level(pipe.span());
                named_call(c, id, site.counts(), first_level, pipe.span());
            }
        }
        PartialApplication::Method(m) if super::internal::is_callable(&m.argument_list) => {
            let object = super::types::flow::unparen(m.object);
            if super::types::flow::is_this(object) && c.this_defined() {
                check_this_method(c, object, &m.method, Some(site));
            } else {
                super::types::check_method(c, object, &m.method, Some(site), false);
            }
        }
        PartialApplication::StaticMethod(m) if super::internal::is_callable(&m.argument_list) => {
            if super::method_callable::named_class(m.class) {
                check_static_method(c, m.class, &m.method, Some(site));
            } else {
                super::types::check_static(
                    c,
                    super::types::flow::unparen(m.class),
                    &m.method,
                    Some(site),
                );
            }
        }
        _ => {}
    }
}

fn named_call<'arena>(
    c: &mut Checker<'_, 'arena>,
    id: &Identifier<'arena>,
    counts: params::Counts,
    first_level: bool,
    call_span: mago_span::Span,
) {
    let fallback = match id {
        Identifier::Local(l) if !c.names.is_imported(&l.span) => Some(l.value),
        _ => None,
    };
    let found = std::iter::once(c.names.get(&id.span()))
        .chain(fallback)
        .find_map(|n| c.function(n));
    if let Some((display, variants)) = found {
        let written = c
            .written(id.span())
            .trim_start_matches('\\')
            .to_ascii_lowercase();
        let variants = super::selector::select_from_args(c, &written, &counts, variants);
        let all = variants.all.clone();
        let selected = params::select(c, variants, &counts);
        let acceptor = params::closest_variant(&all, &counts, &selected).unwrap_or(selected);
        params::check(
            c,
            &acceptor,
            &counts,
            id,
            params::Call {
                kind: params::CallKind::Function,
                subject: &format!("Function {display}"),
                scope: Some(call_span),
                void_message: Some(format!("Result of function {display} (void) is used.")),
            },
            first_level,
        );
        return;
    }
    let name = c.written_or_resolved(id);
    if c.in_function_exists(&name) {
        return;
    }
    c.report(
        id,
        "function.notFound",
        format!("Function {name} not found."),
        Some(DISCOVERING_SYMBOLS_TIP),
    );
}

pub(super) fn is_class_exists_family(c: &Checker, call: &FunctionCall) -> bool {
    let Expression::Identifier(id) = call.function else {
        return false;
    };
    let name = c.written_or_resolved(id).to_ascii_lowercase();
    matches!(
        name.as_str(),
        "class_exists" | "interface_exists" | "trait_exists" | "enum_exists"
    )
}

pub(super) fn method_call<'arena>(c: &mut Checker<'_, 'arena>, call: &MethodCall<'arena>) {
    check_this_method(
        c,
        call.object,
        &call.method,
        Some(params::Site::of(call.span(), &call.argument_list)),
    );
}

pub(super) fn check_this_method<'arena>(
    c: &mut Checker<'_, 'arena>,
    object: &Expression<'arena>,
    selector: &ClassLikeMemberSelector<'arena>,
    call: Option<params::Site<'_, 'arena>>,
) {
    let Expression::Variable(Variable::Direct(v)) = object else {
        return;
    };
    let ClassLikeMemberSelector::Identifier(name) = selector else {
        return;
    };
    // a `@var` tag retyped `$this`: the call is checked on its type (types::receivers)
    if v.name != b"$this" || c.this_retyped(object) {
        return;
    }
    let Some(class) = c.class_scope() else {
        // `$this` of a closure bound to a class that doesn't exist (`Closure::bind($f, $o, Foo::class)`,
        // `$f->call(new Foo())`): RuleLevelHelper finds the unknown class
        if call.is_some()
            && c.this_defined()
            && let Some(bound) = c.classes.last().filter(|k| k.bound)
            && let Some(bound) = bound.name.clone()
            && matches!(c.class_like(&bound), Lookup::NotFound)
            && !c.in_class_exists(&bound)
        {
            let method = String::from_utf8_lossy(name.value);
            c.report(
                name,
                "class.notFound",
                format!("Call to method {method}() on an unknown class {bound}."),
                Some(DISCOVERING_SYMBOLS_TIP),
            );
        }
        return;
    };
    if c.this_is_never(class) {
        return;
    }
    let refined = c.guards.iter().any(|guard| {
        let super::scope::Guard::Method(key) = guard else {
            return false;
        };
        key.strip_prefix("$this::").is_some_and(|method| {
            c.has_method_guard(key)
                && members::method(c, class, method.as_bytes()).is_none()
                && members::annotation_method(c, class, method.as_bytes()).is_none()
        })
    });
    if refined && class.flags.is_final() {
        return;
    }
    let method_name = String::from_utf8_lossy(name.value).into_owned();
    let method = if call.is_none() {
        match c.method_of(&String::from_utf8_lossy(class.name.as_bytes()), name.value) {
            Ok(method) => method,
            Err(()) => return,
        }
    } else {
        members::reflected_method(c, class, name.value)
    };
    let Some(method) = method else {
        let key = format!("$this::{method_name}");
        if c.has_method_guard(&key)
            || (c.level == 0 || call.is_some() && c.larastan.is_some())
                && members::method(c, class, b"__call").is_some()
            || class
                .pseudo_methods
                .iter()
                .any(|m| m.as_bytes().eq_ignore_ascii_case(name.value))
            || call.is_some()
                && !matches!(
                    c.method_of(&String::from_utf8_lossy(class.name.as_bytes()), name.value),
                    Ok(None)
                )
            || c.guards.iter().any(|g| {
                matches!(g, super::scope::Guard::ThisInstanceOf(n)
                if !matches!(c.method_of(n, name.value), Ok(None)))
            })
        {
            return;
        }
        let display = c.describe_object(class);
        let display = if refined {
            format!("$this({display})")
        } else {
            display
        };
        c.report(
            name,
            "method.notFound",
            format!("Call to an undefined method {display}::{method_name}()."),
            None,
        );
        return;
    };
    let declaring = method.declaring_display(c);
    let visibility = method.visibility();
    if !can_call(c, Some(class), &method.declaring_name(), visibility) {
        let v = super::restricted(visibility);
        c.report(
            name,
            "method.private",
            format!(
                "Call to {v} method {}() of class {declaring}.",
                method.name()
            ),
            None,
        );
    }
    if let Some(call) = call {
        arguments(c, &call, name, &method);
    } else {
        method_name_case(c, name, &method, &declaring, false);
    }
}

pub(super) fn method_name_case(
    c: &mut Checker,
    name: &LocalIdentifier,
    method: &members::Method,
    declaring: &str,
    static_call: bool,
) {
    let declared = method.name();
    if c.on(crate::rules::Switches::CHECK_FUNCTION_NAME_CASE)
        && declared.as_bytes() != name.value
        && (static_call || declared.as_bytes().eq_ignore_ascii_case(name.value))
    {
        let kind = if static_call && method.is_static() {
            "static method"
        } else {
            "method"
        };
        let identifier = if static_call {
            "staticMethod.nameCase"
        } else {
            "method.nameCase"
        };
        let written = String::from_utf8_lossy(name.value);
        c.report(
            name,
            identifier,
            format!("Call to {kind} {declaring}::{declared}() with incorrect case: {written}"),
            None,
        );
    }
}

fn arguments<'arena>(
    c: &mut Checker<'_, 'arena>,
    call: &params::Site<'_, 'arena>,
    name: &LocalIdentifier<'arena>,
    method: &members::Method,
) {
    let declaring = declaring_display(c, method, true);
    let subject = format!("{declaring}::{}()", method.name());
    let first_level = c.is_top_level(call.span);
    let counts = call.counts();
    let mut variants = method.variants();
    with_scope_arguments(c, method, &mut variants);
    if let Some(scope) = c.class_scope() {
        let this = pun_phpstan::types::Type::This(super::declared::original_name(scope));
        for v in &mut variants.all {
            super::method_reflection::constants_called_on(c, v, &this);
        }
    }
    params::check(
        c,
        &params::select(c, variants, &counts),
        &counts,
        name,
        params::Call {
            kind: params::CallKind::Method,
            subject: &format!("Method {subject}"),
            scope: Some(call.span),
            void_message: Some(format!("Result of method {subject} (void) is used.")),
        },
        first_level,
    );
}

fn scope_arguments(
    c: &Checker,
    method: &members::Method,
) -> Option<(String, Vec<String>, Vec<pun_phpstan::types::Type>)> {
    use pun_phpstan::types::{Template, Type};
    let (Some(scope), members::Method::User { declaring, .. }) = (c.class_scope(), method) else {
        return None;
    };
    let names: Vec<String> = super::declared::class_templates(c, declaring)
        .into_iter()
        .map(|t| t.name)
        .collect();
    if names.is_empty() {
        return None;
    }
    let own: Vec<Type> = super::declared::class_templates(c, scope)
        .into_iter()
        .map(|t| {
            Type::Template(Box::new(Template {
                argument: true,
                ..t
            }))
        })
        .collect();
    let class = super::declared::original_name(declaring);
    let args = if scope
        .name
        .as_bytes()
        .eq_ignore_ascii_case(declaring.name.as_bytes())
    {
        own
    } else {
        let name = super::declared::original_name(scope);
        super::declared::with_classes(c, || {
            pun_phpstan::symbols::lookup(&name)
                .and_then(|k| pun_phpstan::types::ancestor_args(&k, &class, &own))
        })?
    };
    Some((format!("class {class}"), names, args))
}

fn with_scope_arguments(c: &Checker, method: &members::Method, variants: &mut params::Variants) {
    let Some((scope, names, args)) = scope_arguments(c, method) else {
        return;
    };
    super::declared::with_classes(c, || {
        for v in &mut variants.all {
            for i in 0..v.names.len() {
                let Some(declared) = super::types::declared_type(c, v, i) else {
                    continue;
                };
                fn mentions(t: &pun_phpstan::types::Type, scope: &str) -> bool {
                    let found = std::cell::Cell::new(
                        matches!(t, pun_phpstan::types::Type::Template(tt) if tt.scope == scope),
                    );
                    t.traverse(&|i| {
                        found.set(found.get() || mentions(i, scope));
                        i.clone()
                    });
                    found.get()
                }
                if mentions(&declared, &scope) {
                    v.param_types[i] = params::ParamType::Typed(
                        super::types::properties::with_args(&declared, &scope, &names, &args),
                    );
                }
            }
        }
    });
}

fn declaring_display(c: &Checker, method: &members::Method, through_scope: bool) -> String {
    if through_scope && let Some((_, _, args)) = scope_arguments(c, method) {
        let args: Vec<String> = super::declared::with_classes(c, || {
            args.iter()
                .map(|t| t.describe(pun_phpstan::types::Level::TypeOnly))
                .collect()
        });
        return format!("{}<{}>", method.declaring_display(c), args.join(","));
    }
    if let Some(k) = c.class_scope()
        && !k.template_types.is_empty()
        && k.name
            .as_bytes()
            .eq_ignore_ascii_case(method.declaring_name().as_bytes())
    {
        let args: Vec<String> = super::declared::with_classes(c, || {
            super::declared::class_templates(c, k)
                .into_iter()
                .map(|t| {
                    pun_phpstan::types::Type::Template(Box::new(t))
                        .describe(pun_phpstan::types::Level::TypeOnly)
                })
                .collect()
        });
        return format!("{}<{}>", method.declaring_display(c), args.join(","));
    }
    method.declaring_display(c)
}

pub(super) fn static_method_call<'arena>(
    c: &mut Checker<'_, 'arena>,
    call: &StaticMethodCall<'arena>,
) {
    check_static_method(
        c,
        call.class,
        &call.method,
        Some(params::Site::of(call.span(), &call.argument_list)),
    );
}

pub(super) fn check_static_method<'arena>(
    c: &mut Checker<'_, 'arena>,
    class_expr: &Expression<'arena>,
    selector: &ClassLikeMemberSelector<'arena>,
    call: Option<params::Site<'_, 'arena>>,
) {
    match selector {
        ClassLikeMemberSelector::Identifier(name) => {
            check_named_static_method(c, class_expr, name, call, None);
        }
        // CallStaticMethodsRule checks a variable method name against each of its constant strings, as
        // CallMethodsRule does (`check_method()` in `types/receivers.rs`)
        ClassLikeMemberSelector::Variable(_) | ClassLikeMemberSelector::Expression(_) => {
            let Some(call) = call else {
                return;
            };
            let at = super::types::dynamic_names::member(selector).unwrap_or(selector.span());
            let scopes = c
                .named_call_scopes
                .get(&call.span)
                .cloned()
                .unwrap_or_default();
            for scope in &scopes {
                let name = LocalIdentifier {
                    span: at,
                    value: scope.name.as_bytes(),
                };
                check_named_static_method(c, class_expr, &name, Some(call), Some(scope));
            }
        }
        ClassLikeMemberSelector::Missing(_) => {}
    }
}

/// `scope` is the call's scope for this name when the call names its method with a variable.
fn check_named_static_method<'arena>(
    c: &mut Checker<'_, 'arena>,
    class_expr: &Expression<'arena>,
    name: &LocalIdentifier,
    call: Option<params::Site<'_, 'arena>>,
    scope: Option<&super::infer::NamedCallScope>,
) {
    let method_name = String::from_utf8_lossy(name.value).into_owned();
    let scope_class = c.class_scope();
    let is_static_keyword = matches!(class_expr, Expression::Static(_));
    let mut pair = None;
    let class = match (class_expr, scope_class) {
        (Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_), None) => {
            let identifier = super::out_of_class(class_expr);
            let written = c.written(class_expr.span());
            c.report(
                name,
                identifier,
                format!("Calling {written}::{method_name}() outside of class scope."),
                None,
            );
            return;
        }
        (Expression::Self_(_) | Expression::Static(_), Some(k)) => k,
        (Expression::Parent(_), Some(scope)) => {
            let parent = scope
                .direct_parent_class
                .map(|p| c.class_like(&String::from_utf8_lossy(p.as_bytes())));
            match parent {
                Some(Lookup::Found(p)) => p,
                Some(Lookup::Opaque) => return,
                None | Some(Lookup::NotFound) => {
                    let action = format!(
                        "{}::{}() calls parent::{method_name}()",
                        c.display(scope),
                        c.function_name()
                    );
                    c.report_no_parent(name, scope, &action);
                    return;
                }
            }
        }
        (Expression::Identifier(id), _) => {
            let class_name = c.resolved(id);
            match c.class_like(&class_name) {
                Lookup::Found(k) => {
                    pair = Some(Pair::name(class_name, id.span()));
                    k
                }
                Lookup::Opaque => return,
                Lookup::NotFound if c.in_class_exists(&class_name) => return,
                Lookup::NotFound => {
                    c.report(
                        name,
                        "class.notFound",
                        format!("Call to static method {method_name}() on an unknown class {class_name}."),
                        Some(DISCOVERING_SYMBOLS_TIP),
                    );
                    return;
                }
            }
        }
        _ => return,
    };
    let display = c.display(class);
    if let Some(found) = super::larastan::macro_method(c, class, name.value) {
        let in_instance_method = c
            .functions
            .last()
            .is_some_and(|f| f.kind == super::FunctionScopeKind::Method { is_static: false });
        let in_subclass = scope_class.is_some_and(|s| {
            s.name
                .as_bytes()
                .eq_ignore_ascii_case(class.name.as_bytes())
                || c.codebase
                    .is_instance_of(s.name.as_bytes(), class.name.as_bytes())
        });
        if let Some((declaring, declared)) = found.instance
            && (!in_instance_method || !in_subclass)
        {
            c.report(
                name,
                "method.staticCall",
                format!("Static call to instance method {declaring}::{declared}()."),
                None,
            );
        }
        return;
    }
    let method = if call.is_none() {
        match c.method_of(&String::from_utf8_lossy(class.name.as_bytes()), name.value) {
            Ok(method) => method,
            Err(()) => return,
        }
    } else {
        members::reflected_method(c, class, name.value)
    };
    let Some(method) = method else {
        if let Some(call) = call
            && c.larastan.is_some()
            && let Some(mixin) = super::larastan::facade_mixin_method(c, class, name.value, 0)
        {
            let subject = format!("{}::{}()", mixin.declaring_display(c), mixin.name());
            let visibility = mixin.visibility();
            if !can_call(c, scope_class, &mixin.declaring_name(), visibility) {
                report_hidden(c, name, &mixin, "static method");
            }
            let counts = call.counts();
            let first_level = c.is_top_level(call.span);
            params::check_scoped(
                c,
                &params::select(c, mixin.variants(), &counts),
                &counts,
                name,
                params::Call {
                    kind: params::CallKind::StaticMethod,
                    subject: &format!("Static method {subject}"),
                    scope: Some(call.span),
                    void_message: Some(format!(
                        "Result of static method {subject} (void) is used."
                    )),
                },
                first_level,
                scope,
            );
            return;
        }
        let guarded = match class_expr {
            Expression::Static(_) => "static".to_string(),
            Expression::Self_(_) => "self".to_string(),
            _ => String::from_utf8_lossy(class.name.as_bytes()).into_owned(),
        };
        let key = format!("{guarded}::{method_name}").to_ascii_lowercase();
        let known = c.has_method_guard(&key);
        if let Some(call) = call
            && c.larastan.is_some()
            && super::larastan::is_model(c, class)
            && super::types::forwarded_static_call(c, class, name, &call)
        {
            return;
        }
        // From level 1, `__callStatic` makes no static method exist: Larastan finds one only as a registered macro
        // (MacroMethodsClassReflectionExtension, answered above), on a facade's root (FacadesMethodsExtension) or on a
        // model's builder (ModelForwardsCallsExtension, which `method_of` below resolves, #299), so `Str::slugg()` is
        // undefined. Larastan runs the app and sees every macro, so a class with one Pun can't read stays unchecked.
        if !known
            && (c.level == 0
                || call.is_some()
                    && (super::larastan::facade_root_finds(c, class, name.value)
                        || super::larastan::has_unread_macros(c, class)))
            && members::method(c, class, b"__callStatic").is_some()
            || call.is_some()
                && !matches!(
                    c.method_of(&String::from_utf8_lossy(class.name.as_bytes()), name.value),
                    Ok(None)
                )
        {
            return;
        }
        class_names::check_at(
            c,
            pair.as_slice(),
            Some(&class_names::Location::StaticMethodCall(None)),
            true,
        );
        if known {
            return;
        }
        c.report(
            name,
            "staticMethod.notFound",
            format!("Call to an undefined static method {display}::{method_name}()."),
            None,
        );
        return;
    };
    if c.larastan.is_some() && super::larastan::is_hidden_scope(c, class, name.value, scope_class) {
        return;
    }
    let errors_before = c.errors.len();
    let location =
        class_names::Location::StaticMethodCall(Some(super::internal::method_member(c, &method)));
    class_names::check_at(c, pair.as_slice(), Some(&location), true);
    let declaring = method.declaring_display(c);
    let declared = method.name();
    let is_static = method.is_static();
    let mut checked = false;
    if !is_static {
        let in_instance_method = c
            .functions
            .last()
            .is_some_and(|f| f.kind == super::FunctionScopeKind::Method { is_static: false });
        let in_subclass = scope_class.is_some_and(|s| {
            s.name
                .as_bytes()
                .eq_ignore_ascii_case(class.name.as_bytes())
                || c.codebase
                    .is_instance_of(s.name.as_bytes(), class.name.as_bytes())
        });
        if (!in_instance_method || !in_subclass)
            && !(declared.eq_ignore_ascii_case("loadhtml") && declaring == "DOMDocument")
        {
            checked = true;
            c.report(
                name,
                "method.staticCall",
                format!("Static call to instance method {declaring}::{declared}()."),
                None,
            );
        }
    }
    let kind = if is_static { "static method" } else { "method" };
    let visibility = method.visibility();
    if !checked && !can_call(c, scope_class, &method.declaring_name(), visibility) {
        report_hidden(c, name, &method, kind);
    }
    if !checked && method.is_abstract() && !is_static_keyword {
        if call.is_none() {
            c.errors.truncate(errors_before);
        }
        let s = if is_static { " static" } else { "" };
        c.report(
            name,
            if is_static {
                "staticMethod.callToAbstract"
            } else {
                "method.callToAbstract"
            },
            format!("Cannot call abstract{s} method {declaring}::{declared}()."),
            None,
        );
        checked = true;
    }
    let Some(call) = call else {
        if !checked {
            method_name_case(c, name, &method, &declaring, true);
        }
        return;
    };
    let through_scope = matches!(
        class_expr,
        Expression::Self_(_) | Expression::Static(_) | Expression::Parent(_)
    );
    let mut owner = declaring_display(c, &method, through_scope);
    // ClassReflection::getDisplayName() of a generic class named directly: its templates' defaults or bounds
    if let members::Method::User { declaring, .. } = &method
        && matches!(class_expr, Expression::Identifier(_))
        && declaring.name == class.name
        && !declaring.template_types.is_empty()
        && !owner.ends_with('>')
    {
        let args: Vec<String> = super::declared::with_classes(c, || {
            super::declared::class_templates(c, declaring)
                .into_iter()
                .map(|t| {
                    t.default
                        .unwrap_or(t.bound)
                        .describe(pun_phpstan::types::Level::TypeOnly)
                })
                .collect()
        });
        owner = format!("{owner}<{}>", args.join(","));
    }
    let subject = format!("{owner}::{declared}()");
    let display_kind = if is_static { "Static method" } else { "Method" };
    let first_level = c.is_top_level(call.span);
    let counts = call.counts();
    let mut variants = method.variants();
    if through_scope {
        with_scope_arguments(c, &method, &mut variants);
    }
    let receiver =
        pun_phpstan::types::Type::Object(super::declared::original_name(class), vec![], false);
    // a class named inside itself or a subclass stands for the scope's `static` (MutatingScope::resolveTypeByName())
    let on_scope = scope_class
        .filter(|k| {
            (through_scope || matches!(class_expr, Expression::Identifier(_)))
                && (k.name == class.name
                    || c.codebase
                        .is_instance_of(k.name.as_bytes(), class.name.as_bytes()))
        })
        .map(|k| pun_phpstan::types::Type::Static(super::declared::original_name(k), vec![]));
    for v in &mut variants.all {
        let receiver = on_scope.as_ref().unwrap_or(&receiver);
        super::method_reflection::constants_called_on(c, v, receiver);
    }
    if matches!(class_expr, Expression::Identifier(_))
        && let members::Method::User { declaring, .. } = &method
    {
        // a static call on the class that declares the method leaves its class templates at their defaults or bounds
        // (ClassReflection::getActiveTemplateTypeMap())
        let templates = if declaring.name == class.name {
            super::declared::class_templates(c, declaring)
        } else {
            Vec::new()
        };
        let names: Vec<_> = templates.iter().map(|t| t.name.clone()).collect();
        let args: Vec<_> = templates
            .into_iter()
            .map(|t| t.default.unwrap_or(t.bound))
            .collect();
        let scope = format!("class {}", method.declaring_name());
        super::declared::with_classes(c, || {
            for v in &mut variants.all {
                for i in 0..v.names.len() {
                    let Some(declared) = super::types::declared_type(c, v, i) else {
                        continue;
                    };
                    let called = if super::method_reflection::has_deferred_constant(&declared) {
                        declared.clone()
                    } else {
                        super::method_reflection::called_on(&declared, &receiver)
                    };
                    let called = super::types::with_args(&called, &scope, &names, &args);
                    if called != declared {
                        v.param_types[i] = params::ParamType::Typed(called);
                    }
                }
            }
        });
    }
    if let Expression::Identifier(id) = class_expr
        && c.written(id.span())
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("closure")
        && name.value.eq_ignore_ascii_case(b"bind")
        && let Some(list) = call.list()
        && list.arguments.len() > 1
        && let Some(Expression::Variable(Variable::Direct(v))) =
            list.arguments.first().map(|a| a.value())
    {
        let var = String::from_utf8_lossy(&v.name[1..]);
        variants = super::selector::closure_bind(c, &var, call.span.start.offset, 1, variants);
    }
    params::check_scoped(
        c,
        &params::select(c, variants, &counts),
        &counts,
        name,
        params::Call {
            kind: params::CallKind::StaticMethod,
            subject: &format!("{display_kind} {subject}"),
            scope: Some(call.span),
            void_message: (scope.is_none()
                || params::names_all_found(c, call.span, |n| {
                    members::reflected_method(c, class, n).is_some()
                }))
            .then(|| format!("Result of {kind} {subject} (void) is used.")),
        },
        first_level,
        scope,
    );
}

fn report_hidden(c: &mut Checker, name: &LocalIdentifier, method: &members::Method, kind: &str) {
    let visibility = method.visibility();
    let v = super::restricted(visibility);
    let (declared, declaring) = (method.name(), method.declaring_display(c));
    c.report(
        name,
        if visibility.is_private() {
            "staticMethod.private"
        } else {
            "staticMethod.protected"
        },
        format!("Call to {v} {kind} {declared}() of class {declaring}."),
        None,
    );
}

pub(super) fn can_call(
    c: &Checker,
    scope: Option<&ClassLikeMetadata>,
    declaring: &str,
    visibility: Visibility,
) -> bool {
    crate::codebase::is_visible(
        c.codebase,
        scope.map(|s| s.name.as_bytes()),
        declaring.as_bytes(),
        visibility,
    )
}

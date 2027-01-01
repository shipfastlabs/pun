use mago_codex::identifier::function_like::FunctionLikeIdentifier;
use mago_codex::ttype::atomic::{TAtomic, callable::TCallable};
use mago_codex::ttype::union::TUnion;
use mago_span::{HasSpan, Span};
use mago_syntax::cst::*;
use pun_phpstan::symbols::ByRef;
use pun_phpstan::types::{Level, Signature, Type};

use super::super::params::{self, Acceptor, ParamType, Variants};
use super::super::{Checker, calls, declared, members};
use super::flow::unparen;

pub(crate) const IDENTIFIERS: &[&str] = &[
    "callable.nonCallable",
    "callable.inaccessibleMethod",
    "callable.void",
];

pub(super) fn typed(call: &FunctionCall, spans: &mut Vec<Span>) {
    if !matches!(call.function, Expression::Identifier(_)) {
        spans.push(call.function.span());
    }
}

pub(super) fn typed_pipe(p: &Pipe, spans: &mut Vec<Span>) {
    spans.extend([p.callable.span(), p.input.span()]);
}

fn of_signature(c: &Checker, s: &Signature, source: Span) -> Acceptor {
    let by_ref = || {
        s.params
            .iter()
            .map(|p| {
                if p.by_ref {
                    ByRef::CreatesNewVariable
                } else {
                    ByRef::No
                }
            })
            .collect::<Vec<_>>()
    };
    let metadata = c
        .types
        .get(&source)
        .into_iter()
        .flat_map(|t| t.types.iter())
        .filter_map(|a| {
            let signature = match a {
                TAtomic::Callable(TCallable::Signature(s)) => s.clone(),
                TAtomic::Callable(TCallable::Alias(id)) => {
                    mago_codex::ttype::expander::get_signature_of_function_like_identifier(
                        id, c.codebase,
                    )?
                }
                _ => return None,
            };
            let converted = c.to_phpstan(&TUnion::from_atomic(a.clone()));
            let converted = match converted {
                Type::Union(types) => types,
                ty => vec![ty],
            };
            if !converted
                .iter()
                .any(|ty| matches!(ty, Type::Closure(t) | Type::Callable(Some(t)) if **t == *s))
            {
                return None;
            }
            let source = match signature.get_source() {
                Some(FunctionLikeIdentifier::Function(name)) => {
                    c.codebase.get_function(name.as_bytes()).map(|f| (f, None))
                }
                Some(FunctionLikeIdentifier::Method(class, name)) => c
                    .codebase
                    .get_method(class.as_bytes(), name.as_bytes())
                    .map(|f| (f, c.codebase.get_class_like(class.as_bytes()))),
                _ => None,
            };
            let references = source
                .filter(|(f, class)| class.is_none() && f.flags.is_built_in())
                .and_then(|(f, _)| {
                    c.builtins
                        .functions
                        .get(&f.name.to_string().to_ascii_lowercase())
                })
                .and_then(|f| {
                    f.variants.iter().find(|v| {
                        v.params.len() == s.params.len()
                            && v.params.iter().zip(&s.params).all(|(p, q)| {
                                p.name == q.name
                                    && p.optional == q.optional
                                    && p.variadic == q.variadic
                                    && (p.by_ref != ByRef::No) == q.by_ref
                                    && pun_phpstan::resolve::resolve_str(&p.ty, None) == q.ty
                            })
                            && pun_phpstan::resolve::resolve_str(&v.ret, None) == s.ret
                    })
                })
                .map_or_else(by_ref, |v| Acceptor::of_builtin(v).by_ref);
            let bindings = match source {
                Some((f, class)) => {
                    let bindings = declared::codex_closure_this(c, f, class);
                    s.params
                        .iter()
                        .map(|p| bindings.contains_key(&p.name))
                        .collect::<crate::bitset::BitSet>()
                }
                None => signature
                    .parameters
                    .iter()
                    .map(|p| p.get_closure_this_type().is_some())
                    .collect(),
            };
            let mut types = source
                .map_or_else(
                    || vec![None; s.params.len()],
                    |(f, class)| {
                        declared::codex_params(c, f, class)
                            .into_iter()
                            .map(Some)
                            .collect::<Vec<_>>()
                    },
                )
                .into_iter()
                .map(|t| {
                    t.filter(|t| {
                        let (mut own, mut class) = (false, false);
                        super::super::type_aliases::each(t, &mut |t| {
                            if let Type::Template(t) = t {
                                if super::arguments::is_callees(t) {
                                    own = true;
                                } else {
                                    class = true;
                                }
                            }
                        });
                        own && !class
                    })
                })
                .collect::<Vec<_>>();
            types.resize(s.params.len(), None);
            let named = source.map_or(pun_phpstan::types::Tri::Yes, |(f, class)| {
                params::accepts_named(c, f, class)
            });
            Some((bindings, types, named, references))
        })
        .reduce(
            |(mut a, mut types, named, mut references),
             (b, other, other_named, other_references)| {
                for i in 0..a.len().min(b.len()) {
                    let both = a.get(i) && b.get(i);
                    a.set(i, both);
                }
                for (t, o) in types.iter_mut().zip(other) {
                    if *t != o {
                        *t = None;
                    }
                }
                for (a, b) in references.iter_mut().zip(other_references) {
                    if b == ByRef::CreatesNewVariable || *a == ByRef::No {
                        *a = b;
                    }
                }
                (a, types, named.or(other_named), references)
            },
        );
    let sourced = c
        .types
        .get(&source)
        .into_iter()
        .flat_map(|t| t.types.iter())
        .any(|a| match a {
            TAtomic::Callable(TCallable::Signature(s)) => s.get_source().is_some(),
            TAtomic::Callable(TCallable::Alias(_)) => true,
            _ => false,
        });
    fn outer_arguments(t: &Type, own: &[pun_phpstan::types::Template]) -> Type {
        match t {
            Type::Template(tt) if super::arguments::is_callees(tt) && !own.contains(tt) => {
                Type::Template(Box::new(pun_phpstan::types::Template {
                    argument: true,
                    ..(**tt).clone()
                }))
            }
            _ => t.traverse(&|inner| outer_arguments(inner, own)),
        }
    }
    let (bindings, types, named, references) = metadata.unwrap_or_else(|| {
        (
            crate::bitset::BitSet::new(s.params.len()),
            vec![None; s.params.len()],
            pun_phpstan::types::Tri::Yes,
            by_ref(),
        )
    });
    Acceptor {
        optional: s.params.iter().map(|p| p.optional || p.variadic).collect(),
        variadic: s.params.iter().any(|p| p.variadic),
        void: s.ret == Type::Void,
        names: s.params.iter().map(|p| p.name.clone()).collect(),
        types: s
            .params
            .iter()
            .map(|p| declared::with_classes(c, || p.ty.describe(Level::TypeOnly)))
            .collect(),
        variadics: s.params.iter().map(|p| p.variadic).collect(),
        builtin: false,
        accepts_named_arguments: named,
        param_types: s
            .params
            .iter()
            .zip(types)
            .map(|(p, t)| {
                ParamType::Typed(t.unwrap_or_else(|| {
                    if sourced {
                        p.ty.clone()
                    } else {
                        // the traversal rebuilds unions, whose members compare by the classes' template variance
                        // (`Box<Apple>|Box<Pear>` keeps both members)
                        declared::with_classes(c, || outer_arguments(&p.ty, &s.templates))
                    }
                }))
            })
            .collect(),
        builtin_defaults: Vec::new(),
        by_ref: references,
        closure_this: bindings,
        class: None,
        callee: None,
    }
}

/// ClosureCallMethodReflection: `call()` on a closure takes `Closure::call()`'s `$newThis`, then the closure's own
/// parameters.
pub(in super::super) fn closure_call(
    c: &Checker,
    s: &Signature,
    source: Span,
    call: &Acceptor,
) -> Acceptor {
    fn prepend<T, C: FromIterator<T>>(
        call: impl IntoIterator<Item = T>,
        own: impl IntoIterator<Item = T>,
    ) -> C {
        call.into_iter().take(1).chain(own).collect()
    }
    let own = of_signature(c, s, source);
    let first = |call: &crate::bitset::BitSet, own| prepend(call.iter(), own);
    Acceptor {
        optional: first(&call.optional, own.optional),
        variadic: own.variadic,
        names: prepend(call.names.iter().cloned(), own.names),
        types: prepend(call.types.iter().cloned(), own.types),
        variadics: first(&call.variadics, own.variadics),
        param_types: prepend(call.param_types.iter().cloned(), own.param_types),
        by_ref: prepend(call.by_ref.iter().copied(), own.by_ref),
        closure_this: first(&call.closure_this, own.closure_this),
        ..own
    }
}

fn inaccessible() -> Acceptor {
    Acceptor {
        optional: Default::default(),
        variadic: true,
        void: false,
        names: vec![],
        types: vec![],
        variadics: Default::default(),
        builtin: false,
        accepts_named_arguments: pun_phpstan::types::Tri::Yes,
        param_types: vec![],
        builtin_defaults: Vec::new(),
        by_ref: vec![],
        closure_this: Default::default(),
        class: None,
        callee: None,
    }
}

pub(in super::super) fn acceptors(
    c: &Checker,
    t: &Type,
    source: Span,
    inaccessible: &mut Option<String>,
) -> Option<Vec<Acceptor>> {
    let method = |class: &str,
                  on: Option<&Type>,
                  name: &str,
                  inaccessible: &mut Option<String>|
     -> Option<Vec<Acceptor>> {
        let k = c.class_like(class).found()?;
        let m = members::method(c, k, name.as_bytes())?;
        if !calls::can_call(c, c.class_scope(), &m.declaring_name(), m.visibility()) {
            let v = if m.visibility().is_private() {
                "private"
            } else {
                "protected"
            };
            *inaccessible = Some(format!(
                "Call to {v} method {}() of class {}.",
                m.name(),
                m.declaring_display(c)
            ));
            return Some(vec![self::inaccessible()]);
        }
        let mut all = m.variants().all;
        if let Some(on) = on {
            for v in &mut all {
                super::super::method_reflection::constants_called_on(c, v, on);
            }
        }
        Some(all)
    };
    match t {
        Type::Closure(s) | Type::Callable(Some(s)) => Some(vec![of_signature(c, s, source)]),
        Type::Callable(None) => Some(vec![self::inaccessible()]),
        Type::Object(name, _, _) if name.eq_ignore_ascii_case("Closure") => {
            Some(vec![self::inaccessible()])
        }
        Type::Intersection(parts) => {
            let variants = parts
                .iter()
                .filter(|part| declared::with_classes(c, || part.is_callable().yes()))
                .map(|part| acceptors(c, part, source, inaccessible))
                .collect::<Option<Vec<_>>>()?;
            variants.into_iter().reduce(|combined, next| {
                combined
                    .iter()
                    .flat_map(|left| next.iter().map(|right| params::combine(&[left, right])))
                    .collect()
            })
        }
        Type::ConstString(s) => match std::str::from_utf8(s).ok()?.split_once("::") {
            Some((class, name)) => method(class, None, name, inaccessible),
            None => c.function(s).map(|(_, v)| v.all),
        },
        Type::ConstArray(a) if a.values.len() == 2 => {
            let (class, on) = match &a.values[0] {
                Type::ConstString(s) => {
                    let class = String::from_utf8_lossy(s).into_owned();
                    let on = Type::Object(class.clone(), vec![], false);
                    (class, on)
                }
                t @ (Type::Object(n, _, _) | Type::Static(n, _) | Type::This(n)) => {
                    (n.clone(), t.clone())
                }
                _ => return None,
            };
            let Type::ConstString(name) = &a.values[1] else {
                return None;
            };
            method(
                &class,
                Some(&on),
                &String::from_utf8_lossy(name),
                inaccessible,
            )
        }
        Type::Object(n, _, _) | Type::Static(n, _) | Type::This(n) => {
            method(n, Some(t), "__invoke", inaccessible)
        }
        Type::Union(ts) => ts
            .iter()
            .map(|t| acceptors(c, t, source, inaccessible))
            .collect::<Option<Vec<Vec<_>>>>()
            .map(|v| v.concat()),
        _ => None,
    }
}

pub(in super::super) fn pipe_by_ref(c: &mut Checker, p: &Pipe) {
    let right = unparen(p.callable);
    if c.level < 2
        && !matches!(right, Expression::Variable(Variable::Direct(v)) if v.name == b"$this")
    {
        return;
    }
    let Some(t) = c
        .find_type_to_check(p.callable, &|t| {
            declared::with_classes(c, || t.is_callable().yes())
        })
        .ty
    else {
        return;
    };
    if !declared::with_classes(c, || t.is_callable().yes()) {
        return;
    }
    let Some(all) = acceptors(c, &t, right.span(), &mut None) else {
        return;
    };
    for acceptor in all {
        if let Some((by_ref, name)) = acceptor.by_ref.iter().zip(&acceptor.names).next()
            && *by_ref != pun_phpstan::symbols::ByRef::No
        {
            let name = if name.is_empty() {
                String::new()
            } else {
                format!(" ${name}")
            };
            c.report(right.span(), "pipe.byRef", format!("Parameter #1{name} of callable on the right side of pipe operator is passed by reference."), None);
            return;
        }
    }
}

pub(in super::super) fn call(c: &mut Checker, call: &FunctionCall) {
    if !matches!(call.function, Expression::Identifier(_)) {
        invoke(
            c,
            call.function,
            &params::count(&call.argument_list),
            call.span(),
        );
    }
}

pub(in super::super) fn pipe(c: &mut Checker, p: &Pipe) {
    if !matches!(p.callable, Expression::PartialApplication(_)) {
        invoke(c, p.callable, &params::Counts::of_value(p.input), p.span());
    }
}

fn invoke(c: &mut Checker, callee: &Expression, counts: &params::Counts, at: Span) {
    if c.level < 2 {
        return;
    }
    let found = {
        let c = &*c;
        c.find_type_to_check(callee, &|t| {
            declared::with_classes(c, || t.is_callable().yes())
        })
    };
    for n in &found.unknown {
        c.report(
            at,
            "class.notFound",
            format!("Invoking callable on an unknown class {n}."),
            Some(super::super::DISCOVERING_SYMBOLS_TIP),
        );
    }
    let Some(t) = found.ty else {
        return;
    };
    let callable = declared::with_classes(c, || t.is_callable());
    let value = declared::with_classes(c, || t.describe(Level::Value));
    if callable.no() || c.level >= 7 && callable.maybe() {
        let not = if callable.no() {
            "it's not"
        } else {
            "it might not be"
        };
        c.report(
            at,
            "callable.nonCallable",
            format!("Trying to invoke {value} but {not} a callable."),
            None,
        );
        return;
    }
    let mut inaccessible = None;
    let Some(all) = acceptors(c, &t, callee.span(), &mut inaccessible) else {
        return;
    };
    if let Some(message) = inaccessible.filter(|_| all.len() == 1) {
        c.report(at, "callable.inaccessibleMethod", message, None);
    }
    let described = if matches!(t, Type::Closure(_)) {
        "closure".to_string()
    } else {
        format!("callable {value}")
    };
    let first_level = c.is_top_level(at);
    check(
        c,
        all,
        counts,
        at,
        &described,
        params::CallKind::Callable,
        first_level,
    );
}

fn check(
    c: &mut Checker,
    all: Vec<Acceptor>,
    counts: &params::Counts,
    at: Span,
    described: &str,
    kind: params::CallKind,
    first_level: bool,
) {
    let accepts_named = all.iter().fold(pun_phpstan::types::Tri::Yes, |accepts, a| {
        accepts.and(a.accepts_named(c))
    });
    let mut acceptor = params::select(c, Variants { all, named: None }, counts);
    acceptor.accepts_named_arguments = accepts_named;
    let subject = described[..1].to_ascii_uppercase() + &described[1..];
    let call = params::Call {
        kind,
        subject: &subject,
        scope: Some(at),
        void_message: Some(format!("Result of {described} (void) is used.")),
    };
    params::check(c, &acceptor, counts, at, call, first_level);
}

pub(in super::super) fn call_user_func(c: &mut Checker, call: &FunctionCall) {
    let Expression::Identifier(id) = call.function else {
        return;
    };
    if c.level < 5 || call.argument_list.arguments.is_empty() {
        return;
    }
    let fallback = match id {
        Identifier::Local(l) if !c.names.is_imported(&l.span) => Some(l.value),
        _ => None,
    };
    let Some((function, _)) = std::iter::once(c.names.get(&id.span()))
        .chain(fallback)
        .find_map(|n| c.function(n))
    else {
        return;
    };
    let function = function.as_str();
    if !matches!(function, "call_user_func" | "call_user_func_array") {
        return;
    }
    let args: Vec<&Argument> = call.argument_list.arguments.iter().collect();
    let Some(callback) = args.iter().enumerate().position(|(i, a)| match a {
        Argument::Named(n) => n.name.value == b"callback",
        Argument::Positional(_) => i == 0,
    }) else {
        return;
    };
    let rest = args
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != callback)
        .map(|(_, a)| *a);
    let counts = if function == "call_user_func" {
        params::Counts::of(rest)
    } else {
        let Some(array) = args.iter().enumerate().find_map(|(i, a)| match a {
            Argument::Positional(p) if i == 1 && p.ellipsis.is_none() => Some(p.value),
            Argument::Named(n) if n.name.value == b"args" => Some(n.value),
            _ => None,
        }) else {
            return;
        };
        let elements: Vec<&ArrayElement> = match unparen(array) {
            Expression::Array(a) => a.elements.iter().collect(),
            _ => return,
        };
        let Some(counts) = params::Counts::of_array(&elements) else {
            return;
        };
        counts
    };
    let value = args[callback].value();
    let Some(t) = c
        .phpstan_type(value)
        .filter(|t| declared::with_classes(c, || t.is_callable().yes()))
    else {
        return;
    };
    let mut inaccessible = None;
    let Some(all) = acceptors(c, &t, value.span(), &mut inaccessible) else {
        return;
    };
    let first_level = c.is_top_level(call.span());
    let described = format!("callable passed to {function}()");
    check(
        c,
        all,
        &counts,
        call.span(),
        &described,
        params::CallKind::CallUserFunc,
        first_level,
    );
}

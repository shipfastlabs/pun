//! ClassConstantAccessType: `static::FOO_*` in a class that is not final, and `T::FOO` of a template, stand for the
//! constants of a class that is known only once `static` or the template is resolved.

use super::{Type, decide_type, super_type::contains_template, union};
use crate::symbols;

const NAME: &str = "class-constant-access";

pub fn class_constant_access(inner: Type, pattern: &str) -> Type {
    Type::Object(
        NAME.to_string(),
        vec![inner, Type::ConstString(pattern.as_bytes().to_vec())],
        false,
    )
}

/// The class type, the constant name or pattern, and the native type of a constant access.
pub(super) fn parts(t: &Type) -> Option<(&Type, &str, Option<&Type>)> {
    let Type::Object(name, args, _) = t else {
        return None;
    };
    if name != NAME {
        return None;
    }
    match args.as_slice() {
        [inner, Type::ConstString(p)] => Some((inner, std::str::from_utf8(p).ok()?, None)),
        [inner, Type::ConstString(p), native] => {
            Some((inner, std::str::from_utf8(p).ok()?, Some(native)))
        }
        _ => None,
    }
}

/// `isResolvable()`: the class is neither `static` nor a template.
fn resolvable(inner: &Type) -> bool {
    !matches!(inner, Type::Static(..) | Type::This(_)) && !contains_template(inner)
}

/// The class type of the constant access `t`.
pub fn constant_access_class(t: &Type) -> Option<&Type> {
    parts(t).map(|(inner, ..)| inner)
}

/// Whether `t` is a constant access whose class is not known yet.
pub fn is_deferred_class_constant(t: &Type) -> bool {
    constant_access_class(t).is_some_and(|inner| !resolvable(inner))
}

/// `withNativeType()`
pub(super) fn with_native_type(t: Type, native: Type) -> Type {
    match t {
        Type::Object(name, mut args, exact) if name == NAME => {
            args.truncate(2);
            args.push(native);
            Type::Object(name, args, exact)
        }
        t => t,
    }
}

/// `getResult()`: ClassConstantPatternResolver::resolve(), what the queries of a constant access ask.
pub(crate) fn class_constant_result(t: &Type) -> Option<Type> {
    let (inner, pattern, native) = parts(t)?;
    let result = resolve_constants(inner, pattern);
    Some(match native {
        Some(native) => decide_type(native.clone(), Some(result)),
        None => result,
    })
}

/// [`class_constant_result`] once the class is known.
pub(crate) fn resolve_class_constant(t: &Type) -> Option<Type> {
    parts(t).filter(|(inner, ..)| resolvable(inner))?;
    class_constant_result(t)
}

/// `getObjectClassReflections()`
fn class_names(t: &Type, out: &mut Vec<String>) {
    match t {
        Type::Object(n, _, _) | Type::Static(n, _) | Type::This(n) | Type::EnumCase(n, _) => {
            out.push(n.clone());
        }
        Type::Template(tt) => class_names(&tt.bound, out),
        Type::Reasoned(t, _) => class_names(t, out),
        Type::Union(ts) | Type::Benevolent(ts) => ts.iter().for_each(|t| class_names(t, out)),
        _ => {}
    }
}

fn resolve_constants(inner: &Type, pattern: &str) -> Type {
    let mut names = Vec::new();
    class_names(inner, &mut names);
    let classes: Vec<_> = names.iter().filter_map(|n| symbols::lookup(n)).collect();
    if classes.is_empty() {
        return Type::Error;
    }
    let known = resolvable(inner);
    let mut types = Vec::new();
    for class in &classes {
        let found = crate::resolve::class_constants(class, pattern);
        let unknown = if pattern.contains('*') {
            !class.is_final && (!known || class.is_interface || class.is_abstract)
        } else {
            found.is_empty() && !class.is_final
        };
        if unknown {
            return Type::Mixed { explicit: false };
        }
        types.extend(found);
    }
    if types.is_empty() {
        return Type::Error;
    }
    union(types)
}

/// The PHPDoc spelling, `static::FOO_*` or `T::FOO`.
pub(super) fn to_phpdoc(inner: &Type, pattern: &str) -> Vec<u8> {
    let class = match inner {
        Type::Static(..) | Type::This(_) => "static".to_string(),
        Type::Template(tt) => tt.name.clone(),
        Type::Object(n, _, _) => format!("\\{n}"),
        other => super::to_phpdoc(other),
    };
    format!("{class}::{pattern}").into_bytes()
}

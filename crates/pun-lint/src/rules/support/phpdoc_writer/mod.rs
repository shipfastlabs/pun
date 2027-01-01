pub(crate) mod doc_info;
pub(crate) mod type_mapper;
pub(crate) mod type_node;

use std::collections::HashMap;
use std::sync::Arc;

use crate::problem::{Edit, Span};
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::atomic::scalar::TScalar;
use mago_codex::ttype::atomic::scalar::class_like_string::TClassLikeString;
use mago_codex::ttype::atomic::scalar::int::TInteger;
use mago_codex::ttype::union::TUnion;
use mago_syntax::cst::{
    Argument, ArrayElement, Call, ClassLikeMemberSelector, Expression, Hint, Literal, MethodCall,
    Node, Variable,
};
use pun_phpstan::phpdoc::Node as DocNode;
use pun_phpstan::resolve::{Scope, resolve_in};
use pun_phpstan::symbols::{Class, with_classes};
use pun_phpstan::types::{NeverKind, ShapeBuilder, Template, Type, is_super_type_of, union};

pub(crate) use doc_info::{PhpDocInfo, TypedValue};
pub(crate) use type_node::TypeNode;

use crate::Context;
use crate::rules::complexity::require_named_argument_order::{Target, callee};
use crate::rules::phpunit::annotations::reformatted;
use crate::rules::support::conditions::indentation;
use crate::rules::support::statements::previous_token_end;
use crate::rules::types::declare::expression_order;
use crate::rules::types::docblock::{class_members, class_name, method};
use crate::rules::types::facts::facts;
use crate::rules::types::names::resolve_written_class_name;
use crate::syntax::is_this;
use crate::syntax::{node_span, unparenthesize};

pub(crate) struct DocTarget {
    pub start: usize,
    pub comments: Vec<Span>,
    pub doc: Option<usize>,
}

impl DocTarget {
    pub(crate) fn of(ctx: &crate::Context<'_>, start: usize) -> DocTarget {
        Self::in_tokens(ctx.source, ctx.tokens(), start)
    }

    pub(crate) fn in_tokens(
        source: &str,
        tokens: &[crate::rules::support::statements::Token],
        start: usize,
    ) -> DocTarget {
        let before = previous_token_end(source, tokens, start);
        let comments: Vec<Span> = tokens[tokens.partition_point(|t| t.start < before)
            ..tokens.partition_point(|t| t.end <= start)]
            .iter()
            .filter(|t| t.kind.is_comment())
            .map(|t| Span::new(t.start, t.end))
            .collect();
        let doc = comments.iter().rposition(|c| {
            let text = &source[c.start..c.end];
            text.starts_with("/**") && text.as_bytes().get(3).is_some_and(u8::is_ascii_whitespace)
        });
        DocTarget {
            start,
            comments,
            doc,
        }
    }

    pub(crate) fn info(&self, source: &str) -> PhpDocInfo {
        match self.doc {
            Some(i) => PhpDocInfo::parse(&source[self.comments[i].start..self.comments[i].end]),
            None => PhpDocInfo::empty(),
        }
    }

    pub(crate) fn edit(&self, source: &str, doc: &str) -> Edit {
        let nl = format!("\n{}", " ".repeat(indentation(source, self.start)));
        let mut texts: Vec<&str> = self
            .comments
            .iter()
            .map(|c| &source[c.start..c.end])
            .collect();
        match self.doc {
            Some(i) => texts[i] = doc,
            None => texts.push(doc),
        }
        let printed: Vec<String> = texts
            .iter()
            .map(|t| reformatted(t).replace('\n', &nl))
            .collect();
        let from = self.comments.first().map_or(self.start, |c| c.start);
        Edit::new(
            Span::new(from, self.start),
            format!("{}{nl}", printed.join(&nl)),
        )
    }

    pub(crate) fn doc_type(
        tag: &TypedValue,
        ancestors: &[Node<'_, '_>],
        class: Option<&str>,
    ) -> Type {
        match &tag.parsed {
            Some(DocNode::Union(types)) => {
                let types: Vec<Type> = types
                    .iter()
                    .map(|t| doc_type(t, ancestors, class))
                    .collect();
                type_mapper::create_mixed_passed_or_union_type(&types, true)
            }
            parsed => parsed
                .as_ref()
                .map_or(Type::Mixed { explicit: false }, |p| {
                    doc_type(p, ancestors, class)
                }),
        }
    }
}

struct NameScope<'a, 'b> {
    ancestors: &'a [Node<'b, 'b>],
    class: Option<&'a str>,
}

impl Scope for NameScope<'_, '_> {
    fn class(&self) -> Option<&str> {
        self.class
    }
    fn parent(&self) -> Option<String> {
        let class = self
            .ancestors
            .iter()
            .filter_map(|a| {
                if let Node::Class(c) = a {
                    Some(c)
                } else {
                    None
                }
            })
            .next_back()?;
        let parent = class.extends.as_ref()?.types.nodes.first()?;
        Some(resolve_written_class_name(
            self.ancestors,
            &String::from_utf8_lossy(parent.value()),
        ))
    }
    fn resolve_name(&self, name: &str) -> String {
        resolve_written_class_name(self.ancestors, name)
    }
    fn in_namespace(&self) -> bool {
        self.ancestors
            .iter()
            .any(|a| matches!(a, Node::Namespace(_)))
    }
}

pub(crate) fn doc_type(parsed: &DocNode, ancestors: &[Node<'_, '_>], class: Option<&str>) -> Type {
    let own = class.map(|name| Arc::new(own_class(name)));
    let provider = |name: &str| own.clone().filter(|c| c.name.eq_ignore_ascii_case(name));
    with_classes(&provider, || {
        resolve_in(parsed, &NameScope { ancestors, class })
    })
}

fn own_class(name: &str) -> Class {
    Class {
        name: name.to_string(),
        ancestors: vec![],
        templates: vec![],
        cases: vec![],
        case_values: vec![],
        is_interface: false,
        is_trait: false,
        is_abstract: false,
        is_enum: false,
        is_final: false,
        properties: vec![],
        allows_dynamic_properties: false,
        constants: vec![],
        methods: HashMap::new(),
        iterable: None,
        generics: HashMap::new(),
        property_docs: HashMap::new(),
    }
}

pub(crate) fn phpstan_type(t: &TUnion) -> Option<Type> {
    let types: Vec<Type> = t.types.iter().map(phpstan_atomic).collect::<Option<_>>()?;
    Some(match types.len() {
        1 => types.into_iter().next().expect("one type"),
        _ => union(types),
    })
}

fn phpstan_atomic(atomic: &TAtomic) -> Option<Type> {
    Some(match atomic {
        TAtomic::Null => Type::Null,
        TAtomic::Never => Type::Never(NeverKind::Implicit),
        TAtomic::Void => Type::Null,
        TAtomic::Mixed(_) => Type::Mixed { explicit: false },
        TAtomic::Scalar(TScalar::Bool(b)) => match b.value {
            Some(v) => Type::ConstBool(v),
            None => Type::Bool,
        },
        TAtomic::Scalar(TScalar::Integer(i)) => match i {
            TInteger::Literal(v) => Type::ConstInt(*v),
            TInteger::From(min) => Type::int_range(Some(*min), None),
            TInteger::To(max) => Type::int_range(None, Some(*max)),
            TInteger::Range(min, max) => Type::int_range(Some(*min), Some(*max)),
            TInteger::Unspecified | TInteger::UnspecifiedLiteral => Type::Int,
        },
        TAtomic::Scalar(TScalar::Float(f)) => match f.get_literal_value() {
            Some(v) => Type::ConstFloat(v),
            None => Type::Float,
        },
        TAtomic::Scalar(TScalar::String(s)) => match s.get_known_literal_value() {
            Some(v) => Type::ConstString(v.to_vec()),
            None => Type::String,
        },
        TAtomic::Scalar(TScalar::ClassLikeString(c)) => Type::ClassString(match c {
            TClassLikeString::Literal { value } => {
                Some(Box::new(Type::Object(value.to_string(), vec![], false)))
            }
            TClassLikeString::OfType { constraint, .. }
                if let TAtomic::Object(TObject::Named(n)) = &**constraint
                    && n.type_parameters.is_none() =>
            {
                Some(Box::new(Type::Object(n.name.to_string(), vec![], false)))
            }
            _ => None,
        }),
        TAtomic::Scalar(TScalar::ArrayKey) => Type::Benevolent(vec![Type::Int, Type::String]),
        TAtomic::Array(TArray::Keyed(k)) => {
            if let Some(items) = &k.known_items {
                if k.parameters.is_some() {
                    return None;
                }
                let mut b = ShapeBuilder::new();
                for (key, (optional, value)) in items.iter() {
                    let key = match key.get_integer() {
                        Some(i) => Type::ConstInt(i),
                        None => Type::ConstString(key.get_string()?.to_vec()),
                    };
                    b.set(Some(key), phpstan_type(value)?, *optional);
                }
                b.get()
            } else {
                let (key, value) = match &k.parameters {
                    Some((key, value)) => (phpstan_type(key)?, phpstan_type(value)?),
                    None => {
                        return Some(Type::ConstArray(Box::new(
                            pun_phpstan::types::ConstArray::empty(),
                        )));
                    }
                };
                Type::array(key, value)
            }
        }
        TAtomic::Array(TArray::List(l)) => {
            if let Some(elements) = &l.known_elements {
                if !l.element_type.is_never() {
                    return None;
                }
                let mut b = ShapeBuilder::new();
                for (index, (optional, value)) in elements.iter() {
                    b.set(
                        Some(Type::ConstInt(*index as i64)),
                        phpstan_type(value)?,
                        *optional,
                    );
                }
                b.get()
            } else {
                Type::array(
                    Type::int_range(Some(0), None),
                    phpstan_type(&l.element_type)?,
                )
            }
        }
        TAtomic::Object(TObject::Named(n)) if n.intersection_types.is_none() && n.is_this => {
            Type::This(n.name.to_string())
        }
        TAtomic::Object(TObject::Named(n)) if n.intersection_types.is_none() => {
            let args = match &n.type_parameters {
                Some(params) => params.iter().map(phpstan_type).collect::<Option<_>>()?,
                None => vec![],
            };
            Type::Object(n.name.to_string(), args, false)
        }
        TAtomic::Object(TObject::Enum(e)) => match &e.case {
            Some(case) => Type::EnumCase(e.name.to_string(), case.to_string()),
            None => Type::Object(e.name.to_string(), vec![], false),
        },
        TAtomic::Object(TObject::Any) => Type::ObjectWithoutClass,
        TAtomic::Resource(_) => Type::Resource,
        TAtomic::GenericParameter(g) if g.intersection_types.is_none() => {
            Type::Template(Box::new(Template {
                name: g.parameter_name.to_string(),
                scope: String::new(),
                bound: phpstan_type(&g.constraint)?,
                default: None,
                argument: false,
            }))
        }
        TAtomic::Iterable(i) if i.intersection_types.is_none() => Type::Iterable(
            Box::new(phpstan_type(&i.key_type)?),
            Box::new(phpstan_type(&i.value_type)?),
        ),
        _ => return None,
    })
}

pub(crate) fn expr_type(
    ctx: &Context<'_>,
    ancestors: &[Node<'_, '_>],
    expr: &Expression<'_>,
) -> Option<Type> {
    let expr = unparenthesize(expr);
    match expr {
        Expression::Array(a) => array_type(ctx, ancestors, a.elements.iter())
            .or_else(|| facts(ctx).full_type(node_span(expr)).and_then(phpstan_type)),
        Expression::LegacyArray(a) => array_type(ctx, ancestors, a.elements.iter())
            .or_else(|| facts(ctx).full_type(node_span(expr)).and_then(phpstan_type)),
        Expression::Literal(Literal::String(s)) => s.value.map(|v| Type::ConstString(v.to_vec())),
        Expression::Literal(Literal::Integer(i)) => match i.value {
            Some(v) if i64::try_from(v).is_ok() => Some(Type::ConstInt(v as i64)),
            _ => String::from_utf8_lossy(i.raw)
                .replace('_', "")
                .parse::<f64>()
                .ok()
                .map(Type::ConstFloat),
        },
        Expression::Literal(Literal::True(_)) => Some(Type::ConstBool(true)),
        Expression::Literal(Literal::False(_)) => Some(Type::ConstBool(false)),
        Expression::Literal(Literal::Null(_)) => Some(Type::Null),
        Expression::Access(mago_syntax::cst::Access::ClassConstant(c)) if matches!(c.constant, mago_syntax::cst::ClassLikeConstantSelector::Identifier(ref id) if id.value.eq_ignore_ascii_case(b"class")) => {
            match c.class {
                Expression::Identifier(id) => {
                    Some(Type::ClassString(Some(Box::new(Type::Object(
                        resolve_written_class_name(ancestors, &String::from_utf8_lossy(id.value())),
                        vec![],
                        false,
                    )))))
                }
                _ => facts(ctx).full_type(node_span(expr)).and_then(phpstan_type),
            }
        }
        Expression::ArrayAccess(a) if is_superglobal(a.array) => {
            Some(Type::Mixed { explicit: true })
        }
        Expression::Binary(b)
            if b.operator.is_null_coalesce()
                && expr_type(ctx, ancestors, b.lhs).is_some_and(|t| type_mapper::is_mixed(&t)) =>
        {
            Some(Type::Mixed { explicit: true })
        }
        Expression::Call(Call::Function(c))
            if let Expression::Identifier(id) = c.function
                && String::from_utf8_lossy(id.value())
                    .trim_start_matches('\\')
                    .eq_ignore_ascii_case("get_class")
                && let [Argument::Positional(arg)] = c.argument_list.arguments.nodes
                && let Some(Type::Object(name, _, _)) = expr_type(ctx, ancestors, arg.value) =>
        {
            Some(Type::ClassString(Some(Box::new(Type::Object(
                name,
                vec![],
                false,
            )))))
        }
        Expression::Call(Call::Function(c))
            if matches!(c.function, Expression::Identifier(_))
                && callee(&facts(ctx), Target::Function(c.function), ancestors).is_none() =>
        {
            Some(Type::Error)
        }
        Expression::Instantiation(i) => {
            let t = facts(ctx).full_type(node_span(expr)).and_then(phpstan_type);
            match i.class {
                Expression::Identifier(id)
                    if t.as_ref().is_none_or(|t| matches!(t, Type::Never(_))) =>
                {
                    Some(Type::Object(
                        resolve_written_class_name(ancestors, &String::from_utf8_lossy(id.value())),
                        vec![],
                        false,
                    ))
                }
                _ => t,
            }
        }
        Expression::Call(Call::Method(c)) if is_this(c.object) => {
            this_method_return_type(ctx, ancestors, c)
                .or_else(|| facts(ctx).full_type(node_span(expr)).and_then(phpstan_type))
        }
        Expression::Conditional(_) => {
            let facts = facts(ctx);
            ordered_type(expression_order(expr, |e| facts.full_type(node_span(e)))?)
        }
        _ => facts(ctx).full_type(node_span(expr)).and_then(phpstan_type),
    }
}

fn ordered_type(types: Vec<&TAtomic>) -> Option<Type> {
    phpstan_type(&TUnion::from_vec(types.into_iter().cloned().collect()))
}

fn is_superglobal(expr: &Expression<'_>) -> bool {
    matches!(
        expr,
        Expression::Variable(Variable::Direct(v)) if matches!(
            v.name,
            b"$GLOBALS" | b"$_SERVER" | b"$_GET" | b"$_POST" | b"$_FILES" | b"$_COOKIE" | b"$_SESSION"
                | b"$_REQUEST" | b"$_ENV"
        )
    )
}

fn this_method_return_type(
    ctx: &Context<'_>,
    ancestors: &[Node<'_, '_>],
    call: &MethodCall<'_>,
) -> Option<Type> {
    let ClassLikeMemberSelector::Identifier(name) = &call.method else {
        return None;
    };
    let (members, _, _) = ancestors.iter().rev().find_map(|a| class_members(*a))?;
    let m = method(members, &String::from_utf8_lossy(name.value))?;
    let info = DocTarget::of(ctx, node_span(m).start).info(ctx.source);
    let tag = info.return_tag()?;
    let doc = doc_type(
        tag.parsed.as_ref()?,
        ancestors,
        class_name(ancestors).as_deref(),
    );
    let array = || {
        Type::array(
            Type::Mixed { explicit: false },
            Type::Mixed { explicit: false },
        )
    };
    let native = match m.return_type_hint.as_ref().map(|r| &r.hint) {
        None => return Some(doc),
        Some(Hint::Array(_)) => array(),
        Some(Hint::Nullable(n)) if matches!(n.hint, Hint::Array(_)) => {
            union(vec![array(), Type::Null])
        }
        Some(Hint::Iterable(_)) if let Type::Array(key, item) = doc => {
            return Some(Type::Iterable(key, item));
        }
        Some(_) => return None,
    };
    Some(if is_super_type_of(&native, &doc).yes() {
        doc
    } else {
        native
    })
}

fn array_type<'a>(
    ctx: &Context<'_>,
    ancestors: &[Node<'_, '_>],
    elements: impl Iterator<Item = &'a ArrayElement<'a>>,
) -> Option<Type> {
    let mut b = ShapeBuilder::new();
    for element in elements {
        match element {
            ArrayElement::KeyValue(kv) => {
                let key = match expr_type(ctx, ancestors, kv.key)? {
                    Type::ConstString(s) => match std::str::from_utf8(&s).map(str::parse::<i64>) {
                        Ok(Ok(i)) if i.to_string().as_bytes() == s => Type::ConstInt(i),
                        _ => Type::ConstString(s),
                    },
                    key @ Type::ConstInt(_) => key,
                    _ => return None,
                };
                b.set(Some(key), expr_type(ctx, ancestors, kv.value)?, false);
            }
            ArrayElement::Value(v) => b.set(None, expr_type(ctx, ancestors, v.value)?, false),
            other => {
                let ArrayElement::Variadic(v) = other else {
                    return None;
                };
                let Type::ConstArray(spread) = expr_type(ctx, ancestors, v.value)? else {
                    return None;
                };
                for (key, value) in spread.keys.iter().zip(&spread.values) {
                    let key = matches!(key, Type::ConstString(_)).then(|| key.clone());
                    b.set(key, value.clone(), false);
                }
            }
        }
    }
    Some(b.get())
}

fn is_identifier_node(node: &TypeNode) -> bool {
    matches!(node, TypeNode::Identifier(name) if !name.starts_with('\\') && name != "$this")
}

pub(crate) fn decorate_return(info: &mut PhpDocInfo, t: &Type) -> bool {
    decorate_return_node(info, type_mapper::create_type_node(t), t)
}

pub(crate) fn decorate_return_node(info: &mut PhpDocInfo, node: TypeNode, t: &Type) -> bool {
    if type_mapper::is_bare_mixed_type(t) || is_identifier_node(&node) {
        return false;
    }
    info.set_return_type(node);
    true
}

pub(crate) fn decorate_var(info: &mut PhpDocInfo, t: &Type) -> bool {
    let node = type_mapper::create_type_node(t);
    if type_mapper::is_bare_mixed_type(t) || is_identifier_node(&node) {
        return false;
    }
    info.set_var_type(node);
    true
}

pub(crate) fn decorate_param(
    info: &mut PhpDocInfo,
    t: &Type,
    name: &str,
    is_variadic: bool,
) -> bool {
    if type_mapper::is_bare_mixed_type(t) {
        return false;
    }
    let node = type_mapper::create_type_node(t);
    if is_identifier_node(&node) {
        return false;
    }
    if info
        .param_tag(name)
        .is_some_and(|tag| tag.ty.to_string() == node.to_string())
    {
        return false;
    }
    info.set_param_type(name, is_variadic, node);
    true
}

pub(crate) fn change_return_type(info: &mut PhpDocInfo, t: &Type) -> bool {
    if info.has_invalid_tag("@return") {
        return false;
    }
    info.set_return_type(type_mapper::map_to_phpdoc(t));
    true
}

pub(crate) fn change_param_type(
    info: &mut PhpDocInfo,
    t: &Type,
    name: &str,
    is_variadic: bool,
) -> bool {
    if info.has_invalid_tag("@param") {
        return false;
    }
    info.set_param_type(name, is_variadic, type_mapper::map_to_phpdoc(t));
    true
}

pub(crate) fn native_expr_type(ctx: &Context<'_>, expr: &Expression<'_>) -> Option<Type> {
    let expr = unparenthesize(expr);
    match expr {
        Expression::Literal(_) => expr_type(ctx, &[], expr),
        Expression::Conditional(_) => {
            let facts = facts(ctx);
            ordered_type(expression_order(expr, |e| facts.native_type(node_span(e)))?)
        }
        _ => facts(ctx)
            .native_type(node_span(expr))
            .and_then(phpstan_type),
    }
}

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mago_allocator::{Arena, LocalArena};
use mago_analyzer::Analyzer;
use mago_analyzer::analysis_result::AnalysisResult;
use mago_analyzer::artifacts::AnalysisArtifacts;
use mago_analyzer::plugin::PluginRegistry;
use mago_analyzer::settings::Settings;
use mago_codex::metadata::CodebaseMetadata;
use mago_codex::reference::SymbolReferences;
use mago_codex::ttype::atomic::TAtomic;
use mago_codex::ttype::atomic::array::TArray;
use mago_codex::ttype::atomic::array::key::ArrayKey;
use mago_codex::ttype::atomic::callable::TCallable;
use mago_codex::ttype::atomic::object::TObject;
use mago_codex::ttype::union::TUnion;
use mago_database::file::{File, FileType};
use mago_names::ResolvedNames;
use mago_names::resolver::NameResolver;
use mago_names::scope::NamespaceScope;
use mago_span::HasSpan;
use mago_syntax::cst::*;
use mago_syntax::parser::parse_file;
use mago_syntax::walker::MutWalker;
use pun_phpstan::phpdoc::{self, ConstExpr, Node, ShapeKey};
use pun_phpstan::resolve::{Scope, resolve_in, resolve_late};
use pun_phpstan::types::{LateArrayShape, Type, mixed};

use crate::codebase::read;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IsArray {
    No,
    Maybe,
}

#[derive(Clone, Debug)]
enum Returned {
    Doc(Node, Option<TUnion>),
    Array(Vec<Item>, Option<TUnion>),
    Other,
}

#[derive(Clone, Debug)]
struct Item {
    key: Option<Option<String>>,
    value: Value,
    ty: Option<TUnion>,
}

#[derive(Clone, Debug)]
enum Value {
    Array(Vec<Item>),
    Other(IsArray),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Configs {
    /// by config key: the path below the config directory, with dots for slashes
    files: BTreeMap<String, Option<Returned>>,
    /// the keys whose value Laravel merges from several files
    merged: BTreeSet<String>,
    parsed: Arc<Mutex<BTreeMap<String, IsArray>>>,
    /// while a config file is typed: its key and where its `return` starts
    reading: Option<(String, u32)>,
}

impl Configs {
    /// ConfigParser's config files, their returned values typed by the analyzer in the file's own scope. `registry`
    /// gives the analyzer's providers, which read `config()` from the values handed to it.
    pub(crate) fn load(
        directories: &[String],
        root: &Path,
        codebase: &CodebaseMetadata,
        version: mago_php_version::PHPVersion,
        registry: &dyn Fn(Arc<Configs>, &[u8], &ResolvedNames) -> PluginRegistry,
    ) -> Configs {
        let mut paths = files_by_key(&crate::laravel::resolve_directories(root, directories));
        if paths.is_empty() {
            paths = files_by_key(&[root.join("config")]);
        }
        let mut configs = Configs {
            merged: paths
                .keys()
                .flat_map(|k| k.match_indices('.').map(|(at, _)| k[..at].to_string()))
                .collect(),
            ..Configs::default()
        };
        // the first pass types every file; the second types again those that call `config()`, from the first's values
        for second in [false, true] {
            let known = configs.clone();
            for (key, path) in &paths {
                let Ok(Some(file)) = read(path, FileType::Host) else {
                    continue;
                };
                if second && !file.contents.windows(7).any(|w| w == b"config(") {
                    continue;
                }
                let typing = Typing {
                    codebase,
                    version,
                    registry,
                    key,
                    known: &known,
                };
                configs.files.insert(key.clone(), typing.returned(&file));
            }
        }
        configs
    }

    /// ConfigParser::resolveConfigFile(): the file with the longest key that starts the requested one, and the rest of
    /// the key. A key that Laravel merges from several files has no value to type.
    fn file<'k>(&self, key: &'k str) -> Option<(&Returned, Vec<&'k str>)> {
        if self.merged.contains(key) {
            return None;
        }
        let parts: Vec<&str> = key.split('.').collect();
        let (length, returned) = (1..=parts.len())
            .rev()
            .find_map(|n| Some((n, self.files.get(&parts[..n].join("."))?)))?;
        Some((returned.as_ref()?, parts[length..].to_vec()))
    }

    /// A read of a config file's own values before its `return`, while it is typed (ConfigParser's recursion guard).
    pub(crate) fn reads_itself(&self, keys: &[String], at: u32) -> bool {
        self.reading.as_ref().is_some_and(|(own, returns)| {
            at < *returns
                && keys.iter().any(|k| {
                    k.strip_prefix(own.as_str())
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
                })
        })
    }

    pub(crate) fn types(&self, keys: &[String], scope: &dyn Scope) -> Option<Vec<IsArray>> {
        let mut types = Vec::new();
        let mut parsed = self.parsed.lock().unwrap();
        for key in keys {
            if let Some(ty) = parsed.get(key) {
                types.push(*ty);
                continue;
            }
            let (returned, parts) = self.file(key)?;
            types.extend(match returned {
                Returned::Doc(node, _) => {
                    let ty = doc_type(node, &parts, scope);
                    parsed.insert(key.clone(), ty);
                    Some(ty)
                }
                Returned::Array(..) if parts.is_empty() => {
                    parsed.insert(key.clone(), IsArray::Maybe);
                    Some(IsArray::Maybe)
                }
                Returned::Array(items, _) => lookup(items, &parts).map(|item| match item.value {
                    Value::Array(_) => IsArray::Maybe,
                    Value::Other(t) => t,
                }),
                Returned::Other => None,
            });
        }
        Some(types)
    }

    pub(crate) fn value_types(&self, keys: &[String]) -> Option<Option<Vec<TUnion>>> {
        let mut types = Vec::new();
        for key in keys {
            let (returned, parts) = self.file(key)?;
            let ty = match returned {
                Returned::Doc(_, ty) => {
                    let Some(mut ty) = ty.clone() else {
                        return Some(None);
                    };
                    for part in &parts {
                        match offset(&ty, part) {
                            Some(value) => ty = value,
                            None => return Some(None),
                        }
                    }
                    Some(ty)
                }
                Returned::Array(_, ty) if parts.is_empty() => match ty {
                    Some(ty) => Some(ty.clone()),
                    None => return Some(None),
                },
                Returned::Array(items, _) => match lookup(items, &parts) {
                    Some(Item { ty: None, .. }) => return Some(None),
                    item => item.and_then(|item| item.ty.clone()),
                },
                Returned::Other => None,
            };
            types.extend(ty);
        }
        Some(Some(types))
    }
}

fn offset(ty: &TUnion, part: &str) -> Option<TUnion> {
    let key = match pun_phpstan::value::numeric(part) {
        Some(_) => ArrayKey::Integer(pun_tokens::php_compat::intval(part)),
        None => ArrayKey::String(mago_word::word(part)),
    };
    match ty.types.as_ref() {
        [TAtomic::Array(TArray::Keyed(k))] => k
            .known_items
            .as_ref()?
            .get(&key)
            .filter(|(optional, _)| !optional)
            .map(|(_, t)| t.clone()),
        [TAtomic::Array(TArray::List(l))] => match key {
            ArrayKey::Integer(i) => l
                .known_elements
                .as_ref()?
                .get(&usize::try_from(i).ok()?)
                .filter(|(optional, _)| !optional)
                .map(|(_, t)| t.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The item at the key's remaining parts; the last item with a key wins, and only a literal array has keys below it.
fn lookup<'i>(items: &'i [Item], parts: &[&str]) -> Option<&'i Item> {
    let mut items = Some(items);
    let mut found = None;
    for part in parts {
        found = None;
        for item in items? {
            if item.key.as_ref()?.as_deref() == Some(*part) {
                found = Some(item);
            }
        }
        items = match &found?.value {
            Value::Array(nested) => Some(nested.as_slice()),
            Value::Other(_) => None,
        };
    }
    found
}

/// The PHP files below the config directories by their config key; the first directory with a key wins.
fn files_by_key(directories: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let php = ["php".to_string()];
    let mut files = BTreeMap::new();
    for directory in directories {
        for path in crate::php_files(directory, &php) {
            let Ok(relative) = path.strip_prefix(directory) else {
                continue;
            };
            let key = relative
                .with_extension("")
                .to_string_lossy()
                .replace(['/', '\\'], ".");
            files.entry(key).or_insert(path);
        }
    }
    files
}

fn doc_type(node: &Node, parts: &[&str], scope: &dyn Scope) -> IsArray {
    let mut ty = doc_shape(node, scope);
    for part in parts {
        let offset = if pun_phpstan::value::numeric(part).is_some() {
            Type::ConstInt(pun_tokens::php_compat::intval(part))
        } else {
            Type::ConstString(part.as_bytes().to_vec())
        };
        ty = resolve_late(&Type::OffsetAccess(Box::new(ty), Box::new(offset)));
    }
    if ty.is_array().no() {
        IsArray::No
    } else {
        IsArray::Maybe
    }
}

fn doc_shape(node: &Node, scope: &dyn Scope) -> Type {
    let Node::ArrayShape {
        kind,
        items,
        sealed,
        unsealed,
    } = node
    else {
        return resolve_in(node, scope);
    };
    LateArrayShape {
        items: items
            .iter()
            .map(|item| {
                let key = item.key.as_ref().map(|key| match key {
                    ShapeKey::Ident(name) => scope
                        .template(name)
                        .unwrap_or_else(|| Type::ConstString(name.as_bytes().to_vec())),
                    ShapeKey::Str(value) => Type::ConstString(value.clone()),
                    ShapeKey::Int(value) => {
                        resolve_in(&Node::Const(ConstExpr::Int(value.clone())), scope)
                    }
                    ShapeKey::Fetch(class, name) => resolve_in(
                        &Node::Const(ConstExpr::Fetch(class.clone(), name.clone())),
                        scope,
                    ),
                });
                (key, doc_shape(&item.value, scope), item.optional)
            })
            .collect(),
        unsealed: (!sealed).then(|| {
            unsealed.as_ref().map_or_else(
                || (None, mixed()),
                |(key, value)| {
                    (
                        key.as_ref().map(|key| resolve_in(key, scope)),
                        doc_shape(value, scope),
                    )
                },
            )
        }),
        kind: kind.clone(),
    }
    .create()
}

struct Typing<'a> {
    codebase: &'a CodebaseMetadata,
    version: mago_php_version::PHPVersion,
    registry: &'a dyn Fn(Arc<Configs>, &[u8], &ResolvedNames) -> PluginRegistry,
    key: &'a str,
    known: &'a Configs,
}

impl Typing<'_> {
    fn returned(&self, file: &File) -> Option<Returned> {
        let arena = LocalArena::new();
        let program = parse_file(&arena, file);
        if program.has_errors() {
            return None;
        }
        let names = NameResolver::new(&arena).resolve(program);
        let r = only_return(program)?;
        let start = r.span().start.offset;
        let comments = crate::rules::Comments::of(&file.contents, true);
        if let Some((_, entry)) = comments.doc_before(&file.contents, start as usize)
            && let Some((_, ty)) = entry
                .tags
                .iter()
                .find(|(tag, _)| tag == "@return" || tag == "@phpstan-return")
            && let Ok((node, end)) = phpdoc::parse_prefix(ty)
        {
            let scopes = crate::rules::FileScopes::of(program);
            let mut union = type_in_scope(ty.get(..end).unwrap_or(ty), scopes.at(start), None);
            if let Some(union) = &mut union {
                mago_codex::ttype::union::populate_union_type(
                    union,
                    &self.codebase.symbols,
                    None,
                    &mut SymbolReferences::new(),
                    false,
                );
            }
            return Some(Returned::Doc(node, union.filter(is_known)));
        }
        let elements = match r.value {
            Some(Expression::Array(a)) => &a.elements,
            Some(Expression::LegacyArray(a)) => &a.elements,
            _ => return Some(Returned::Other),
        };
        let mut known = self.known.clone();
        known.parsed = Default::default();
        known.reading = Some((self.key.to_string(), start));
        let registry = (self.registry)(Arc::new(known), &file.contents, &names);
        let analyzer = Analyzer::new(
            &arena,
            file,
            &names,
            self.codebase,
            &registry,
            Settings::new(self.version),
        );
        let mut result = AnalysisResult::new(SymbolReferences::new());
        let artifacts = crate::mago::contained("analyser of a config file", file, || {
            analyzer.analyze_with_artifacts(program, &mut result)
        })?
        .ok()?;
        Some(Returned::Array(
            self.items(elements, &names, &artifacts),
            r.value
                .and_then(|value| artifacts.get_expression_type(value).cloned()),
        ))
    }

    fn items(
        &self,
        elements: &TokenSeparatedSequence<ArrayElement>,
        names: &ResolvedNames,
        artifacts: &AnalysisArtifacts,
    ) -> Vec<Item> {
        let item = |key, value: &Expression| Item {
            key,
            value: match value {
                Expression::Array(a) => Value::Array(self.items(&a.elements, names, artifacts)),
                Expression::LegacyArray(a) => {
                    Value::Array(self.items(&a.elements, names, artifacts))
                }
                e => Value::Other(is_array(e, names, self.codebase)),
            },
            ty: artifacts.get_expression_type(value).cloned(),
        };
        elements
            .iter()
            .map(|e| match e {
                ArrayElement::KeyValue(kv) => item(
                    match kv.key {
                        Expression::Literal(Literal::String(s)) => Some(Some(
                            String::from_utf8_lossy(s.value.unwrap_or_default()).into_owned(),
                        )),
                        Expression::Literal(Literal::Integer(i)) => {
                            Some(i.value.map(|v| v.to_string()))
                        }
                        Expression::Literal(Literal::Float(f)) => {
                            Some(Some(pun_phpstan::types::float_to_string(*f.value)))
                        }
                        Expression::MagicConstant(_) | Expression::CompositeString(_) => Some(None),
                        _ => None,
                    },
                    kv.value,
                ),
                ArrayElement::Value(v) => item(None, v.value),
                _ => Item {
                    key: None,
                    value: Value::Other(IsArray::Maybe),
                    ty: None,
                },
            })
            .collect()
    }
}

/// ConfigParser::parseConfigFile(): the file's one `return` outside function bodies, which must be a statement of the
/// file or of its one namespace.
fn only_return<'ast, 'arena>(program: &'ast Program<'arena>) -> Option<&'ast Return<'arena>> {
    let mut found = Returns::default();
    found.walk_program(program, &mut ());
    let mut returns = found.returns.iter().filter(|r| {
        let at = r.span().start.offset;
        !found
            .bodies
            .iter()
            .any(|b| b.start.offset <= at && at < b.end.offset)
    });
    let only = *returns.next()?;
    let mut namespaces = 0;
    let mut top = false;
    for statement in &program.statements {
        let statements = match statement {
            Statement::Namespace(n) => {
                namespaces += 1;
                n.statements().as_slice()
            }
            s => std::slice::from_ref(s),
        };
        top |= statements
            .iter()
            .any(|s| matches!(s, Statement::Return(r) if r.span() == only.span()));
    }
    (returns.next().is_none() && namespaces < 2 && top).then_some(only)
}

fn is_known(t: &TUnion) -> bool {
    t.types.iter().all(|a| {
        !matches!(
            a,
            TAtomic::GenericParameter(_) | TAtomic::Alias(_) | TAtomic::Reference(_)
        )
    })
}

pub(crate) fn type_from_text(ty: &[u8]) -> Option<TUnion> {
    type_from_text_in(ty, None).filter(is_known)
}

/// The type text as Mago reads a PHPDoc type: a class name stays a symbol reference, and `self` and `static` name
/// `class` (`static` marked static) when it is given.
pub(crate) fn type_from_text_in(ty: &[u8], class: Option<&str>) -> Option<TUnion> {
    type_in_scope(ty, &NamespaceScope::default(), class)
}

fn type_in_scope(ty: &[u8], scope: &NamespaceScope, class: Option<&str>) -> Option<TUnion> {
    let arena = LocalArena::new();
    let content = arena.alloc_slice_copy(ty);
    let span = mago_span::Span::new(
        mago_database::file::FileId::zero(),
        mago_span::Position::new(0),
        mago_span::Position::new(ty.len() as u32),
    );
    let parsed = mago_phpdoc_syntax::parser::parse_type(&arena, content, span).ok()?;
    mago_codex::ttype::builder::get_union_from_type(
        &parsed,
        scope,
        &mago_codex::ttype::resolution::TypeResolutionContext::new(),
        class.map(mago_word::word),
    )
    .ok()
}

#[derive(Default)]
struct Returns<'ast, 'arena> {
    returns: Vec<&'ast Return<'arena>>,
    bodies: Vec<mago_span::Span>,
}

impl<'ast, 'arena> MutWalker<'ast, 'arena, ()> for Returns<'ast, 'arena> {
    fn walk_in_return(&mut self, r: &'ast Return<'arena>, (): &mut ()) {
        self.returns.push(r);
    }

    fn walk_in_function(&mut self, f: &'ast Function<'arena>, (): &mut ()) {
        self.bodies.push(f.span());
    }

    fn walk_in_closure(&mut self, f: &'ast Closure<'arena>, (): &mut ()) {
        self.bodies.push(f.span());
    }

    fn walk_in_method(&mut self, m: &'ast Method<'arena>, (): &mut ()) {
        self.bodies.push(m.span());
    }
}

fn is_array(e: &Expression, names: &ResolvedNames, codebase: &CodebaseMetadata) -> IsArray {
    let no = match e {
        Expression::Literal(_) | Expression::CompositeString(_) => true,
        Expression::Binary(b) => b.operator.is_concatenation(),
        Expression::Access(Access::ClassConstant(c)) => {
            matches!(&c.constant, ClassLikeConstantSelector::Identifier(i) if i.value.eq_ignore_ascii_case(b"class"))
        }
        Expression::UnaryPrefix(u) => matches!(
            u.operator,
            UnaryPrefixOperator::StringCast(..)
                | UnaryPrefixOperator::IntCast(..)
                | UnaryPrefixOperator::IntegerCast(..)
                | UnaryPrefixOperator::FloatCast(..)
                | UnaryPrefixOperator::DoubleCast(..)
                | UnaryPrefixOperator::RealCast(..)
                | UnaryPrefixOperator::BoolCast(..)
                | UnaryPrefixOperator::BooleanCast(..)
                | UnaryPrefixOperator::Not(..)
        ),
        Expression::Call(Call::Function(f)) => match f.function {
            Expression::Identifier(id) => {
                let name = names.get(&id.span());
                let short = name.rsplit(|b| *b == b'\\').next().unwrap_or(name);
                if short.eq_ignore_ascii_case(b"env") {
                    f.argument_list
                        .arguments
                        .get(1)
                        .is_none_or(|d| is_array(d.value(), names, codebase) == IsArray::No)
                } else {
                    codebase
                        .get_function(name)
                        .or_else(|| codebase.get_function(short))
                        .and_then(|f| f.return_type_metadata.as_ref())
                        .is_some_and(|t| union_is_array(&t.type_union, false) == IsArray::No)
                }
            }
            _ => false,
        },
        _ => false,
    };
    if no { IsArray::No } else { IsArray::Maybe }
}

pub(crate) fn union_is_array(t: &TUnion, default: bool) -> IsArray {
    let no = !t.types.is_empty()
        && t.types.iter().all(|a| match a {
            TAtomic::Scalar(_)
            | TAtomic::Null
            | TAtomic::Void
            | TAtomic::Never
            | TAtomic::Resource(_)
            | TAtomic::Object(TObject::Enum(_)) => true,
            TAtomic::Object(TObject::Named(n)) => {
                !default || !n.name.as_bytes().eq_ignore_ascii_case(b"closure")
            }
            TAtomic::Callable(TCallable::Signature(s)) if default => s
                .get_return_type()
                .is_some_and(|r| union_is_array(r, false) == IsArray::No),
            TAtomic::Callable(TCallable::Signature(s)) => s.is_closure,
            _ => false,
        });
    if no { IsArray::No } else { IsArray::Maybe }
}

use crate::error::{Context, Result, bail};
use crate::version::is_platform;
use pcre2::bytes::Regex;
use pun_tokens::php_compat::strnatcmp;
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::sync::LazyLock;

pub fn sort_cmp(a: &str, b: &str) -> Ordering {
    let prefix = |name: &str| -> String {
        if !is_platform(name) {
            return format!("5-{name}");
        }
        for (start, group) in [("php", '0'), ("hhvm", '1'), ("ext", '2'), ("lib", '3')] {
            if name.starts_with(start) {
                return format!("{group}-{name}");
            }
        }
        format!("4-{name}")
    };
    strnatcmp(prefix(a).as_bytes(), prefix(b).as_bytes()).cmp(&0)
}

fn parse_json(text: &str) -> Result<Map<String, Value>> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str(text).context("composer.json is not valid JSON")? {
        Value::Object(m) => Ok(m),
        _ => bail!("composer.json must hold an object"),
    }
}

/// Whether PHP decodes the object into a list, which `json_encode` writes as an array.
fn is_list(m: &Map<String, Value>) -> bool {
    m.keys().enumerate().all(|(i, k)| *k == i.to_string())
}

/// `JsonConfigSource::restoreEmptyObjects`: the empty values Composer writes as `{}`, not `[]`.
fn restored(path: &[String]) -> bool {
    const ROOT: [&str; 13] = [
        "require",
        "require-dev",
        "conflict",
        "provide",
        "replace",
        "suggest",
        "config",
        "autoload",
        "autoload-dev",
        "scripts",
        "scripts-descriptions",
        "scripts-aliases",
        "support",
    ];
    const CONFIG: [&str; 10] = [
        "policy",
        "platform",
        "http-basic",
        "bearer",
        "gitlab-token",
        "gitlab-oauth",
        "github-oauth",
        "custom-headers",
        "forgejo-token",
        "preferred-install",
    ];
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    match path[..] {
        [key] => ROOT.contains(&key),
        ["config", key] => CONFIG.contains(&key),
        ["config", "policy", _] | ["autoload" | "autoload-dev", "psr-0" | "psr-4"] => true,
        _ => false,
    }
}

/// What Composer writes when it can't edit in place: the file as `JsonFile::read` decodes it (objects become PHP
/// arrays), after `restoreEmptyObjects`, through `JsonFile::write` with the file's indent, then a newline.
fn write_json(m: Map<String, Value>, indent: &str) -> String {
    fn put(out: &mut String, v: &Value, path: &mut Vec<String>, indent: &str) {
        let items: Vec<(Option<&String>, &Value)> = match v {
            Value::Array(items) => items.iter().map(|v| (None, v)).collect(),
            Value::Object(m) if is_list(m) => m.values().map(|v| (None, v)).collect(),
            Value::Object(m) => m.iter().map(|(k, v)| (Some(k), v)).collect(),
            scalar => return out.push_str(&crate::php::json_pretty(scalar)),
        };
        let object = matches!(v, Value::Object(m) if !is_list(m));
        if items.is_empty() {
            out.push_str(if restored(path) { "{}" } else { "[]" });
            return;
        }
        out.push(if object { '{' } else { '[' });
        for (i, (key, item)) in items.into_iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('\n');
            out.push_str(&indent.repeat(path.len() + 1));
            if let Some(key) = key {
                let _ = write!(out, "{}: ", encode(key));
            }
            path.push(key.map_or_else(|| i.to_string(), String::clone));
            put(out, item, path, indent);
            path.pop();
        }
        out.push('\n');
        out.push_str(&indent.repeat(path.len()));
        out.push(if object { '}' } else { ']' });
    }
    let mut out = String::new();
    put(&mut out, &Value::Object(m), &mut vec![], indent);
    out.push('\n');
    out
}

/// The JSON grammar Composer's `JsonManipulator` matches values with.
const DEFINES: &str = r#"(?(DEFINE)
   (?<number>    -? (?= [1-9]|0(?!\d) ) \d++ (?:\.\d++)? (?:[eE] [+-]?+ \d++)? )
   (?<boolean>   true | false | null )
   (?<string>    " (?:[^"\\]*+ | \\ ["\\bfnrt\/] | \\ u [0-9A-Fa-f]{4} )* " )
   (?<array>     \[  (?:  (?&json) \s*+ (?: , (?&json) \s*+ )*+  )?+  \s*+ \] )
   (?<pair>      \s*+ (?&string) \s*+ : (?&json) \s*+ )
   (?<object>    \{  (?:  (?&pair)  (?: , (?&pair)  )*+  )?+  \s*+ \} )
   (?<json>      \s*+ (?: (?&number) | (?&boolean) | (?&string) | (?&array) | (?&object) ) )
)"#;

/// The members before the one named, as Composer's patterns skip them.
const BEFORE: &str = r"\s*\{\s*(?:(?&string)\s*:\s*(?&json)\s*,\s*)*?";

/// A pattern in `x` mode after [`DEFINES`]; `i` makes it caseless.
fn pattern(body: &str, dotall: bool, caseless: bool) -> Regex {
    pcre2::bytes::RegexBuilder::new()
        .extended(true)
        .dotall(dotall)
        .caseless(caseless)
        .build(&format!("{DEFINES}{body}"))
        .expect("valid pattern")
}

/// `preg_quote`, plus spaces, which `x` mode would drop.
fn quote(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if r".\+*?[^]$(){}=!<>|:-#".contains(c) || c == ' ' {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A package name in a pattern, with `/` also matching JSON's `\/`.
fn quote_name(s: &str) -> String {
    quote(s).replace('/', r"\\?/")
}

fn encode(s: &str) -> String {
    crate::php::json_pretty(&Value::String(s.to_string()))
}

fn group<'t>(c: &pcre2::bytes::Captures<'t>, name: &str) -> &'t str {
    c.name(name).map_or("", |m| {
        std::str::from_utf8(m.as_bytes()).unwrap_or_default()
    })
}

fn is_match(re: &str, s: &str) -> bool {
    Regex::new(re).is_ok_and(|r| r.is_match(s.as_bytes()).unwrap_or(false))
}

/// The pattern `addSubNode` and `removeSubNode` find the `main` node with: `start`, its object as `content`, `end`.
fn node_pattern(main: &str) -> Regex {
    pattern(
        &format!(
            r"^(?P<start> \s* \{{ \s* (?: (?&string) \s* : (?&json) \s* , \s* )*?{}\s*:\s*)(?P<content>(?&object))(?P<end>.*)",
            quote(&encode(main))
        ),
        true,
        false,
    )
}

/// `matchChild`: the pair named `name` in a node's object, with the pairs before it as `prefix`.
fn child_pattern(name: &str) -> Regex {
    let key = quote_name(&encode(name));
    pattern(
        &format!(
            r"^(?P<start>(?P<prefix>\{{ \s* (?: (?!{key}\s*:) (?&string) \s* : (?&json) \s* , \s* )*+) {key}\s*:\s*)(?P<content>(?&json))(?P<end>,?)"
        ),
        false,
        false,
    )
}

/// `name` split at its first `.` under the nodes where Composer reads it as a path.
fn sub_name<'n>(main: &str, name: &'n str) -> (&'n str, Option<&'n str>) {
    match name.split_once('.') {
        Some((name, sub)) if ["config", "extra", "scripts"].contains(&main) => (name, Some(sub)),
        _ => (name, None),
    }
}

/// `array_key_exists` on a decoded node: an object's key, or a list's index.
fn has_key(node: &Value, key: &str) -> bool {
    match node {
        Value::Object(o) => o.contains_key(key),
        Value::Array(a) => key.parse::<usize>().is_ok_and(|i| i < a.len()),
        _ => false,
    }
}

/// `removeKey`: a list is reindexed so it stays a list.
fn remove_key(node: &mut Value, key: &str) {
    match node {
        Value::Object(o) => {
            o.shift_remove(key);
        }
        Value::Array(a) => {
            if let Ok(i) = key.parse::<usize>()
                && i < a.len()
            {
                a.remove(i);
            }
        }
        _ => {}
    }
}

/// Composer's `JsonManipulator`: edits composer.json's text in place, keeping its layout.
struct Manipulator {
    contents: String,
    newline: &'static str,
    indent: String,
}

impl Manipulator {
    /// For text that parses as an object, so it is `{...}` once trimmed, as Composer's constructor requires.
    fn new(text: &str) -> Manipulator {
        let contents = text.trim();
        let contents = if contents.is_empty() { "{}" } else { contents };
        let newline = if contents.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let indent = Regex::new(r#"(?m)^([ \t]+)""#)
            .expect("valid pattern")
            .captures(contents.as_bytes())
            .ok()
            .flatten()
            .map_or("    ".to_string(), |c| {
                String::from_utf8_lossy(&c[1]).into_owned()
            });
        let contents = if contents == "{}" {
            format!("{{{newline}}}")
        } else {
            contents.to_string()
        };
        Manipulator {
            contents,
            newline,
            indent,
        }
    }

    fn decoded(&self) -> Map<String, Value> {
        parse_json(&self.contents).unwrap_or_default()
    }

    fn text(&self) -> String {
        format!("{}{}", self.contents, self.newline)
    }

    /// `format`: an array or object laid out at `depth`, the way Composer writes a node it adds.
    fn format(&self, v: &Value, depth: usize) -> String {
        self.format_as(v, depth, false)
    }

    /// `format` of a value decoded as `json_decode` without `assoc` gives it (`objects`), where every object stays an
    /// object, the empty one too; else as an array decoded with `assoc`, where an object with keys 0..n is a list.
    fn format_as(&self, v: &Value, depth: usize, objects: bool) -> String {
        match v {
            Value::Array(items) => {
                let items: Vec<String> = (items.iter())
                    .map(|i| self.format_as(i, depth + 1, objects))
                    .collect();
                format!("[{}]", items.join(", "))
            }
            Value::Object(m) if objects && m.is_empty() => {
                format!("{{{}{}}}", self.newline, self.indent.repeat(depth + 1))
            }
            Value::Object(m) if !objects && is_list(m) => {
                let items: Vec<String> = (m.values())
                    .map(|i| self.format_as(i, depth + 1, objects))
                    .collect();
                format!("[{}]", items.join(", "))
            }
            Value::Object(m) => {
                let pad = self.indent.repeat(depth + 2);
                let elems: Vec<String> = (m.iter())
                    .map(|(k, v)| {
                        format!(
                            "{pad}{}: {}",
                            encode(k),
                            self.format_as(v, depth + 1, objects)
                        )
                    })
                    .collect();
                let sep = format!(",{}", self.newline);
                format!(
                    "{{{}{}{}{}}}",
                    self.newline,
                    elems.join(&sep),
                    self.newline,
                    self.indent.repeat(depth + 1)
                )
            }
            scalar => crate::php::json_pretty(scalar),
        }
    }

    /// `addLink`.
    fn add_link(&mut self, kind: &str, package: &str, constraint: &str, sort: bool) -> bool {
        if self.decoded().get(kind).is_none_or(Value::is_null) {
            let mut content = Map::new();
            content.insert(package.into(), constraint.into());
            return self.add_main_key(kind, &Value::Object(content));
        }
        let re = pattern(
            &format!(
                r"^(?P<start>{BEFORE})(?P<property>{}\s*:\s*)(?P<value>(?&json))(?P<end>.*)",
                quote(&encode(kind))
            ),
            true,
            false,
        );
        let Ok(Some(m)) = re.captures(self.contents.as_bytes()) else {
            return false;
        };
        let (start, property, end) = (group(&m, "start"), group(&m, "property"), group(&m, "end"));
        let mut links = group(&m, "value").to_string();
        let existing = pattern(
            &format!(r#""(?P<package>{})"(\s*:\s*)(?&json)"#, quote_name(package)),
            false,
            true,
        );
        if let Ok(Some(found)) = existing.captures(links.as_bytes()) {
            let name = group(&found, "package").to_string();
            let each = pattern(
                &format!(r#""{}"(?P<separator>\s*:\s*)(?&json)"#, quote_name(&name)),
                false,
                true,
            );
            let mut out = String::new();
            let mut last = 0;
            for c in each.captures_iter(links.as_bytes()).flatten() {
                let whole = c.get(0).expect("the match");
                out.push_str(&links[last..whole.start()]);
                let _ = write!(
                    out,
                    "{}{}\"{constraint}\"",
                    encode(&name.replace(r"\/", "/")),
                    group(&c, "separator")
                );
                last = whole.end();
            }
            out.push_str(&links[last..]);
            links = out;
        } else {
            let tail = Regex::new(r"(?s)^\s*\{\s*\S+.*?(\s*\}\s*)$")
                .expect("valid pattern")
                .captures(links.as_bytes())
                .ok()
                .flatten()
                .map(|c| String::from_utf8_lossy(&c[1]).into_owned());
            let entry = format!("{}: {}", encode(package), encode(constraint));
            let (nl, pad) = (self.newline, self.indent.repeat(2));
            links = match tail {
                Some(tail) => format!(
                    "{},{nl}{pad}{entry}{tail}",
                    &links[..links.len() - tail.len()]
                ),
                None => format!("{{{nl}{pad}{entry}{nl}{}}}", self.indent),
            };
        }
        if sort {
            // Composer fails with a TypeError where the links no longer decode, as when the constraint holds a `"`.
            let requirements = match serde_json::from_str::<Value>(&links) {
                Ok(Value::Object(m)) => {
                    let mut entries: Vec<(String, Value)> = m.into_iter().collect();
                    entries.sort_by(|a, b| sort_cmp(&a.0, &b.0));
                    Value::Object(entries.into_iter().collect())
                }
                Ok(list) => list,
                Err(_) => return false,
            };
            links = self.format(&requirements, 0);
        }
        self.contents = format!("{start}{property}{links}{end}");
        true
    }

    /// `removeLink`: the entry, then the section when it is left empty.
    fn remove_link(&mut self, kind: &str, package: &str) -> bool {
        let before = self.contents.clone();
        if !self.remove_sub_node(kind, package) {
            return false;
        }
        if before != self.contents {
            self.remove_main_key_if_empty(kind);
        }
        true
    }

    /// `addSubNode`, appending; `objects` formats `value` as `json_decode` without `assoc` gives it.
    fn add_sub_node(&mut self, main: &str, name: &str, value: &Value, objects: bool) -> bool {
        let decoded = self.decoded();
        let (name, sub) = sub_name(main, name);
        let wrap = |value: &Value| match sub {
            Some(sub) => Value::Object(Map::from_iter([(sub.to_string(), value.clone())])),
            None => value.clone(),
        };
        if decoded.get(main).is_none_or(Value::is_null) {
            let content = Map::from_iter([(name.to_string(), wrap(value))]);
            return self.add_main_key(main, &Value::Object(content));
        }
        let Ok(Some(m)) = node_pattern(main).captures(self.contents.as_bytes()) else {
            return false;
        };
        let (start, children, end) = (group(&m, "start"), group(&m, "content"), group(&m, "end"));
        if serde_json::from_str::<Value>(children).is_err() {
            return false;
        }
        let exists =
            (decoded.get(main).and_then(Value::as_object)).is_some_and(|o| o.contains_key(name));
        let children = if exists {
            let Ok(Some(c)) = child_pattern(name).captures(children.as_bytes()) else {
                return false;
            };
            let (whole, content) = (c.get(0).expect("the match").end(), group(&c, "content"));
            let (value, objects) = match sub {
                Some(sub) => {
                    let mut current = match serde_json::from_str(content) {
                        Ok(Value::Object(o)) => o,
                        _ => Map::new(),
                    };
                    current.insert(sub.to_string(), value.clone());
                    (Value::Object(current), true)
                }
                None => (value.clone(), objects),
            };
            format!(
                "{}{}{}{}",
                group(&c, "start"),
                self.format_as(&value, 1, objects),
                group(&c, "end"),
                &children[whole..]
            )
        } else {
            let re = Regex::new(
                r"(?s)^\{(?P<leadingspace>\s*?)(?P<content>\S+.*?)?(?P<trailingspace>\s*)\}$",
            )
            .expect("valid pattern");
            let Ok(Some(c)) = re.captures(children.as_bytes()) else {
                return false;
            };
            let space = group(&c, "trailingspace");
            let entry = format!(
                "{}{}{}: {}{space}}}",
                self.newline,
                self.indent.repeat(2),
                encode(name),
                self.format_as(&wrap(value), 1, objects)
            );
            if c.name("content").is_some() {
                format!("{},{entry}", &children[..children.len() - space.len() - 1])
            } else {
                format!("{{{entry}")
            }
        };
        self.contents = format!("{start}{children}{end}");
        true
    }

    /// `removeSubNode`; under `config`, `extra` and `scripts`, `a.b` names `b` inside `a`.
    fn remove_sub_node(&mut self, main: &str, name: &str) -> bool {
        let decoded = self.decoded();
        let node = decoded.get(main);
        // PHP's `empty()`.
        let empty = match node {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => !b,
            Some(Value::Number(n)) => n.as_f64() == Some(0.0),
            Some(Value::String(s)) => s.is_empty() || s == "0",
            Some(Value::Array(a)) => a.is_empty(),
            Some(Value::Object(o)) => o.is_empty(),
        };
        if empty {
            return true;
        }
        let Ok(Some(m)) = node_pattern(main).captures(self.contents.as_bytes()) else {
            return false;
        };
        let (start, children, end) = (group(&m, "start"), group(&m, "content"), group(&m, "end"));
        let (name, sub) = sub_name(main, name);
        let Some(child) = node.and_then(Value::as_object).and_then(|o| o.get(name)) else {
            return true;
        };
        if let Some(sub) = sub
            && !has_key(child, sub)
        {
            return true;
        }
        let Ok(Some(c)) = child_pattern(name).captures(children.as_bytes()) else {
            return false;
        };
        let (prefix, tail) = (group(&c, "prefix"), group(&c, "end"));
        let rest = &children[c.get(0).expect("the match").end() - tail.len()..];
        let clean = if is_match(r",\s*$", prefix) {
            let p = Regex::new(r",\s*$").expect("valid pattern");
            let cut = p
                .find(prefix.as_bytes())
                .ok()
                .flatten()
                .map_or(prefix.len(), |m| m.start());
            format!("{}{rest}", &prefix[..cut])
        } else {
            let lead = Regex::new(r"^\s*,?\s*").expect("valid pattern");
            let cut = lead
                .find(rest.as_bytes())
                .ok()
                .flatten()
                .map_or(0, |m| m.end());
            format!("{prefix}{}", &rest[cut..])
        };
        let nothing_left = Regex::new(r"(?s)^\{\s*?(?P<content>\S+.*?)?(?P<trailingspace>\s*)\}$")
            .expect("valid pattern")
            .captures(clean.as_bytes())
            .ok()
            .flatten()
            .is_some_and(|c| c.name("content").is_none());
        // Without `assoc`, as Composer decodes the node to take the sub key out.
        let without_sub = |sub: &str| {
            let mut node = match serde_json::from_str(children) {
                Ok(Value::Object(o)) => o,
                _ => Map::new(),
            };
            if let Some(child) = node.get_mut(name) {
                remove_key(child, sub);
            }
            node
        };
        if nothing_left {
            let rest = sub.map(|sub| without_sub(sub).shift_remove(name).unwrap_or_default());
            let name = name.to_string();
            self.contents = format!("{start}{{{}{}}}{end}", self.newline, self.indent);
            if let Some(rest) = rest {
                self.add_sub_node(main, &name, &rest, true);
            }
            return true;
        }
        let clean = match sub {
            Some(sub) => self.format_as(&Value::Object(without_sub(sub)), 0, true),
            None => clean,
        };
        self.contents = format!("{start}{clean}{end}");
        true
    }

    /// `addMainKey`.
    fn add_main_key(&mut self, key: &str, content: &Value) -> bool {
        let content = self.format(content, 0);
        let re = pattern(
            &format!(
                r"^(?P<start>{BEFORE})(?P<key>{}\s*:\s*(?&json))(?P<end>.*)",
                quote(&encode(key))
            ),
            true,
            false,
        );
        if self.decoded().contains_key(key)
            && let Ok(Some(m)) = re.captures(self.contents.as_bytes())
        {
            self.contents = format!(
                "{}{}: {content}{}",
                group(&m, "start"),
                encode(key),
                group(&m, "end")
            );
            return true;
        }
        let (nl, indent) = (self.newline, &self.indent);
        let entry = format!("{indent}{}: {content}{nl}}}", encode(key));
        let tail = Regex::new(r"[^{\s](\s*)\}$")
            .expect("valid pattern")
            .captures(self.contents.as_bytes())
            .ok()
            .flatten()
            .map(|c| c[1].len());
        self.contents = match tail {
            Some(n) => format!(
                "{},{nl}{entry}",
                &self.contents[..self.contents.len() - n - 1]
            ),
            None => format!("{}{entry}", &self.contents[..self.contents.len() - 1]),
        };
        true
    }

    /// `removeMainKeyIfEmpty`, called only after `removeSubNode` edited the key, so its value is an object.
    fn remove_main_key_if_empty(&mut self, key: &str) {
        if matches!(self.decoded().get(key), Some(Value::Object(o)) if o.is_empty()) {
            self.remove_main_key(key);
        }
    }

    /// `removeMainKey` for a key `removeSubNode` just matched with a stricter pattern, so this one matches too.
    fn remove_main_key(&mut self, key: &str) {
        let re = pattern(
            &format!(
                r"^(?P<start>{BEFORE})(?P<removal>{}\s*:\s*(?&json))\s*,?\s*(?P<end>.*)",
                quote(&encode(key))
            ),
            true,
            false,
        );
        let m = (re.captures(self.contents.as_bytes()).ok().flatten())
            .expect("removeSubNode matched the key");
        let (mut start, end) = (group(&m, "start").to_string(), group(&m, "end"));
        if is_match(r",\s*$", &start) && end == "}" {
            let comma = start.rfind(',').expect("a comma");
            start = format!("{}{}", &start[..comma], &start[comma + 1..]);
            let chars: Vec<char> = self.indent.chars().collect();
            start = start.trim_end_matches(chars.as_slice()).to_string();
        }
        self.contents = format!("{start}{end}");
        if is_match(r"^\{\s*\}\s*$", &self.contents) {
            self.contents = "{\n}".into();
        }
    }
}

/// composer.json's text with `name` set to `constraint` in `section` and taken out of `other`, as `composer
/// require` edits it: in place, keeping the file's layout, or rewritten when the file is laid out in a way
/// Composer's patterns don't follow.
pub fn json_set(
    text: &str,
    section: &str,
    other: &str,
    name: &str,
    constraint: &str,
    sort: bool,
) -> Result<String> {
    let mut m = parse_json(text)?;
    let mut edit = Manipulator::new(text);
    if edit.add_link(section, name, constraint, sort) && edit.remove_link(other, name) {
        return Ok(edit.text());
    }
    let links = m
        .entry(section)
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(links) = links else {
        bail!("composer.json: {section} must be an object");
    };
    links.insert(name.to_string(), constraint.into());
    if let Some(Value::Object(o)) = m.get_mut(other) {
        o.shift_remove(name);
        if o.is_empty() {
            m.shift_remove(other);
        }
    }
    Ok(write_json(m, &edit.indent))
}

/// composer.json's text without `name` in `section` (and without `section` when that empties it), as
/// `composer remove` edits it.
pub fn json_remove(text: &str, section: &str, name: &str) -> Result<String> {
    let mut m = parse_json(text)?;
    let mut edit = Manipulator::new(text);
    if edit.remove_link(section, name) {
        return Ok(edit.text());
    }
    if let Some(Value::Object(o)) = m.get_mut(section) {
        o.shift_remove(name);
        if o.is_empty() {
            m.shift_remove(section);
        }
    }
    Ok(write_json(m, &edit.indent))
}

/// auth.json's text with `kind.host` set to `value`, as `composer config <kind>.<host>` writes it.
pub fn auth_set(text: &str, kind: &str, host: &str, value: &Value) -> Result<String> {
    let mut m = parse_json(text)?;
    let mut edit = Manipulator::new(text);
    if edit.add_sub_node(kind, host, value, false) {
        return Ok(edit.text());
    }
    let node = m.entry(kind).or_insert_with(|| Value::Object(Map::new()));
    if !node.is_object() {
        *node = Value::Object(Map::new());
    }
    if let Value::Object(o) = node {
        o.insert(host.to_string(), value.clone());
    }
    Ok(write_json(m, &edit.indent))
}

/// auth.json's text without `kind.host`, as `composer config --unset <kind>.<host>` writes it.
pub fn auth_remove(text: &str, kind: &str, host: &str) -> Result<String> {
    let mut m = parse_json(text)?;
    let mut edit = Manipulator::new(text);
    if edit.remove_sub_node(kind, host) {
        return Ok(edit.text());
    }
    if let Some(Value::Object(o)) = m.get_mut(kind) {
        o.shift_remove(host);
    }
    Ok(write_json(m, &edit.indent))
}

/// composer.json's (or config.json's) text without `config.<kind>.<host>`, which `composer config` takes out
/// whenever it writes or unsets that credential in auth.json.
pub fn config_remove(text: &str, kind: &str, host: &str) -> Result<String> {
    let mut m = parse_json(text)?;
    let mut edit = Manipulator::new(text);
    if edit.remove_sub_node("config", &format!("{kind}.{host}")) {
        return Ok(edit.text());
    }
    if let Some(Value::Object(o)) = (m.get_mut("config")).and_then(|c| c.get_mut(kind)) {
        o.shift_remove(host);
    }
    Ok(write_json(m, &edit.indent))
}

pub fn name_version_pairs(args: &[String]) -> Vec<(String, Option<String>)> {
    static SEPARATOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^([^=: ]+)[=: ](.*)$").expect("valid pattern"));
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?<=[a-z0-9_/-])\*|\*(?=[a-z0-9_/-])").expect("valid pattern")
    });
    let mut out = vec![];
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].trim();
        let mut pair = match SEPARATOR.captures(arg.as_bytes()).ok().flatten() {
            Some(c) => format!(
                "{} {}",
                String::from_utf8_lossy(&c[1]),
                String::from_utf8_lossy(&c[2])
            ),
            None => arg.to_string(),
        };
        if !pair.contains(' ')
            && let Some(next) = args.get(i + 1)
            && !next.contains('/')
            && !PATTERN.is_match(next.as_bytes()).unwrap_or(false)
            && !is_platform(next)
        {
            pair = format!("{pair} {next}");
            i += 1;
        }
        match pair.split_once(' ') {
            Some((name, version)) if !name.is_empty() => {
                out.push((name.to_string(), Some(version.to_string())));
            }
            _ => out.push((pair, None)),
        }
        i += 1;
    }
    out
}

/// One interval of versions: its lower and its upper end, each `(version, inclusive)`.
type Interval = ((String, bool), (String, bool));

/// `Intervals::get` without the branch names: the versions `c` matches, as sorted, merged intervals.
fn intervals(c: &crate::constraint::Constraint) -> Vec<Interval> {
    use crate::constraint::{Constraint, Op};
    let zero = || ("0.0.0.0-dev".to_string(), true);
    let inf = || ("9223372036854775807.0.0.0".to_string(), false);
    let list = match c {
        Constraint::Single(op, v) if !v.starts_with("dev-") => {
            let at = |inclusive| (v.clone(), inclusive);
            match op {
                Op::Eq => vec![(at(true), at(true))],
                Op::Lt => vec![(zero(), at(false))],
                Op::Le => vec![(zero(), at(true))],
                Op::Gt => vec![(at(false), inf())],
                Op::Ge => vec![(at(true), inf())],
                Op::Ne => vec![(zero(), at(false)), (at(false), inf())],
            }
        }
        Constraint::Any | Constraint::Single(..) => vec![(zero(), inf())],
        Constraint::Multi(items, false) => items.iter().flat_map(intervals).collect(),
        Constraint::Multi(items, true) => {
            let mut acc = vec![(zero(), inf())];
            for item in items {
                let next = intervals(item);
                acc = (acc.iter())
                    .flat_map(|a| next.iter().map(move |b| intersect(a, b)))
                    .flatten()
                    .collect();
            }
            acc
        }
    };
    merge(list)
}

/// Whether lower end `a` starts after lower end `b`.
fn starts_after(a: &(String, bool), b: &(String, bool)) -> bool {
    match crate::version::compare(&a.0, &b.0) {
        0 => !a.1 && b.1,
        c => c > 0,
    }
}

/// Whether upper end `a` ends before upper end `b`.
fn ends_before(a: &(String, bool), b: &(String, bool)) -> bool {
    match crate::version::compare(&a.0, &b.0) {
        0 => !a.1 && b.1,
        c => c < 0,
    }
}

fn intersect(a: &Interval, b: &Interval) -> Option<Interval> {
    let low = if starts_after(&b.0, &a.0) { &b.0 } else { &a.0 };
    let high = if ends_before(&b.1, &a.1) { &b.1 } else { &a.1 };
    match crate::version::compare(&low.0, &high.0) {
        c if c > 0 => None,
        0 if !(low.1 && high.1) => None,
        _ => Some((low.clone(), high.clone())),
    }
}

fn merge(mut list: Vec<Interval>) -> Vec<Interval> {
    list.sort_by(|a, b| {
        if starts_after(&a.0, &b.0) {
            Ordering::Greater
        } else if starts_after(&b.0, &a.0) {
            Ordering::Less
        } else {
            Ordering::Equal
        }
    });
    let mut out: Vec<Interval> = vec![];
    for i in list {
        if let Some(last) = out.last_mut() {
            let touches = match crate::version::compare(&i.0.0, &last.1.0) {
                0 => i.0.1 || last.1.1,
                c => c < 0,
            };
            if touches {
                if ends_before(&last.1, &i.1) {
                    last.1 = i.1;
                }
                continue;
            }
        }
        out.push(i);
    }
    out
}

fn same_versions(a: &crate::constraint::Constraint, b: &crate::constraint::Constraint) -> bool {
    let (a, b) = (intervals(a), intervals(b));
    let end = |x: &(String, bool), y: &(String, bool)| {
        crate::version::compare(&x.0, &y.0) == 0 && x.1 == y.1
    };
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(x, y)| end(&x.0, &y.0) && end(&x.1, &y.1))
}

/// Whether `c` names a branch (`Intervals::get`'s branch names).
fn has_branch(c: &crate::constraint::Constraint) -> bool {
    use crate::constraint::Constraint;
    match c {
        Constraint::Single(_, v) => v.starts_with("dev-"),
        Constraint::Multi(items, _) => items.iter().any(has_branch),
        Constraint::Any => false,
    }
}

/// `VersionBumper::bumpRequirement`: `constraint` with its lower bound raised to `package`'s version (a locked
/// package's JSON), such as `^1.0` and 1.2.1 to `^1.2.1`; the constraint itself when it can't be bumped.
pub fn bump_requirement(constraint: &str, package: &Map<String, Value>) -> Result<String> {
    use crate::constraint::{Constraint, parse};
    use crate::version::{branch_alias, normalize};
    static MAJOR: LazyLock<Regex> =
        LazyLock::new(|| crate::version::re(r"^([1-9][0-9]*|0\.\d+).*"));
    static SUFFIX: LazyLock<Regex> =
        LazyLock::new(|| crate::version::re(r"(?:\.(?:0|9999999))+(-dev)?$"));
    static SIMPLE: LazyLock<Regex> = LazyLock::new(|| crate::version::re(r"^\^\d+(\.\d+)*$"));
    let keep = || Ok(constraint.to_string());
    if constraint.starts_with("dev-") {
        return keep();
    }
    let pretty = package.get("version").and_then(Value::as_str).unwrap_or("");
    let mut version = normalize(pretty).unwrap_or_else(|_| pretty.to_string());
    if version.starts_with("dev-") {
        match branch_alias(package) {
            Some((alias, _)) if alias != "9999999-dev" => version = alias,
            _ => return keep(),
        }
    }
    let parsed = parse(constraint)?;
    if has_branch(&parsed) {
        return keep();
    }
    let replace = |re: &Regex, with_group: bool| -> String {
        match re.captures(version.as_bytes()).ok().flatten() {
            Some(c) => {
                let m = c.get(0).expect("the match");
                let kept = if with_group {
                    crate::version::group(&c, 1).to_string()
                } else {
                    String::new()
                };
                format!("{}{kept}{}", &version[..m.start()], &version[m.end()..])
            }
            None => version.clone(),
        }
    };
    let major = replace(&MAJOR, true);
    let without_suffix = replace(&SUFFIX, false);
    let new_pretty = format!("^{without_suffix}");
    if !SIMPLE.is_match(new_pretty.as_bytes()).unwrap_or(false) {
        return keep();
    }
    // `major` goes into the pattern unescaped, as Composer's does.
    let pattern = crate::version::re(&format!(
        r"(?<=,| |\||^)(?P<c>\^v?{major}(?:\.\d+)*|~v?{major}(?:\.\d+){{1,3}}|v?{major}(?:\.[*x])+|>=v?\d+(?:\.\d+)*|\*)(?=,|$| |\||@)"
    ));
    let found: Vec<(usize, String)> = (pattern.captures_iter(constraint.as_bytes()).flatten())
        .filter_map(|c| {
            let m = c.name("c")?;
            Some((m.start(), constraint[m.start()..m.end()].to_string()))
        })
        .collect();
    if found.is_empty() {
        return keep();
    }
    let mut modified = constraint.to_string();
    for (at, m) in found.iter().rev() {
        if m.starts_with(">=") {
            let start = constraint[..*at].rfind('|').map_or(0, |i| i + 1);
            let end = constraint[*at..]
                .find('|')
                .map_or(constraint.len(), |i| at + i);
            let part = constraint[start..end].trim();
            if !parse(part)?.matches(&Constraint::exact(&version)) {
                continue;
            }
        }
        let dots = m.matches('.').count();
        let suffix = if dots == 2 && without_suffix.matches('.').count() == 1 {
            ".0"
        } else {
            ""
        };
        let replacement = if m.starts_with('~') && dots != 1 {
            let mut bits: Vec<&str> = without_suffix.split('.').collect();
            bits.resize(bits.len().max(dots + 1), "0");
            format!("~{}", bits[..=dots].join("."))
        } else if m == "*" || m.starts_with(">=") {
            format!(">={without_suffix}{suffix}")
        } else {
            format!("{new_pretty}{suffix}")
        };
        modified.replace_range(*at..at + m.len(), &replacement);
    }
    if same_versions(&parse(&modified)?, &parsed) {
        return keep();
    }
    Ok(modified)
}

/// Which requirements `bump` raises: `bump-after-update`'s `dev` (require-dev only), `no-dev` (require only), or
/// both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BumpScope {
    All,
    DevOnly,
    NoDevOnly,
}

impl BumpScope {
    /// The scope `config.bump-after-update` (or `--bump-after-update`'s value) asks for; `None` when it is off.
    pub fn from_config(value: Option<&Value>) -> Option<BumpScope> {
        match value? {
            Value::Bool(false) | Value::Null => None,
            Value::String(s) if s == "dev" => Some(BumpScope::DevOnly),
            Value::String(s) if s == "no-dev" => Some(BumpScope::NoDevOnly),
            Value::String(s) if s.is_empty() || s == "false" => None,
            _ => Some(BumpScope::All),
        }
    }
}

/// `BumpCommand::doBump`: composer.json's `text` with each requirement in `scope` raised to the locked version of
/// its package (`lock`, dev packages included), for the packages `filter` names (all when empty); and how many
/// constraints changed. Platform requirements, and packages the lock doesn't hold by name, are left alone.
pub fn bump(
    text: &str,
    lock: &crate::lock::Lock,
    scope: BumpScope,
    filter: &[String],
) -> Result<(String, usize)> {
    let manifest = parse_json(text)?;
    let filter: Vec<String> = (filter.iter())
        .map(|f| {
            let end = f.find([':', '=', ' ']).unwrap_or(f.len());
            f[..end].to_ascii_lowercase()
        })
        .collect();
    let sections: &[&str] = match scope {
        BumpScope::All => &["require", "require-dev"],
        BumpScope::DevOnly => &["require-dev"],
        BumpScope::NoDevOnly => &["require"],
    };
    let mut updates = vec![];
    for section in sections {
        let links = manifest.get(*section).and_then(Value::as_object);
        for (name, constraint) in links.into_iter().flatten() {
            let lower = name.to_ascii_lowercase();
            let Some(constraint) = constraint.as_str() else {
                continue;
            };
            if is_platform(&lower)
                || !(filter.is_empty()
                    || filter
                        .iter()
                        .any(|f| crate::version::name_matches(f, &lower)))
            {
                continue;
            }
            let Some(package) = lock.all().find(|p| p.name() == lower) else {
                continue;
            };
            let bumped = bump_requirement(constraint, &package.0)?;
            if bumped != constraint {
                updates.push((*section, name.clone(), bumped));
            }
        }
    }
    let mut out = text.to_string();
    for (section, name, constraint) in &updates {
        out = json_set(&out, section, "", name, constraint, false)?;
    }
    Ok((out, updates.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Composer 2.11.2's `VersionBumperTest::provideBumpRequirementTests`: (requirement, installed version,
    /// expected, branch alias of the installed version or "").
    #[test]
    fn bump_requirement_matches_composer() {
        for (requirement, version, want, alias) in [
            ("^1.0", "1.2.1", "^1.2.1", ""),                 // upgrade caret
            ("^v1.0", "1.2.1", "^1.2.1", ""),                // upgrade caret with v
            ("^1.0", "1.0.0", "^1.0", ""),                   // skip trailing .0s
            ("^1.2", "1.2.0", "^1.2", ""),                   // skip trailing .0s/2
            ("^1.0.0", "1.2.0", "^1.2.0", ""), // preserve major.minor.patch format when installed minor is 0
            ("^1.0.0", "1.2.1", "^1.2.1", ""), // preserve major.minor.patch format when installed minor is 1
            ("^1.2 || ^2.3", "1.3.2", "^1.3.2 || ^2.3", ""), // preserve multi constraints
            ("^1.2 || ^2.3", "2.4.0", "^1.2 || ^2.4", ""), // preserve multi constraints/2
            ("^1.2 || ^2.3 || ^2", "2.4.0", "^1.2 || ^2.4 || ^2.4", ""), // preserve multi constraints/3
            (
                "^1.2 || ^2.3.3 || ^2",
                "2.4.0",
                "^1.2 || ^2.4.0 || ^2.4",
                "",
            ), // preserve multi constraints/4
            ("^3@dev", "3.2.x-dev", "^3.2@dev", ""),                     // @dev is preserved
            ("~2", "2.1-beta.1", "~2", ""), // non-stable versions abort upgrades
            ("dev-main", "dev-foo", "dev-main", ""), // dev reqs are skipped
            ("^3.2", "dev-main", "^3.2", ""), // dev version does not upgrade
            ("^3.2", "dev-main", "^3.3", "3.3.x-dev"), // upgrade dev version if aliased
            ("2.*", "2.4.0", "^2.4", ""),   // upgrade major wildcard to caret
            ("v2.*", "2.4.0", "^2.4", ""),  // upgrade major wildcard to caret with v
            ("2.x", "2.4.0", "^2.4", ""),   // upgrade major wildcard as x to caret
            ("2.x.x", "2.4.0", "^2.4.0", ""), // upgrade major wildcard as x to caret/2
            ("2.4.*", "2.4.3", "2.4.*", ""), // leave minor wildcard alone
            ("2.4.3.*", "2.4.3.2", "2.4.3.*", ""), // leave patch wildcard alone
            ("~2", "2.4.3", "~2", ""),      // leave single tilde alone
            ("~2.2", "2.4.3", "^2.4.3", ""), // upgrade tilde to caret when compatible
            ("~2.2.3", "2.2.6.2", "~2.2.6", ""), // upgrade patch-only-tilde, longer version
            ("~2.2.3", "2.2.6", "~2.2.6", ""), // upgrade patch-only-tilde
            ("~2.0.0", "2.0.0", "~2.0.0", ""), // upgrade patch-only-tilde, also .0s
            ("~2025.1.561", "2025.1.583", "~2025.1.583", ""), // upgrade patch-only-tilde - with year based versions
            ("~2.2.3.1", "2.2.4", "~2.2.4.0", ""),            // upgrade 4 bits tilde
            ("~2.2.3.1", "2.2.4.0", "~2.2.4.0", ""),          // upgrade 4 bits tilde/2
            ("~2.2.3.1", "2.2.4.5", "~2.2.4.5", ""),          // upgrade 4 bits tilde/3
            (">=3.0", "3.4.5", ">=3.4.5", ""),                // upgrade bigger-or-eq to latest
            (">=v3.0", "3.4.5", ">=3.4.5", ""), // upgrade bigger-or-eq to latest with v
            (">=10.0", "10.5.2", ">=10.5.2", ""), // upgrade bigger-or-eq with a multi-digit major
            ("^9.0 || >=10", "12.1.3", "^9.0 || >=12.1.3", ""), // upgrade bigger-or-eq with a multi-digit major in an or-constraint
            (">=2025.1", "2025.3.0", ">=2025.3", ""), // upgrade bigger-or-eq with a calendar version
            ("^8.5 || >=10", "8.5.30", "^8.5.30 || >=10", ""), // leave a bigger-or-eq above the installed version untouched
            ("^1.0 || >=3", "1.5.0", "^1.5 || >=3", ""), // leave a single-digit bigger-or-eq above the installed version untouched
            (">=3.2", "dev-main", ">=3.3", "3.3.x-dev"), // upgrade bigger-or-eq on a dev version if aliased
            (
                ">=10.0 <11.0 || >=12.0",
                "12.1.0",
                ">=10.0 <11.0 || >=12.1",
                "",
            ), // leave a bigger-or-eq below the installed version in another range untouched
            (">=2.0 <3.0 || >=5.0", "5.1.0", ">=2.0 <3.0 || >=5.1", ""), // leave a single-digit bigger-or-eq below the installed version in another range untouched
            (">=10.0 <11", "10.5.2", ">=10.5.2 <11", ""), // upgrade bigger-or-eq with a multi-digit major and an upper bound
            (">=10.0,<11", "10.5.2", ">=10.5.2,<11", ""), // upgrade bigger-or-eq with a multi-digit major and a comma upper bound
            (">=10.0@dev", "10.5.2", ">=10.5.2@dev", ""), // upgrade bigger-or-eq with a multi-digit major and a stability flag
            ("^10.0 || >=11", "10.5.0", "^10.5 || >=11", ""), // upgrade caret and leave a bigger-or-eq above the installed version untouched
            (">=10.0 <11|>=12", "12.1.0", ">=10.0 <11|>=12.1", ""), // upgrade bigger-or-eq in a single-pipe or-constraint
            (">2.2.3", "2.2.6", ">2.2.3", ""),                      // leave bigger-than untouched
            ("^0.3 || ^0.4", "0.4.3", "^0.3 || ^0.4.3", ""),        // skip pre-stable releases
            ("*", "1.2.3", ">=1.2.3", ""), // upgrade full wildcard to bigger-or-eq
        ] {
            let mut package = json!({"name": "foo/bar", "version": version});
            if !alias.is_empty() {
                package["extra"] = json!({"branch-alias": {version: alias}});
            }
            let got = bump_requirement(requirement, package.as_object().unwrap()).unwrap();
            assert_eq!(got, want, "{requirement} with {version}");
        }
    }

    /// `doBump` raises only the sections in scope and the packages named, leaves platform requirements and
    /// packages the lock lacks, and keeps the file's layout.
    #[test]
    fn bump_edits_composer_json_in_scope() {
        let lock = crate::lock::Lock::from_composer_lock(
            r#"{"content-hash": "x", "packages": [{"name": "a/a", "version": "1.2.3"}, {"name": "b/b", "version": "2.4.0"}], "packages-dev": [{"name": "d/d", "version": "3.1.0"}]}"#,
        )
        .unwrap();
        let text = "{\n    \"require\": {\n        \"php\": \">=8.0\",\n        \"a/a\": \"^1.0\",\n        \"b/b\": \"^2.0\",\n        \"c/c\": \"^1.0\"\n    },\n    \"require-dev\": {\n        \"d/d\": \"^3.0\"\n    }\n}\n";
        let (all, n) = bump(text, &lock, BumpScope::All, &[]).unwrap();
        assert_eq!(n, 3);
        assert_eq!(
            all,
            text.replace("^1.0\",\n        \"b", "^1.2.3\",\n        \"b")
                .replace("^2.0", "^2.4")
                .replace("^3.0", "^3.1")
        );
        let (dev, n) = bump(text, &lock, BumpScope::DevOnly, &[]).unwrap();
        assert_eq!((dev, n), (text.replace("^3.0", "^3.1"), 1));
        let (named, n) = bump(text, &lock, BumpScope::NoDevOnly, &["B/B:^2.4".into()]).unwrap();
        assert_eq!((named, n), (text.replace("^2.0", "^2.4"), 1));
        assert_eq!(
            [
                None,
                Some(json!(false)),
                Some(json!(true)),
                Some(json!("dev")),
                Some(json!("no-dev"))
            ]
            .map(|v| BumpScope::from_config(v.as_ref())),
            [
                None,
                None,
                Some(BumpScope::All),
                Some(BumpScope::DevOnly),
                Some(BumpScope::NoDevOnly)
            ]
        );
    }

    #[test]
    fn sorts_as_composer() {
        let mut names = vec![
            "laravel/framework",
            "ext-mbstring",
            "lib-icu",
            "composer-plugin-api",
            "php",
            "acme/pkg10",
            "acme/pkg9",
            "ext-intl",
            "hhvm",
        ];
        names.sort_by(|a, b| sort_cmp(a, b));
        assert_eq!(
            names,
            [
                "php",
                "hhvm",
                "ext-intl",
                "ext-mbstring",
                "lib-icu",
                "composer-plugin-api",
                "acme/pkg9",
                "acme/pkg10",
                "laravel/framework"
            ]
        );
    }

    #[test]
    fn pairs_names_and_versions_as_composer() {
        let args: Vec<String> = [
            "a/b:^1.0", "c/d", "^2", "e/f", "g/h", "ext-intl", "i/j=1.0", "k/l 2.0", "m/n", "o/*",
            "p/q", "*", "r/s",
        ]
        .map(String::from)
        .to_vec();
        let v = |s: &str| Some(s.to_string());
        assert_eq!(
            name_version_pairs(&args),
            [
                ("a/b".into(), v("^1.0")),
                ("c/d".into(), v("^2")),
                ("e/f".into(), None),
                ("g/h".into(), None),
                ("ext-intl".into(), None),
                ("i/j".into(), v("1.0")),
                ("k/l".into(), v("2.0")),
                ("m/n".into(), None),
                ("o/*".into(), None),
                ("p/q".into(), v("*")),
                ("r/s".into(), None),
            ]
        );
    }

    /// `JsonManipulator` cases: `linkProvider`, `providerAddLinkAndSortPackages` and `provideRemoveLink` from
    /// Composer 2.11.2's `JsonManipulatorTest`, then what Composer 2.11.2's manipulator returns for the rest.
    #[test]
    fn manipulates_as_composer() {
        type Edit = fn(&mut Manipulator) -> bool;
        let unsorted = "{\n    \"require\": {\n        \"vendor/baz\": \"qux\"\n    }\n}";
        let cases: [(&str, Edit, bool, &str); 11] = [
            (
                "{\n    \"require\": {\n    }\n}",
                |m| m.add_link("require", "vendor/baz", "qux", false),
                true,
                "{\n    \"require\": {\n        \"vendor/baz\": \"qux\"\n    }\n}\n",
            ),
            (
                unsorted,
                |m| m.add_link("require", "foo", "bar", true),
                true,
                "{\n    \"require\": {\n        \"foo\": \"bar\",\n        \"vendor/baz\": \"qux\"\n    }\n}\n",
            ),
            (
                unsorted,
                |m| m.add_link("require", "foo", "bar", false),
                true,
                "{\n    \"require\": {\n        \"vendor/baz\": \"qux\",\n        \"foo\": \"bar\"\n    }\n}\n",
            ),
            (
                "{\n    \"require\": {\n        \"foo\": \"baz\",\n        \"ext-10gd\": \"*\",\n        \"ext-2mcrypt\": \"*\",\n        \"lib-foo\": \"*\",\n        \"hhvm\": \"*\",\n        \"php\": \">=5.5\"\n    }\n}",
                |m| m.add_link("require", "igorw/retry", "*", true),
                true,
                "{\n    \"require\": {\n        \"php\": \">=5.5\",\n        \"hhvm\": \"*\",\n        \"ext-2mcrypt\": \"*\",\n        \"ext-10gd\": \"*\",\n        \"lib-foo\": \"*\",\n        \"foo\": \"baz\",\n        \"igorw/retry\": \"*\"\n    }\n}\n",
            ),
            (
                "{\n    \"require\": {\n        \"foo/bar\": \"^1\"\n    },\n    \"require-dev\": {\n        \"baz/qux\": \"^1\"\n    }\n}",
                |m| m.remove_link("require-dev", "baz/qux"),
                true,
                "{\n    \"require\": {\n        \"foo/bar\": \"^1\"\n    }\n}\n",
            ),
            (
                "{\n    \"require-dev\": {\n        \"baz/qux\": \"^1\",\n        \"foo/bar\": \"^1\"\n    }\n}",
                |m| m.remove_link("require-dev", "baz/qux"),
                true,
                "{\n    \"require-dev\": {\n        \"foo/bar\": \"^1\"\n    }\n}\n",
            ),
            (
                "{\n    \"require\": {\n        \"foo/bar\": \"^1\"\n    },\n    \"require-dev\": {\n    }\n}",
                |m| m.remove_link("require-dev", "baz/qux"),
                true,
                "{\n    \"require\": {\n        \"foo/bar\": \"^1\"\n    },\n    \"require-dev\": {\n    }\n}\n",
            ),
            // A null section is `isset`-absent, so Composer sets it as a new key, in its own layout.
            (
                "{\n    \"name\": \"foo/bar\",\n    \"require\" :  null\n}",
                |m| m.add_link("require", "foo/baz", "^1", true),
                true,
                "{\n    \"name\": \"foo/bar\",\n    \"require\": {\n        \"foo/baz\": \"^1\"\n    }\n}\n",
            ),
            // Sorting re-lays the links out with `format`, which writes every decoded array inline.
            (
                "{\n    \"require\": {\n        \"b/b\": [],\n        \"a/a\": [1, {\"0\": 2}, {\"k\": [3]}],\n        \"c/c\": {\"x\": {}}\n    }\n}",
                |m| m.add_link("require", "php", "^8.4", true),
                true,
                "{\n    \"require\": {\n        \"php\": \"^8.4\",\n        \"a/a\": [1, [2], {\n                \"k\": [3]\n            }],\n        \"b/b\": [],\n        \"c/c\": {\n            \"x\": []\n        }\n    }\n}\n",
            ),
            (
                "{\n    \"require\": [{\"a/b\": \"1\"}]\n}",
                |m| m.add_link("require", "a/b", "2", true),
                true,
                "{\n    \"require\": [{\n            \"a/b\": \"2\"\n        }]\n}\n",
            ),
            // The constraint goes in unescaped, so the links no longer decode: Composer throws a TypeError.
            (
                "{\n    \"require\": {\n        \"a/b\": \"1\"\n    }\n}",
                |m| m.add_link("require", "a/b", "2\"", true),
                false,
                "",
            ),
        ];
        for (text, edit, ok, expected) in cases {
            let mut m = Manipulator::new(text);
            assert_eq!(edit(&mut m), ok, "{text}");
            if ok {
                assert_eq!(m.text(), expected, "{text}");
            }
        }
        // `removeSubNode` on a section PHP's `empty()` holds empty leaves the file as it is and succeeds;
        // any other value that isn't an object can't be matched.
        for (value, ok) in [
            ("[]", true),
            ("\"0\"", true),
            ("\"\"", true),
            ("0", true),
            ("0.0", true),
            ("false", true),
            ("null", true),
            ("[1]", false),
            ("\"x\"", false),
            ("true", false),
            ("1", false),
        ] {
            let text = format!("{{\n    \"require-dev\": {value}\n}}");
            let mut m = Manipulator::new(&text);
            assert_eq!(m.remove_sub_node("require-dev", "a/b"), ok, "{value}");
            assert_eq!(m.text(), format!("{text}\n"));
        }
    }

    /// The auth.json and composer.json Composer 2.11.2's `config <kind>.<host> ...` and `config --unset` write,
    /// including the `}}` it leaves when the kind's node starts out empty.
    #[test]
    fn edits_auth_as_composer() {
        let basic = |u: &str, p: &str| json!({"username": u, "password": p});
        let seed = "{\n    \"http-basic\": {\n        \"a.com\": {\n            \"username\": \"u\",\n            \"password\": \"p\"\n        }\n    },\n    \"github-oauth\": {\n        \"github.com\": \"x\"\n    }\n}\n";
        let set_cases = [
            (
                "{\n}\n",
                "http-basic",
                "repo.example.com",
                basic("u", "p"),
                "{\n    \"http-basic\": {\n        \"repo.example.com\": {\n            \"username\": \"u\",\n            \"password\": \"p\"\n        }\n    }\n}\n",
            ),
            (
                "{\n    \"http-basic\": {}\n}",
                "http-basic",
                "a.com",
                basic("u", "p"),
                "{\n    \"http-basic\": {\n        \"a.com\": {\n            \"username\": \"u\",\n            \"password\": \"p\"\n        }}\n}\n",
            ),
            (
                seed,
                "http-basic",
                "b.com",
                basic("u2", "p2"),
                "{\n    \"http-basic\": {\n        \"a.com\": {\n            \"username\": \"u\",\n            \"password\": \"p\"\n        },\n        \"b.com\": {\n            \"username\": \"u2\",\n            \"password\": \"p2\"\n        }\n    },\n    \"github-oauth\": {\n        \"github.com\": \"x\"\n    }\n}\n",
            ),
            (
                seed,
                "http-basic",
                "a.com",
                basic("u3", "p3"),
                "{\n    \"http-basic\": {\n        \"a.com\": {\n            \"username\": \"u3\",\n            \"password\": \"p3\"\n        }\n    },\n    \"github-oauth\": {\n        \"github.com\": \"x\"\n    }\n}\n",
            ),
            (
                "{\n}\n",
                "custom-headers",
                "repo.example.com",
                json!(["X-A: 1", "X-B: 2"]),
                "{\n    \"custom-headers\": {\n        \"repo.example.com\": [\"X-A: 1\", \"X-B: 2\"]\n    }\n}\n",
            ),
        ];
        for (text, kind, host, value, want) in set_cases {
            assert_eq!(
                auth_set(text, kind, host, &value).unwrap(),
                want,
                "{kind}.{host} in {text}"
            );
        }
        assert_eq!(
            auth_remove(seed, "http-basic", "a.com").unwrap(),
            "{\n    \"http-basic\": {\n    },\n    \"github-oauth\": {\n        \"github.com\": \"x\"\n    }\n}\n"
        );
        assert_eq!(
            auth_remove("{\n}\n", "http-basic", "x.com").unwrap(),
            "{\n}\n"
        );
        let config =
            |rest: &str| format!("{{\n  \"name\": \"a/b\",\n  \"config\": {{\n{rest}  }}\n}}\n");
        let remove_cases = [
            (
                config(
                    "    \"sort-packages\": true,\n    \"http-basic\": {\n      \"a.com\": {\"username\": \"u\", \"password\": \"p\"},\n      \"b.com\": {\"username\": \"u\", \"password\": \"p\"}\n    }\n",
                ),
                "http-basic",
                "a.com",
                config(
                    "    \"sort-packages\": true,\n    \"http-basic\": {\n      \"b.com\": {\n        \"username\": \"u\",\n        \"password\": \"p\"\n      }\n    }\n",
                ),
            ),
            (
                config(
                    "    \"http-basic\": {\n      \"a.com\": {\"username\": \"u\", \"password\": \"p\"}\n    }\n",
                ),
                "http-basic",
                "a.com",
                config("    \"http-basic\": {\n    }\n"),
            ),
            (
                config(
                    "    \"sort-packages\": true,\n    \"github-oauth\": {\"github.com\": \"t\"}\n",
                ),
                "github-oauth",
                "github.com",
                config("    \"sort-packages\": true,\n    \"github-oauth\": {\n    }\n"),
            ),
            (
                config("    \"sort-packages\": true\n"),
                "github-oauth",
                "github.com",
                config("    \"sort-packages\": true\n"),
            ),
        ];
        for (text, kind, host, want) in remove_cases {
            assert_eq!(
                config_remove(&text, kind, host).unwrap(),
                want,
                "{kind}.{host} in {text}"
            );
        }
    }

    /// The text Composer 2.11.2's `require -n --no-update` and `remove -n --no-update` write for the same
    /// composer.json.
    #[test]
    fn edits_composer_json() {
        let text = "{\n    \"name\": \"acme/app\",\n    \"require\": {\n        \"php\": \"^8.4\",\n        \"acme/b\": \"1.0\"\n    },\n    \"require-dev\": {\n        \"acme/c\": \"^2.0\"\n    },\n    \"extra\": {}\n}\n";
        let moved = json_set(text, "require", "require-dev", "acme/c", "^2.1", true).unwrap();
        assert_eq!(
            json_set(&moved, "require", "require-dev", "ext-intl", "*", true).unwrap(),
            "{\n    \"name\": \"acme/app\",\n    \"require\": {\n        \"php\": \"^8.4\",\n        \"ext-intl\": \"*\",\n        \"acme/b\": \"1.0\",\n        \"acme/c\": \"^2.1\"\n    },\n    \"extra\": {}\n}\n"
        );
        assert_eq!(
            json_set(text, "require", "require-dev", "acme/b", "2.0", false).unwrap(),
            text.replace("\"acme/b\": \"1.0\"", "\"acme/b\": \"2.0\"")
        );
        assert_eq!(
            json_remove(text, "require", "acme/b").unwrap(),
            "{\n    \"name\": \"acme/app\",\n    \"require\": {\n        \"php\": \"^8.4\"\n    },\n    \"require-dev\": {\n        \"acme/c\": \"^2.0\"\n    },\n    \"extra\": {}\n}\n"
        );
        assert_eq!(
            json_set("", "require", "require-dev", "a/b", "*", false).unwrap(),
            "{\n    \"require\": {\n        \"a/b\": \"*\"\n    }\n}\n"
        );
        // composer remove --dev on the only require-dev entry.
        assert_eq!(
            json_remove(text, "require-dev", "acme/c").unwrap(),
            text.replace(
                "    \"require-dev\": {\n        \"acme/c\": \"^2.0\"\n    },\n",
                ""
            )
        );
        assert!(json_set("[]", "require", "require-dev", "a/b", "*", false).is_err());
        assert!(json_remove("{", "require", "a/b").is_err());
        // Composer rejects both values against its schema; the rewrite can't put a link into a string.
        let strings = "{\"require\": \"x\", \"require-dev\": \"y\"}";
        assert!(json_set(strings, "require", "require-dev", "a/b", "*", false).is_err());
    }

    /// `composer require [--dev] name:constraint` and `composer remove [--dev] name`, run with Composer 2.11.2.
    #[test]
    fn edits_other_layouts_as_composer() {
        // From the fourth case on, most can't be edited in place: a key written with an escape, or a section
        // given twice, which Composer decodes to the last one. Composer rewrites those files with their indent,
        // PHP's empty arrays, lists and floats, and `{}` only where `restoreEmptyObjects` puts it back.
        let dups = "{\n\t\"name\": \"acme/app\",\n\t\"require\": {\n\t\t\"acme/b\": \"1.0\"\n\t},\n\t\"require-dev\": {\n\t\t\"acme/c\": \"^2.0\"\n\t},\n\t\"require-dev\": {\n\t\t\"acme/d\": \"^3.0\"\n\t},\n\t\"extra\": {\"a\": {}, \"b\": {\"0\": \"x\"}, \"c\": 1.0, \"d\": \"\\u00e9\\/\"},\n\t\"autoload\": {\"psr-4\": {}},\n\t\"config\": {\"platform\": {}, \"policy\": {\"advisories\": {}}},\n\t\"support\": {}\n}\n";
        let rewritten = "{\n\t\"name\": \"acme/app\",\n\t\"require\": {\n\t\t\"acme/b\": \"1.0\",\n\t\t\"acme/d\": \"^3.1\"\n\t},\n\t\"extra\": {\n\t\t\"a\": [],\n\t\t\"b\": [\n\t\t\t\"x\"\n\t\t],\n\t\t\"c\": 1,\n\t\t\"d\": \"é/\"\n\t},\n\t\"autoload\": {\n\t\t\"psr-4\": {}\n\t},\n\t\"config\": {\n\t\t\"platform\": {},\n\t\t\"policy\": {\n\t\t\t\"advisories\": {}\n\t\t}\n\t},\n\t\"support\": {}\n}\n";
        let removed = rewritten.replace(",\n\t\t\"acme/d\": \"^3.1\"", "");
        let cases: [(&str, &str, &str, Option<&str>, &str); 10] = [
            (
                "{\r\n    \"name\": \"acme/app\",\r\n    \"require\": {\r\n        \"acme/b\": \"1.0\"\r\n    }\r\n}\r\n",
                "require",
                "acme/c",
                Some("^2.0"),
                "{\r\n    \"name\": \"acme/app\",\r\n    \"require\": {\r\n        \"acme/b\": \"1.0\",\r\n        \"acme/c\": \"^2.0\"\r\n    }\r\n}\r\n",
            ),
            (
                "{\n    \"name\": \"acme/app\"\n}\n",
                "require",
                "acme/b",
                Some("^1.0"),
                "{\n    \"name\": \"acme/app\",\n    \"require\": {\n        \"acme/b\": \"^1.0\"\n    }\n}\n",
            ),
            (
                "{\n    \"require\": {\n        \"acme/b\": \"^1.0\"\n    }\n}\n",
                "require",
                "acme/b",
                None,
                "{\n}\n",
            ),
            (
                "{\n  \"name\": \"acme/app\",\n  \"requir\\u0065\": {\n    \"acme/b\": \"1.0\"\n  },\n  \"extra\": {\"a\": {}, \"b\": {\"0\": \"x\"}, \"c\": 1.0},\n  \"autoload\": {\"psr-4\": {}}\n}\n",
                "require",
                "acme/c",
                Some("^2.1"),
                "{\n  \"name\": \"acme/app\",\n  \"require\": {\n    \"acme/b\": \"1.0\",\n    \"acme/c\": \"^2.1\"\n  },\n  \"extra\": {\n    \"a\": [],\n    \"b\": [\n      \"x\"\n    ],\n    \"c\": 1\n  },\n  \"autoload\": {\n    \"psr-4\": {}\n  }\n}\n",
            ),
            (
                "{\n    \"name\": \"acme/app\",\n    \"require-d\\u0065v\": {\n        \"acme/c\": \"^2.0\",\n        \"acme/d\": \"^3.0\"\n    }\n}\n",
                "require-dev",
                "acme/c",
                None,
                "{\n    \"name\": \"acme/app\",\n    \"require-dev\": {\n        \"acme/d\": \"^3.0\"\n    }\n}\n",
            ),
            (dups, "require", "acme/d", Some("^3.1"), rewritten),
            (dups, "require-dev", "acme/d", None, &removed),
            // `--dev`: the first `require` holds the name, so Composer edits it in place, and keeps it as the
            // section Composer decodes is the second, still not empty.
            (
                "{\n    \"keywords\": [\"a\"],\n    \"require\": {\n        \"acme/d\": \"^3.0\"\n    },\n    \"require\": {\n        \"acme/d\": \"^3.0\",\n        \"acme/e\": \"^1.0\"\n    }\n}\n",
                "require-dev",
                "acme/d",
                Some("^3.1"),
                "{\n    \"keywords\": [\"a\"],\n    \"require\": {\n    },\n    \"require\": {\n        \"acme/d\": \"^3.0\",\n        \"acme/e\": \"^1.0\"\n    },\n    \"require-dev\": {\n        \"acme/d\": \"^3.1\"\n    }\n}\n",
            ),
            // It doesn't, so Composer rewrites the file.
            (
                "{\n    \"keywords\": [\"a\", \"b\"],\n    \"require\": {\n        \"acme/c\": \"^2.0\"\n    },\n    \"require\": {\n        \"acme/d\": \"^3.0\",\n        \"acme/e\": \"^1.0\"\n    }\n}\n",
                "require-dev",
                "acme/d",
                Some("^3.1"),
                "{\n    \"keywords\": [\n        \"a\",\n        \"b\"\n    ],\n    \"require\": {\n        \"acme/e\": \"^1.0\"\n    },\n    \"require-dev\": {\n        \"acme/d\": \"^3.1\"\n    }\n}\n",
            ),
            // Composer's schema rejects this file on load; `JsonConfigSource::removeLink`, run on it, rewrites it.
            (
                "{\n  \"require\": [1, {\"x\": {}}]\n}\n",
                "require",
                "a/b",
                None,
                "{\n  \"require\": [\n    1,\n    {\n      \"x\": []\n    }\n  ]\n}\n",
            ),
        ];
        for (text, section, name, constraint, expected) in cases {
            let edited = match constraint {
                Some(c) => {
                    let other = if section == "require" {
                        "require-dev"
                    } else {
                        "require"
                    };
                    json_set(text, section, other, name, c, false)
                }
                None => json_remove(text, section, name),
            };
            assert_eq!(edited.unwrap(), expected, "{text}");
        }
    }
}

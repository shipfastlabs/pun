//! `extends = "<path>"`: a pun.toml that builds on a shared one, such as a file a Composer package ships.
//!
//! The merge works on the TOML tables before their values are checked, so the result is what a copied file would
//! hold: a key the extending file sets replaces the shared one, tables (`[lint.rules]`, `[extensions]`, a rule's
//! options) merge key by key, and arrays (`paths`, `exclude`, `[[analyse.ignore]]`, `[[lint.overrides]]`) are
//! replaced whole. Each shared file's shape (unknown keys, types) is checked on its own first, so those errors name
//! it. The paths a shared file holds are read against the project root, as in a copy. Decisions:
//! context/plan/config.md.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

/// `table`, read from `path`, with its `extends` chain merged under it. Each `extends` is relative to the file that
/// holds it, and every file the chain reads is added to `sources` after `path`.
pub(crate) fn resolve(
    path: &Path,
    mut table: toml::Table,
    sources: &mut Vec<PathBuf>,
) -> Result<toml::Table> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let mut chain = vec![(real(path), path.to_path_buf())];
    let mut layers = vec![];
    while let Some(value) = table.remove("extends") {
        let at = chain.last().unwrap().1.clone();
        let toml::Value::String(rel) = value else {
            bail!(
                "{}: extends: expected the path of a shared pun.toml as a string",
                at.display()
            );
        };
        let base = at.parent().unwrap().join(&rel);
        let text = std::fs::read_to_string(&base).with_context(|| {
            format!(
                "{}: extends = \"{rel}\": can't read {}",
                at.display(),
                base.display()
            )
        })?;
        if let Some(i) = chain.iter().position(|(r, _)| *r == real(&base)) {
            let files: Vec<String> = (chain[i..].iter().map(|(_, p)| p))
                .chain([&base])
                .map(|p| p.display().to_string())
                .collect();
            bail!("extends cycle: {}", files.join(" -> "));
        }
        let mut shared: toml::Table =
            toml::from_str(&text).with_context(|| format!("invalid {}", base.display()))?;
        // `[workspace]` lays out the shared file's own repo, such as a monorepo root its members extend.
        shared.remove("workspace");
        check_shared(&base, &shared)?;
        layers.push(std::mem::replace(&mut table, shared));
        sources.push(base.clone());
        chain.push((real(&base), base));
    }
    for layer in layers.into_iter().rev() {
        merge(&mut table, layer, &[]);
    }
    Ok(table)
}

/// A shared file holds only settings the project could hold: no composer.json section and no unknown key, each
/// reported against the shared file.
fn check_shared(path: &Path, table: &toml::Table) -> Result<()> {
    super::manifest_sections(path, table)?;
    let mut table = table.clone();
    table.remove("extends");
    let _: super::PunToml = table
        .try_into()
        .with_context(|| format!("invalid {}", path.display()))?;
    Ok(())
}

/// `over` merged into `base`, the table at `section`: tables merge key by key, and any other value of `over`
/// replaces `base`'s. In a command's `rules` table both spellings of a known rule ID (`style/x`, `lint/style/x`) meet
/// on one key, and in `[lint.rules]` a level written alone (`"warn"`) merges with a table of options as
/// `{ level = "warn" }`.
fn merge(base: &mut toml::Table, over: toml::Table, section: &[&str]) {
    let rules = match section {
        [command @ ("format" | "lint" | "analyse"), "rules"] => Some(*command),
        _ => None,
    };
    let key_of = |key: String| match rules {
        // Only the spellings of a real rule meet: any other key (`lint/lint/x`, `analyse/<group>`, a typo) stays as
        // written, so its error is the one it gets without `extends`.
        Some(command) => {
            let name = crate::schema::rule_name(command, &key);
            if name != key && crate::rule(&format!("{command}/{name}")).is_some() {
                name.to_string()
            } else {
                key
            }
        }
        None => key,
    };
    if rules.is_some() {
        *base = std::mem::take(base)
            .into_iter()
            .map(|(k, v)| (key_of(k), v))
            .collect();
    }
    let level = |v: toml::Value| match v {
        toml::Value::String(s) if rules == Some("lint") => {
            toml::Value::Table(toml::Table::from_iter([("level".to_string(), s.into())]))
        }
        v => v,
    };
    for (key, value) in over {
        let key = key_of(key);
        let Some(old) = base.get_mut(&key) else {
            base.insert(key, value);
            continue;
        };
        let (shared, value) = match (std::mem::replace(old, toml::Value::Boolean(false)), value) {
            (s @ toml::Value::String(_), v @ toml::Value::Table(_))
            | (s @ toml::Value::Table(_), v @ toml::Value::String(_)) => (level(s), level(v)),
            pair => pair,
        };
        *old = match (shared, value) {
            (toml::Value::Table(mut b), toml::Value::Table(o)) => {
                merge(&mut b, o, &[section, &[key.as_str()]].concat());
                toml::Value::Table(b)
            }
            (_, value) => value,
        };
    }
}

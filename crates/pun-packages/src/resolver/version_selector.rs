//! Composer 2.11.2's `VersionSelector::findBestCandidate` as `create-project` calls it: the newest version of one
//! package that the repositories have at the stability asked for, whose platform requirements the platform meets.

use super::package::{Package, stability_value};
use super::pool::{Loaded, Repository, Stabilities};
use crate::constraint::Constraint;
use crate::error::Result;
use crate::version::{IgnorePlatform, compare, is_platform, normalize};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The versions of one package the repositories have, and what they were loaded into.
pub struct Candidates {
    pub arena: Vec<Package>,
    /// Indexes into `arena`, newest first.
    pub found: Vec<usize>,
}

/// `RepositorySet::findPackages` with a set whose minimum stability is `stability` and no flags: the versions of
/// `name` that match `constraint` (all of them without one), from the first repository that has the name at all, as
/// Composer stops there. `stability` is a name Composer's `STABILITIES` holds (`stable`, `RC`, `beta`, `alpha`,
/// `dev`).
///
/// Then `findBestCandidate`'s sort, newest first. Its comparator also puts a version less stable than the stability
/// asked for after a more stable one, but none such reaches it here: the set only loads versions at least as stable.
pub fn find_packages(
    repos: &mut [Box<dyn Repository + '_>],
    name: &str,
    constraint: Option<&Constraint>,
    stability: &str,
) -> Result<Candidates> {
    let stabilities = Stabilities {
        minimum: stability_value(stability),
        flags: HashMap::new(),
    };
    let batch = [(
        name.to_string(),
        constraint.cloned().unwrap_or(Constraint::Any),
    )];
    let mut arena = vec![];
    let mut found = vec![];
    for (index, repo) in repos.iter_mut().enumerate() {
        let loaded = repo.load(index, &mut arena, &batch, &stabilities, &Loaded::new())?;
        found.extend(loaded.packages);
        if loaded.names.iter().any(|n| n == name) {
            break;
        }
    }
    // PHP's `usort` is stable since 8.0, as `sort_by` is.
    found.sort_by(|&a, &b| compare(&arena[b].version, &arena[a].version).cmp(&0));
    Ok(Candidates { arena, found })
}

/// The platform's packages (`platform::detect`'s, the overrides of `config.platform` included) as `VersionSelector`
/// holds them: each name with the version it has, as an `==` constraint.
#[derive(Default)]
pub struct Platform(HashMap<String, Vec<Constraint>>);

pub fn platform_constraints(platform: &[Map<String, Value>]) -> Platform {
    let mut out: HashMap<String, Vec<Constraint>> = HashMap::new();
    for package in platform {
        let field = |k: &str| package.get(k).and_then(Value::as_str).unwrap_or_default();
        let version = normalize(field("version")).unwrap_or_else(|_| field("version").to_string());
        (out.entry(field("name").to_ascii_lowercase()).or_default())
            .push(Constraint::exact(&version));
    }
    Platform(out)
}

/// What `findBestCandidate` picks from `candidates`: the newest whose platform requirements (those `ignore` doesn't
/// leave out) the platform meets, without platform checks when `ignore` leaves out all of them; the package an alias
/// stands for, as `create-project` installs that. With it, Composer's warning for each newer version passed over, in
/// order.
pub fn best_candidate(
    candidates: &Candidates,
    platform: &Platform,
    ignore: &IgnorePlatform,
) -> (Option<usize>, Vec<String>) {
    let arena = &candidates.arena;
    let mut warnings = vec![];
    let mut seen = vec![];
    let mut chosen = None;
    for &i in &candidates.found {
        if *ignore == IgnorePlatform::All {
            chosen = Some(i);
            break;
        }
        let package = &arena[i];
        let mut skip = false;
        for link in &package.requires {
            if !is_platform(&link.target) || ignore.ignores(&link.target) {
                continue;
            }
            let reason = match platform.0.get(&link.target) {
                Some(provided) if provided.iter().any(|p| link.constraint.matches(p)) => continue,
                Some(_) => "is not satisfied by your platform",
                None => "is missing from your platform",
            };
            let latest = if seen.contains(&package.name) {
                ""
            } else {
                "'s latest version"
            };
            seen.push(package.name.clone());
            warnings.push(format!(
                "Cannot use {}{latest} {} as it requires {} {} which {reason}.",
                package.pretty_name, package.pretty_version, link.target, link.pretty
            ));
            skip = true;
        }
        if !skip {
            chosen = Some(i);
            break;
        }
    }
    (chosen.map(|i| arena[i].alias_of.unwrap_or(i)), warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolver::pool::ArrayRepository;
    use serde_json::json;

    fn repo(packages: &Value) -> Box<dyn Repository> {
        let list = packages.as_array().unwrap().iter();
        Box::new(ArrayRepository::of(
            list.map(|p| p.as_object().unwrap().clone()).collect(),
        ))
    }

    fn versions(c: &Candidates) -> Vec<&str> {
        c.found
            .iter()
            .map(|&i| c.arena[i].pretty_version.as_str())
            .collect()
    }

    /// Composer 2.11.2's `RepositorySet::findPackages`: the versions at the set's stability or more stable, newest
    /// first by `version_compare` (`1.10.0` after `1.9.0`); only the first repository that has the name counts.
    #[test]
    fn finds_packages_as_composer() {
        // A repository holds the arena indexes of its first load: each find gets repositories of its own.
        let repos = || {
            vec![
                repo(&json!([{"name": "acme/other", "version": "9.0.0"}])),
                repo(&json!([
                    {"name": "acme/app", "version": "1.9.0"},
                    {"name": "acme/app", "version": "1.10.0"},
                    {"name": "acme/app", "version": "2.0.0-beta1"},
                    {"name": "acme/app", "version": "2.0.0-RC1"},
                ])),
                repo(&json!([{"name": "acme/app", "version": "3.0.0"}])),
            ]
        };
        let stable = find_packages(&mut repos(), "acme/app", None, "stable").unwrap();
        assert_eq!(versions(&stable), ["1.10.0", "1.9.0"]);
        let beta = find_packages(&mut repos(), "acme/app", None, "beta").unwrap();
        assert_eq!(
            versions(&beta),
            ["2.0.0-RC1", "2.0.0-beta1", "1.10.0", "1.9.0"]
        );
        let constraint = crate::constraint::parse("<1.10").unwrap();
        let below = find_packages(&mut repos(), "acme/app", Some(&constraint), "stable").unwrap();
        assert_eq!(versions(&below), ["1.9.0"]);
        let none = find_packages(&mut repos(), "acme/nope", None, "stable").unwrap();
        assert!(none.found.is_empty());
    }

    /// Composer 2.11.2's platform check: a version whose `php` requirement the platform's PHP doesn't meet, or which
    /// requires an extension the platform lacks, is passed over with a warning, the first one "latest version"; an
    /// ignored requirement doesn't count, and with every requirement ignored the newest version is taken unchecked.
    #[test]
    fn passes_over_versions_the_platform_cannot_install() {
        let mut repos = vec![repo(&json!([
            {"name": "Acme/App", "version": "3.0.0", "require": {"php": ">=9.0"}},
            {"name": "Acme/App", "version": "2.0.0", "require": {"ext-missing": "*", "php": ">=8.0"}},
            {"name": "Acme/App", "version": "1.0.0", "require": {"php": ">=8.0"}},
        ]))];
        let candidates = find_packages(&mut repos, "acme/app", None, "stable").unwrap();
        let platform = platform_constraints(&[json!({"name": "php", "version": "8.5.4"})
            .as_object()
            .unwrap()
            .clone()]);
        let picked = |ignore: &IgnorePlatform| {
            let (chosen, warnings) = best_candidate(&candidates, &platform, ignore);
            (
                chosen.map(|i| candidates.arena[i].pretty_version.clone()),
                warnings,
            )
        };
        assert_eq!(
            picked(&IgnorePlatform::default()),
            (
                Some("1.0.0".into()),
                vec![
                    "Cannot use Acme/App's latest version 3.0.0 as it requires php >=9.0 which is not satisfied by your platform.".to_string(),
                    "Cannot use Acme/App 2.0.0 as it requires ext-missing * which is missing from your platform.".to_string(),
                ]
            )
        );
        assert_eq!(
            picked(&IgnorePlatform::new(
                vec!["ext-*".into(), "php".into()],
                false
            )),
            (Some("3.0.0".into()), vec![])
        );
        assert_eq!(picked(&IgnorePlatform::All), (Some("3.0.0".into()), vec![]));
        let empty = find_packages(&mut [], "acme/nope", None, "stable").unwrap();
        assert_eq!(
            best_candidate(&empty, &platform, &IgnorePlatform::All).0,
            None
        );
    }

    /// A branch alias stands for its branch: `create-project` installs the branch's package, not the alias.
    #[test]
    fn takes_the_package_an_alias_stands_for() {
        let mut repos = vec![repo(&json!([
            {"name": "acme/app", "version": "dev-main", "extra": {"branch-alias": {"dev-main": "2.0.x-dev"}}},
        ]))];
        let candidates = find_packages(&mut repos, "acme/app", None, "dev").unwrap();
        let (chosen, _) = best_candidate(
            &candidates,
            &Platform::default(),
            &IgnorePlatform::default(),
        );
        assert_eq!(candidates.arena[chosen.unwrap()].pretty_version, "dev-main");
    }
}

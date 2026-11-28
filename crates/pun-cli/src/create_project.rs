//! `pun composer create-project`: Composer 2.11.2's `CreateProjectCommand`. It picks the package's version as
//! Composer's `VersionSelector` does, puts the package's files in the new directory, and then installs its
//! dependencies with `pun install`, between the `post-root-package-install` and `post-create-project-cmd` events.

use crate::Exit;
use crate::composer::Globals;
use crate::install::{InstallArgs, fetcher, install_locked, project};
use anyhow::{Context, Result, bail};
use pun_packages::constraint;
use pun_packages::fetch::{self, link_path, unpack};
use pun_packages::lock::LockedPackage;
use pun_packages::manifest_edit::name_version_pairs;
use pun_packages::resolver::version_selector::{
    best_candidate, find_packages, platform_constraints,
};
use pun_packages::resolver::{platform, repos};
use pun_packages::version::{IgnorePlatform, stability_of};
use serde_json::{Map, Value};
use std::path::Path;
use std::time::Instant;

#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct CreateProjectArgs {
    /// The package to create the project from: `vendor/name`, or with its version as `vendor/name:1.0` or `=1.0`.
    package: String,
    /// The directory to create it in (default: the package's name without its vendor).
    directory: Option<String>,
    /// The version (default: the newest at the stability asked for).
    version: Option<String>,
    /// The least stable version to take, unless a version is given (stable, RC, beta, alpha or dev).
    #[arg(short = 's', long)]
    stability: Option<String>,
    /// Where to look the package up instead of packagist.org: a JSON object or a Composer repository's URL;
    /// repeatable.
    #[arg(long, value_name = "REPOSITORY")]
    repository: Vec<String>,
    /// Composer's old spelling of `--repository`.
    #[arg(long, value_name = "URL", hide = true)]
    repository_url: Option<String>,
    /// Add the `--repository` repositories to the new composer.json (Pun can't yet).
    #[arg(long)]
    add_repository: bool,
    /// Packages to add to the new composer.json (Pun can't yet).
    #[arg(long, value_name = "PACKAGE")]
    require: Vec<String>,
    /// Leave out the dev dependencies (`require-dev`).
    #[arg(long)]
    no_dev: bool,
    /// Taken, as in Composer: the dev dependencies are installed by default.
    #[arg(long)]
    dev: bool,
    /// Skip the scripts of the new project.
    #[arg(long)]
    no_scripts: bool,
    /// Skip the Composer plugins.
    #[arg(long)]
    no_plugins: bool,
    /// Composer's old spelling of `--no-plugins`.
    #[arg(long, hide = true)]
    no_custom_installers: bool,
    /// Put the package's files in place, but don't install its dependencies.
    #[arg(long)]
    no_install: bool,
    /// Allow plain-HTTP downloads of the package itself.
    #[arg(long)]
    no_secure_http: bool,
    /// Leave this platform requirement out of the checks (`php`, `ext-*`, globs with `*`); repeatable.
    #[arg(long, value_name = "REQ")]
    ignore_platform_req: Vec<String>,
    /// Leave every platform requirement out of the checks.
    #[arg(long)]
    ignore_platform_reqs: bool,
    /// Taken, as in Composer: Pun installs packages from their dist archives.
    #[arg(long)]
    prefer_dist: bool,
    /// Taken, as in Composer; Pun installs from dist archives (sources aren't supported yet).
    #[arg(long)]
    prefer_source: bool,
    /// Taken, as in Composer; Pun installs from dist archives.
    #[arg(long, value_name = "TYPE")]
    prefer_install: Option<String>,
    /// Taken, as in Composer. Pun downloads no VCS history.
    #[arg(long)]
    keep_vcs: bool,
    /// Taken, as in Composer. Pun downloads no VCS history.
    #[arg(long)]
    remove_vcs: bool,
    /// Taken, as in Composer.
    #[arg(long)]
    no_progress: bool,
    /// Taken, as in Composer.
    #[arg(long)]
    no_audit: bool,
    /// Taken, as in Composer.
    #[arg(long, value_name = "FORMAT")]
    audit_format: Option<String>,
    /// Taken, as in Composer.
    #[arg(long)]
    no_security_blocking: bool,
    /// Taken, as in Composer.
    #[arg(long)]
    no_blocking: bool,
    /// Taken, as in Composer.
    #[arg(long)]
    no_cooldown: bool,
    /// Taken, as in Composer; Pun asks nothing and creates the project in the directory given.
    #[arg(long)]
    ask: bool,
}

/// Composer's `BasePackage::STABILITIES`, by name.
const STABILITIES: [&str; 5] = ["stable", "RC", "beta", "alpha", "dev"];

pub(crate) fn run(a: &CreateProjectArgs, globals: &Globals) -> Result<Exit> {
    let started = Instant::now();
    // Composer changes into `-d` first, and names the new directory from where it then is.
    if let Some(d) = &globals.working_dir {
        std::env::set_current_dir(d).with_context(|| format!("can't open {}", d.display()))?;
    }
    let cwd = std::env::current_dir()?;
    let (name, version) = package_and_version(&a.package, a.version.as_deref());
    let directory = directory(&cwd, &name, a.directory.as_deref());
    let path = Path::new(&directory);
    if path.exists() {
        if !path.is_dir() {
            bail!("Cannot create project directory at \"{directory}\", it exists as a file.");
        }
        if std::fs::read_dir(path)?.next().is_some() {
            bail!("Project directory \"{directory}\" is not empty.");
        }
    }
    let wanted = Wanted {
        stability: stability(a.stability.as_deref(), version.as_deref())?,
        constraint: version.as_deref().map(constraint::parse).transpose()?,
        version,
        name,
        ignore: IgnorePlatform::new(a.ignore_platform_req.clone(), a.ignore_platform_reqs),
    };
    let pretty_version = install_root_package(a, &cwd, &wanted, &directory)?;
    let root = path.canonicalize()?;
    install_dependencies(a, &root, &pretty_version, started)
}

/// The package `create-project` asks for.
struct Wanted {
    name: String,
    version: Option<String>,
    constraint: Option<constraint::Constraint>,
    stability: &'static str,
    ignore: IgnorePlatform,
}

/// `installRootPackage`: looks the package up, picks its version and puts its files in `directory`; the version
/// it picked.
fn install_root_package(
    a: &CreateProjectArgs,
    cwd: &Path,
    wanted: &Wanted,
    directory: &str,
) -> Result<String> {
    let global = crate::update::global_config()?;
    let global_setting = |key: &str| {
        (global.as_ref())
            .and_then(|g| g.get("config"))
            .and_then(|c| c.get(key))
    };
    // The repositories Composer looks the package up in: those of --repository, else the global config's and
    // packagist.org.
    let mut lookup = Map::new();
    if a.no_secure_http || global_setting("secure-http") == Some(&Value::Bool(false)) {
        lookup.insert("config".into(), serde_json::json!({"secure-http": false}));
    }
    let downloads = fetcher(cwd, &lookup);
    let repositories: Vec<&String> = a.repository.iter().chain(&a.repository_url).collect();
    let global_repositories = if repositories.is_empty() {
        global.as_ref().and_then(|g| g.get("repositories"))
    } else {
        let mut list = vec![];
        for repository in repositories {
            if let Some(config) = lookup_config(repository)? {
                list.push(Value::Object(config));
            }
        }
        list.push(serde_json::json!({"packagist.org": false}));
        lookup.insert("repositories".into(), Value::Array(list));
        None
    };
    let env = |k: &str| std::env::var(k).ok();
    let mut repositories = repos::open(cwd, &lookup, global_repositories, &downloads, &env)?;
    let detected = platform::detect(
        &crate::install::php_binary(),
        global_setting("platform").and_then(Value::as_object),
        pun_config::cache_dir().as_deref(),
    )?;
    let platform = platform_constraints(&detected);
    let candidates = find_packages(
        &mut repositories,
        &wanted.name,
        wanted.constraint.as_ref(),
        wanted.stability,
    )?;
    let (chosen, warnings) = best_candidate(&candidates, &platform, &wanted.ignore);
    for warning in &warnings {
        eprintln!(" ! {warning}");
    }
    let Some(chosen) = chosen else {
        let asked = match &wanted.version {
            Some(v) => format!("version {v}"),
            None => format!("stability {}", wanted.stability),
        };
        let message = format!("Could not find package {} with {asked}", wanted.name);
        let installable_elsewhere = wanted.ignore != IgnorePlatform::All
            && (best_candidate(&candidates, &platform, &IgnorePlatform::All).0).is_some();
        if installable_elsewhere {
            bail!(
                "{message} in a version installable using your PHP version, PHP extensions and Composer version."
            );
        }
        bail!("{message}.");
    };
    let package = &candidates.arena[chosen];
    eprintln!(
        "Creating {} {} in {directory}",
        package.pretty_name, package.pretty_version
    );
    std::fs::create_dir_all(directory)?;
    let root = Path::new(directory).canonicalize()?;
    place(&downloads, &LockedPackage(package.data()), cwd, &root)?;
    Ok(package.pretty_version.clone())
}

/// The rest of `installProject`, in the new project as its root package at `pretty_version`:
/// `post-root-package-install`, the install (an update first without a lock), then `post-create-project-cmd`.
fn install_dependencies(
    a: &CreateProjectArgs,
    root: &Path,
    pretty_version: &str,
    started: Instant,
) -> Result<Exit> {
    // Composer edits the new composer.json here, before its first event.
    if a.add_repository && !(a.repository.is_empty() && a.repository_url.is_none()) {
        bail!(
            "`pun composer create-project --add-repository` isn't supported yet: the project's files are in {}; add the repository to its composer.json, then run `pun install` there",
            root.display()
        );
    }
    if !a.require.is_empty() {
        bail!(
            "`pun composer create-project --require` isn't supported yet: the project's files are in {}; run `pun require` there",
            root.display()
        );
    }
    std::env::set_current_dir(root)?;
    // SAFETY: Pun's own threads have finished by now (the lookup's downloads are done and nothing else runs in
    // the background), so no other thread reads the environment while it changes.
    unsafe {
        if root.join("composer.json").exists() {
            std::env::remove_var("COMPOSER");
        }
        std::env::set_var("COMPOSER_ROOT_VERSION", pretty_version);
    }
    let install = InstallArgs {
        no_dev: a.no_dev,
        no_scripts: a.no_scripts,
        no_plugins: a.no_plugins || a.no_custom_installers,
        ignore_platform_req: a.ignore_platform_req.clone(),
        ignore_platform_reqs: a.ignore_platform_reqs,
        working_dir: Some(root.to_path_buf()),
        ..InstallArgs::default()
    };
    let mut project = project(Some(&root.to_path_buf()), true)?;
    events(project.dispatch(&install, "post-root-package-install"))?;
    if !a.no_install {
        let exit = match project.lock.take() {
            None => crate::update::update_and_install(
                &mut project,
                &crate::update::Plan::default(),
                &install,
                started,
            )?,
            Some(lock) => install_locked(&project, &lock, &install, started, false)?,
        };
        if exit != Exit::Success {
            return Ok(exit);
        }
    }
    events(project.dispatch(&install, "post-create-project-cmd"))?;
    Ok(Exit::Success)
}

/// An event's scripts ended: a failed script's exit code ends the run, as in Composer.
fn events(result: pun_packages::error::Result<()>) -> Result<()> {
    crate::composer::finish(result, false).map(|_| ())
}

/// `parseNameVersionPairs` of the package argument: its name in lowercase and its version, which the version
/// argument, when given, replaces.
fn package_and_version(spec: &str, version: Option<&str>) -> (String, Option<String>) {
    let pairs = name_version_pairs(&[spec.to_string()]);
    let (name, from_spec) = pairs.into_iter().next().unwrap_or((spec.to_string(), None));
    let version = version
        .filter(|v| !v.is_empty())
        .map(String::from)
        .or(from_spec);
    (name.to_ascii_lowercase(), version)
}

/// The directory to create, as Composer spells it: `directory` without trailing slashes, below `cwd` unless it is
/// absolute; by default the package's name without its vendor.
fn directory(cwd: &Path, name: &str, directory: Option<&str>) -> String {
    let cwd = cwd.to_string_lossy();
    let directory = match directory {
        Some(d) => d.trim_end_matches(['/', '\\']).to_string(),
        None => format!("{cwd}/{}", name.rsplit('/').next().unwrap_or(name)),
    };
    if Path::new(&directory).is_absolute() {
        directory
    } else {
        format!("{cwd}/{directory}")
    }
}

/// The stability the package's versions are looked up at: `--stability`, else what the version asks for (its
/// `@flag`, or `VersionParser::parseStability`), else stable; normalized as `VersionParser::normalizeStability` does.
fn stability(option: Option<&str>, version: Option<&str>) -> Result<&'static str> {
    let asked = match (option, version) {
        (Some(s), _) => s.to_string(),
        (None, None) => "stable".to_string(),
        (None, Some(v)) => match flag(v) {
            Some(flag) => flag,
            None => stability_of(v).to_string(),
        },
    };
    let lower = asked.to_ascii_lowercase();
    match STABILITIES.iter().find(|s| s.eq_ignore_ascii_case(&lower)) {
        Some(s) => Ok(s),
        None => bail!(
            "Invalid stability string \"{lower}\", expected one of stable, RC, beta, alpha or dev"
        ),
    }
}

/// The stability flag at the end of a one-constraint version (`^3.0@beta`), as Composer's
/// `{^[^,\s]*?@(stable|RC|beta|alpha|dev)$}i` takes it.
fn flag(version: &str) -> Option<String> {
    let (constraint, flag) = version.rsplit_once('@')?;
    let simple = !constraint.contains([',', ' ', '\t', '\n', '\r', '@']);
    (simple && STABILITIES.iter().any(|s| s.eq_ignore_ascii_case(flag))).then(|| flag.to_string())
}

/// `RepositoryFactory::configFromString`: a URL starting `http` is a Composer repository, a JSON object is the
/// repository's config.
fn config_from_string(repository: &str) -> Result<Map<String, Value>> {
    if repository
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("http"))
    {
        let mut m = Map::new();
        m.insert("type".into(), "composer".into());
        m.insert("url".into(), repository.into());
        return Ok(m);
    }
    if Path::new(repository)
        .extension()
        .is_some_and(|e| e == "json")
    {
        bail!(
            "Pun doesn't read a repository from a .json file yet ({repository}); pass its URL or a JSON object"
        );
    }
    if repository.starts_with('{') {
        return match serde_json::from_str(repository)
            .with_context(|| format!("\"{repository}\" does not contain valid JSON"))?
        {
            Value::Object(m) => Ok(m),
            _ => bail!("\"{repository}\" is not a JSON object"),
        };
    }
    bail!(
        "Invalid repository url ({}) given. Has to be a .json file, an http url or a JSON object.",
        fetch::redact(repository)
    );
}

/// A repository to look the package up in, as `installRootPackage` takes it: `None` for `{"packagist.org": false}`,
/// which it passes over, and a path repository without `symlink` copied, not linked.
fn lookup_config(repository: &str) -> Result<Option<Map<String, Value>>> {
    let mut config = config_from_string(repository)?;
    let off = |key: &str| config.len() == 1 && config.get(key) == Some(&Value::Bool(false));
    if off("packagist") || off("packagist.org") {
        return Ok(None);
    }
    if config.get("type").and_then(Value::as_str) == Some("path") {
        let options = config
            .entry("options")
            .or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(options) = options
            && !options.contains_key("symlink")
        {
            options.insert("symlink".into(), false.into());
        }
    }
    Ok(Some(config))
}

/// Puts the package's files in `target`, as Composer's `ProjectInstaller` downloads them: a path repository's
/// directory copied (or linked, with `symlink`), any other dist archive unpacked.
fn place(
    downloads: &fetch::Fetcher,
    package: &LockedPackage,
    base: &Path,
    target: &Path,
) -> Result<()> {
    let dist = package.dist();
    let get = |k: &str| dist.and_then(|d| d.get(k)).and_then(Value::as_str);
    match get("type") {
        Some("path") => {
            let url = get("url").context("a path dist without a url")?;
            let mirror = (package.0.get("transport-options")).and_then(|t| t.get("symlink"))
                != Some(&Value::Bool(true));
            link_path(url, base, target, mirror)?;
        }
        Some(kind) => {
            let (bytes, _) = downloads.archive(&package.0)?;
            unpack(kind, &bytes, target)?;
        }
        None => bail!(
            "{} {} has no dist archive, and installing from source isn't supported yet",
            package
                .0
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            package
                .0
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Composer 2.11.2's choice of stability: `--stability` first, else the version's flag, else its own
    /// stability (`parseStability`), else stable; any spelling of a known one, refused otherwise.
    #[test]
    fn stability_like_composer() {
        let s = |option: Option<&str>, version: Option<&str>| {
            stability(option, version).map_err(|e| e.to_string())
        };
        assert_eq!(s(None, None), Ok("stable"));
        assert_eq!(s(Some("BETA"), Some("1.0.0")), Ok("beta"));
        assert_eq!(s(Some("rc"), None), Ok("RC"));
        assert_eq!(s(None, Some("^3.0@beta")), Ok("beta"));
        // Not the flag (the constraint has a space), but `parseStability`, which reads the `beta` at its end.
        assert_eq!(s(None, Some("^1.0 || ^2.0@beta")), Ok("beta"));
        assert_eq!(s(None, Some("^1.0")), Ok("stable"));
        assert_eq!(s(None, Some("2.0.0-alpha2")), Ok("alpha"));
        assert_eq!(s(None, Some("dev-main")), Ok("dev"));
        assert_eq!(
            s(Some("Foo"), None),
            Err(
                "Invalid stability string \"foo\", expected one of stable, RC, beta, alpha or dev"
                    .into()
            )
        );
    }

    /// The target directory as Composer 2.11.2 spells it in its messages: below the working directory, without
    /// trailing slashes, the package's name without its vendor by default.
    #[test]
    fn directory_like_composer() {
        let cwd = Path::new("/work");
        assert_eq!(directory(cwd, "acme/app", None), "/work/app");
        assert_eq!(directory(cwd, "acme/app", Some("../new//")), "/work/../new");
        assert_eq!(directory(cwd, "acme/app", Some("/abs/dir")), "/abs/dir");
    }

    /// `parseNameVersionPairs` of one argument: `:` and `=` split the version off; the version argument wins.
    #[test]
    fn package_and_version_like_composer() {
        let p = |spec: &str, v: Option<&str>| package_and_version(spec, v);
        assert_eq!(p("Acme/App", None), ("acme/app".into(), None));
        assert_eq!(
            p("acme/app:^1.0", None),
            ("acme/app".into(), Some("^1.0".into()))
        );
        assert_eq!(
            p("acme/app=1.0.0", None),
            ("acme/app".into(), Some("1.0.0".into()))
        );
        assert_eq!(
            p("acme/app:^1.0", Some("2.0")),
            ("acme/app".into(), Some("2.0".into()))
        );
    }

    /// `configFromString`: a URL starting `http` is a Composer repository, a JSON object its own config (a path one
    /// copied unless it says otherwise), `{"packagist.org": false}` nothing; anything else is refused.
    #[test]
    fn repositories_like_composer() {
        let c = |s: &str| lookup_config(s).map_err(|e| e.to_string());
        assert_eq!(
            c("HTTPS://repo.example.org").unwrap(),
            serde_json::json!({"type": "composer", "url": "HTTPS://repo.example.org"})
                .as_object()
                .cloned()
        );
        assert_eq!(
            c(r#"{"type": "path", "url": "../pkg"}"#).unwrap(),
            serde_json::json!({"type": "path", "url": "../pkg", "options": {"symlink": false}})
                .as_object()
                .cloned()
        );
        assert_eq!(
            c(r#"{"type": "path", "url": "../pkg", "options": {"symlink": true}}"#).unwrap(),
            serde_json::json!({"type": "path", "url": "../pkg", "options": {"symlink": true}})
                .as_object()
                .cloned()
        );
        assert_eq!(c(r#"{"packagist.org": false}"#), Ok(None));
        assert_eq!(c(r#"{"packagist": false}"#), Ok(None));
        assert_eq!(
            c("ftp://example.org"),
            Err("Invalid repository url (ftp://example.org) given. Has to be a .json file, an http url or a JSON object.".into())
        );
        assert!(c("packages.json").unwrap_err().contains(".json file"));
        assert!(
            c("{nope")
                .unwrap_err()
                .contains("does not contain valid JSON")
        );
        assert!(c("[1]").is_err());
    }
}

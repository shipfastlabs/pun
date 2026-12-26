//! `pun composer create-project`: Composer 2.11.2's `CreateProjectCommand`. It picks the package's version as
//! Composer's `VersionSelector` does, puts the package's files in the new directory, and then installs its
//! dependencies with `pun install`, between the `post-root-package-install` and `post-create-project-cmd` events.

use crate::Exit;
use crate::composer::Globals;
use crate::install::{InstallArgs, fetcher, install_locked, print_warnings, project};
use anyhow::{Context, Result, bail};
use pun_packages::constraint;
use pun_packages::fetch::{self, link_path, unpack};
use pun_packages::lock::LockedPackage;
use pun_packages::manifest_edit::{Manipulator, Php, json_set, name_version_pairs};
use pun_packages::resolver::filters::Filters;
use pun_packages::resolver::version_selector::{
    Candidates, Platform, best_candidate, cooldown_candidates, find_packages, platform_constraints,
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
    /// Without one, the project in the current directory is installed as it is.
    package: Option<String>,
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
    /// Add the `--repository` repositories to the new composer.json.
    #[arg(long)]
    add_repository: bool,
    /// Packages to add to the new composer.json's `require`: `vendor/name` or `vendor/name:constraint`.
    #[arg(long, value_name = "PACKAGE")]
    require: Vec<String>,
    /// Leave out the dev dependencies (`require-dev`).
    #[arg(long)]
    no_dev: bool,
    /// Taken, as in Composer, with its deprecation warning: the dev dependencies are installed by default.
    #[arg(long)]
    dev: bool,
    /// Skip the scripts of the new project.
    #[arg(long)]
    no_scripts: bool,
    /// Skip the Composer plugins.
    #[arg(long)]
    no_plugins: bool,
    /// Composer's old spelling of `--no-plugins`, with its deprecation warning.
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
    #[arg(long, conflicts_with = "prefer_install")]
    prefer_dist: bool,
    /// Taken, as in Composer; Pun installs from dist archives (sources aren't supported yet).
    #[arg(long, conflicts_with = "prefer_install")]
    prefer_source: bool,
    /// `dist`, `source` or `auto`: taken, as in Composer; Pun installs from dist archives.
    #[arg(long, value_name = "TYPE", value_parser = ["dist", "source", "auto"])]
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
    /// Skip the audit after the install (also `COMPOSER_NO_AUDIT=1`).
    #[arg(long)]
    no_audit: bool,
    /// The audit's format: `table`, `plain`, `json` or `summary`.
    #[arg(long, value_name = "FORMAT")]
    audit_format: Option<String>,
    /// Turn off the blocking of every policy for this run.
    #[arg(long)]
    no_security_blocking: bool,
    /// Turn off the blocking of every policy for this run.
    #[arg(long)]
    no_blocking: bool,
    /// Turn off the cooldown policy's blocking for this run.
    #[arg(long)]
    no_cooldown: bool,
    /// In a terminal, ask for the directory to create the project in.
    #[arg(long)]
    ask: bool,
}

/// What Composer 2.11.2 says when composer.json's schema refuses the `filesystem` repository `--add-repository`
/// writes (`JsonConfigSource::manipulateJson`, which then puts the file back).
const FILESYSTEM_SCHEMA: &str = "Failed to update composer.json with a valid format, reverting to the original content. Please report an issue to us with details (command you run and a copy of your composer.json).\nrepositories[0].url : The property url is required\nrepositories[0].type : Does not have a value in the enumeration [\"composer\"]\nrepositories[0].type : Does not have a value in the enumeration [\"vcs\",\"github\",\"git\",\"gitlab\",\"bitbucket\",\"git-bitbucket\",\"hg\",\"fossil\",\"perforce\",\"svn\",\"forgejo\"]\nrepositories[0].type : Does not have a value in the enumeration [\"path\"]\nrepositories[0].type : Does not have a value in the enumeration [\"artifact\"]\nrepositories[0].type : Does not have a value in the enumeration [\"pear\"]\nrepositories[0].package : The property package is required\nrepositories[0].type : Does not have a value in the enumeration [\"package\"]\nrepositories[0] : Failed to match at least one schema\nrepositories[0] : Must contain no more than 1 properties\nrepositories[0].type : String value found, but a boolean is required\nrepositories[0].type : Does not have a value in the enumeration [false]\nrepositories[0].json : Object value found, but a boolean is required\nrepositories[0].json : Does not have a value in the enumeration [false]\n\"composer.json\" does not match the expected JSON schema";

/// Composer's `BasePackage::STABILITIES`, by name.
const STABILITIES: [&str; 5] = ["stable", "RC", "beta", "alpha", "dev"];

pub(crate) fn run(a: &CreateProjectArgs, globals: &Globals) -> Result<Exit> {
    let started = Instant::now();
    // Composer changes into `-d` first, and names the new directory from where it then is.
    if let Some(d) = &globals.working_dir {
        std::env::set_current_dir(d).with_context(|| format!("can't open {}", d.display()))?;
    }
    if a.dev {
        eprintln!(
            "You are using the deprecated option \"dev\". Dev packages are installed by default now."
        );
    }
    if a.no_custom_installers {
        eprintln!(
            "You are using the deprecated option \"no-custom-installers\". Use \"no-plugins\" instead."
        );
    }
    let install = install_args(a);
    let cwd = std::env::current_dir()?;
    let env = |k: &str| pun_packages::env::var(k);
    let mut given = a.directory.clone();
    // `execute`: with --ask, in a terminal, the answer is the directory (an empty one leaves the default).
    if a.ask
        && crate::composer::interactive()
        && !pun_packages::php::truthy(env("COMPOSER_NO_INTERACTION").as_deref())
    {
        let Some(package) = &a.package else {
            bail!("Not enough arguments (missing: \"package\").");
        };
        given = ask_directory(package)?;
    }
    // `installProject` without a package: the project in the current directory, as it is. Its
    // `createComposerInstance` stops first where that directory has no composer.json, before anything is written.
    let Some(package) = &a.package else {
        crate::install::require_composer_file(&cwd)?;
        return install_dependencies(a, install, &cwd, None, started);
    };
    let (name, version) = package_and_version(package, a.version.as_deref());
    let directory = directory(&cwd, &name, given.as_deref());
    let path = Path::new(&directory);
    if path.exists() {
        if !path.is_dir() {
            bail!("Cannot create project directory at \"{directory}\", it exists as a file.");
        }
        if std::fs::read_dir(path)?.next().is_some() {
            bail!("Project directory \"{directory}\" is not empty.");
        }
    }
    let stability = stability(a.stability.as_deref(), version.as_deref())?;
    // `installRootPackage`'s `createComposerInstance` reads the `audit` config, which refuses a bad
    // COMPOSER_AUDIT_ABANDONED: before the lookup, and so before the new directory exists.
    crate::install::check_env(&env)?;
    let wanted = Wanted {
        stability,
        constraint: version.as_deref().map(constraint::parse).transpose()?,
        version,
        name,
        ignore: IgnorePlatform::new(
            install.ignore_platform_req.clone(),
            install.ignore_platform_reqs,
        ),
    };
    let pretty_version = install_root_package(a, &install, &cwd, &wanted, &directory)?;
    let root = path.canonicalize()?;
    install_dependencies(a, install, &root, Some(&pretty_version), started)
}

/// The new project's install options, with the variables `BaseCommand::initialize` reads for create-project's own
/// options: `COMPOSER_NO_DEV`, `COMPOSER_NO_AUDIT`, the blocking ones and the platform ones.
fn install_args(a: &CreateProjectArgs) -> InstallArgs {
    let env = |k: &str| pun_packages::env::var(k);
    let on = |k: &str| pun_packages::php::truthy(env(k).as_deref());
    let mut install = InstallArgs {
        no_dev: a.no_dev,
        no_scripts: a.no_scripts,
        no_plugins: a.no_plugins || a.no_custom_installers,
        ignore_platform_req: a.ignore_platform_req.clone(),
        ignore_platform_reqs: a.ignore_platform_reqs,
        no_security_blocking: a.no_security_blocking || on("COMPOSER_NO_SECURITY_BLOCKING"),
        no_blocking: a.no_blocking || on("COMPOSER_NO_BLOCKING"),
        audit: !(a.no_audit || on("COMPOSER_NO_AUDIT")),
        audit_format: a.audit_format.clone(),
        ..InstallArgs::default()
    };
    install.apply_env(&env);
    install
}

/// `execute`'s question for the directory, the package's name after its vendor as the hint; `None` for an empty
/// answer, which leaves the default.
fn ask_directory(package: &str) -> Result<Option<String>> {
    let lower = package.to_ascii_lowercase();
    let hint = lower
        .split_once('/')
        .map_or(lower.as_str(), |(_, rest)| rest);
    let answer: String = dialoguer::Input::with_theme(&crate::init::theme())
        .with_prompt(format!("New project directory [{hint}]"))
        .allow_empty(true)
        .interact_text_on(&dialoguer::console::Term::stderr())?;
    let answer = answer.trim();
    Ok((!answer.is_empty()).then(|| answer.to_string()))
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
    install: &InstallArgs,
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
    let downloads = fetcher(cwd, &lookup)?;
    let repositories = a.repositories();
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
    let env = |k: &str| pun_packages::env::var(k);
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
    );
    print_warnings(&downloads);
    let candidates = candidates?;
    // `getBlockingCooldownPolicy`: the global config's policy, unless --no-blocking or --no-cooldown turns it off.
    let policy_env = install.env(a.no_cooldown);
    let config = (global.as_ref())
        .and_then(|g| g.get("config"))
        .and_then(Value::as_object);
    let filters = Filters::from_config(config, &policy_env)?;
    let required: Vec<Option<String>> = (repositories.iter())
        .map(|r| r.published_time_required())
        .collect();
    let (found, _, cooled) = cooldown_candidates(
        &candidates.arena,
        &candidates.found,
        &filters,
        &required,
        crate::composer::now(),
        &|_| true,
    )?;
    // The candidates past the cooldown; `all` keeps every one for the error below.
    let all = candidates.found;
    let ready = Candidates {
        arena: candidates.arena,
        found,
    };
    let best = best_candidate(
        &ready.arena,
        &ready.found,
        &platform,
        &wanted.ignore,
        &|_| true,
    );
    for w in cooled.iter().chain(&best.warnings) {
        if w.first || crate::composer::verbose() {
            eprintln!(" ! {}", w.text);
        }
    }
    let Some(chosen) = best.chosen else {
        return Err(not_found(wanted, ready, all, &platform));
    };
    let package = &ready.arena[chosen];
    eprintln!(
        "Creating {} {} in {directory}",
        package.pretty_name, package.pretty_version
    );
    std::fs::create_dir_all(directory)?;
    let root = Path::new(directory).canonicalize()?;
    place(&downloads, &LockedPackage(package.data()), cwd, &root)?;
    Ok(package.pretty_version.clone())
}

/// `installRootPackage`'s error when no version of the package fits: whether one would without the platform checks,
/// else without the cooldown (`ready` holds the candidates past it, `all` every one).
fn not_found(
    wanted: &Wanted,
    mut ready: Candidates,
    all: Vec<usize>,
    platform: &Platform,
) -> anyhow::Error {
    let asked = match &wanted.version {
        Some(v) => format!("version {v}"),
        None => format!("stability {}", wanted.stability),
    };
    let message = format!("Could not find package {} with {asked}", wanted.name);
    if wanted.ignore != IgnorePlatform::All
        && (best_candidate(
            &ready.arena,
            &ready.found,
            platform,
            &IgnorePlatform::All,
            &|_| false,
        )
        .chosen)
            .is_some()
    {
        return anyhow::anyhow!(
            "{message} in a version installable using your PHP version, PHP extensions and Composer version."
        );
    }
    let cooled = ready.found.len() != all.len() && {
        ready.found = all;
        (best_candidate(
            &ready.arena,
            &ready.found,
            platform,
            &wanted.ignore,
            &|_| false,
        )
        .chosen)
            .is_some()
    };
    if cooled {
        return anyhow::anyhow!(
            "{message} that is past the cooldown period configured in \"policy.cooldown\". To exempt the package from the cooldown policy, add it to the \"policy.cooldown.ignore\" config, or run the command with --no-cooldown for a one-off bypass."
        );
    }
    anyhow::anyhow!("{message}.")
}

impl CreateProjectArgs {
    /// The repositories `execute` passes on: those of `--repository`, else the deprecated `--repository-url`.
    fn repositories(&self) -> Vec<&String> {
        if self.repository.is_empty() {
            self.repository_url.iter().collect()
        } else {
            self.repository.iter().collect()
        }
    }
}

/// The rest of `installProject`, in the project at `root`: the new one, as its root package at the version the
/// package was installed at, or (without a package) the one in the current directory. `post-root-package-install`,
/// the install (an update first without a lock), then `post-create-project-cmd`.
fn install_dependencies(
    a: &CreateProjectArgs,
    mut install: InstallArgs,
    root: &Path,
    pretty_version: Option<&str>,
    started: Instant,
) -> Result<Exit> {
    if let Some(version) = pretty_version {
        std::env::set_current_dir(root)?;
        if root.join("composer.json").exists() {
            pun_packages::env::set("COMPOSER", None);
        }
        pun_packages::env::set("COMPOSER_ROOT_VERSION", Some(version.to_string()));
    }
    install.working_dir = Some(root.to_path_buf());
    let mut project = project(Some(&root.to_path_buf()), true)?;
    // Composer edits the new composer.json here, before its first event, and loads the project again.
    let file = root.join("composer.json");
    let repositories = a.add_repository && !a.repositories().is_empty();
    if repositories {
        add_repositories(a, &file)?;
    }
    for required in &a.require {
        let mut words = required.split(':');
        let name = words.next().unwrap_or_default();
        let constraint = words.next().unwrap_or("*");
        edit_link(&file, "require", name, constraint)?;
    }
    if repositories || !a.require.is_empty() {
        if root.join("composer.lock").is_file() {
            std::fs::remove_file(root.join("composer.lock"))?;
        }
        project = crate::install::project(Some(&root.to_path_buf()), true)?;
    }
    events(project.dispatch(&install, "post-root-package-install"))?;
    if !a.no_install {
        // `createAuditConfig`: Composer checks the format only as it sets the install up.
        let formats = crate::composer_audit::FORMATS;
        if let Some(format) = &install.audit_format
            && !formats.contains(&format.as_str())
        {
            bail!("--audit-format must be one of {}.", formats.join(", "));
        }
        let exit = match project.lock.take() {
            None => {
                let mut plan = crate::update::Plan::default();
                plan.resolve.no_cooldown = a.no_cooldown;
                crate::update::update_and_install(&mut project, &plan, &install, started)?
            }
            Some(lock) => install_locked(&project, &lock, &install, started, false)?,
        };
        if exit != Exit::Success {
            return Ok(exit);
        }
    }
    rewrite_self_version(root)?;
    events(project.dispatch(&install, "post-create-project-cmd"))?;
    Ok(Exit::Success)
}

/// `JsonConfigSource::addLink`: `name` at `constraint` in composer.json's `kind`, in place where Composer's
/// `JsonManipulator` can, else in the file written again.
fn edit_link(file: &Path, kind: &str, name: &str, constraint: &str) -> Result<()> {
    let text = std::fs::read_to_string(file)?;
    std::fs::write(file, json_set(&text, kind, "", name, constraint, false)?)?;
    Ok(())
}

/// The end of `installProject` for a package not installed from source: each link of the root package whose
/// constraint is `self.version` (its target in lowercase, as Composer loads it; Composer refuses a root whose link
/// targets aren't) set to the root's version as `RootPackageLoader` reads it: composer.json's `version`, else
/// `COMPOSER_ROOT_VERSION` (the version installed), else git's, else `1.0.0+no-version-set`.
fn rewrite_self_version(root: &Path) -> Result<()> {
    let file = root.join("composer.json");
    let manifest: Map<String, Value> = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    let env = |k: &str| pun_packages::env::var(k);
    let version = match manifest.get("version").and_then(Value::as_str) {
        Some(v) => v.to_string(),
        None => pun_packages::installed::root(&manifest, root, &env).pretty_version,
    };
    let (file, version) = (file.as_path(), version.as_str());
    for kind in ["require", "conflict", "provide", "replace", "require-dev"] {
        let Some(links) = manifest.get(kind).and_then(Value::as_object) else {
            continue;
        };
        for (target, constraint) in links {
            if constraint == "self.version" {
                edit_link(file, kind, &target.to_ascii_lowercase(), version)?;
            }
        }
    }
    Ok(())
}

/// `installProject`'s `--add-repository`: each `--repository` added to the new composer.json as
/// `JsonConfigSource::addRepository` does, first and named by `generateRepositoryName`, or last as `packagist.org`
/// for one that turns it off.
fn add_repositories(a: &CreateProjectArgs, file: &Path) -> Result<()> {
    let global = crate::update::global_config()?;
    for (index, repository) in a.repositories().into_iter().enumerate() {
        let config = config_from_string(repository)?;
        if config.get("type").and_then(Value::as_str) == Some("filesystem") {
            // Composer writes `{"type": "filesystem", "json": {}}`, which its schema refuses: it puts the file back.
            bail!("{FILESYSTEM_SCHEMA}");
        }
        let text = std::fs::read_to_string(file)?;
        let manifest: Value = serde_json::from_str(&text)?;
        let existing = repository_keys(&[
            global.as_ref().and_then(|g| g.get("repositories")),
            manifest.get("repositories"),
        ]);
        let off = |key: &str| config.len() == 1 && config.get(key) == Some(&Value::Bool(false));
        let mut manipulator = Manipulator::new(&text);
        let added = if off("packagist") || off("packagist.org") {
            // Composer leaves `$append` at its default here: last.
            manipulator.add_repository("packagist.org", &Php::Scalar(false.into()), true)
        } else {
            let name = repository_name(index, &config, &existing);
            manipulator.add_repository(&name, &Php::assoc(&Value::Object(config)), false)
        };
        anyhow::ensure!(
            added,
            "Can't add the repository to {}: its `repositories` is neither a list nor an object",
            file.display()
        );
        std::fs::write(file, manipulator.text())?;
    }
    Ok(())
}

/// The keys of `Config::getRepositories` after `Config::merge` of each `repositories` in turn (the global config's,
/// then the project's), over the defaults.
fn repository_keys(sources: &[Option<&Value>]) -> Vec<String> {
    let env: pun_packages::composer_config::Env = std::rc::Rc::new(pun_packages::env::var);
    let mut config = pun_packages::composer_config::Config::new(None, env);
    for repositories in sources.iter().flatten() {
        let data = Php::assoc(&serde_json::json!({ "repositories": repositories }));
        config.merge(&data, "unknown");
    }
    config.repository_names()
}

/// `RepositoryFactory::generateRepositoryName`: the repository's URL without `http://` or `https://`, else its
/// index; with `2` appended while `existing` has the name.
fn repository_name(index: usize, config: &Map<String, Value>, existing: &[String]) -> String {
    let scheme = pcre2::bytes::RegexBuilder::new()
        .caseless(true)
        .build(r"^https?://")
        .expect("valid pattern");
    let mut name = match config.get("url").and_then(Value::as_str) {
        Some(url) => match scheme.find(url.as_bytes()) {
            Ok(Some(m)) => url[m.end()..].to_string(),
            _ => url.to_string(),
        },
        None => index.to_string(),
    };
    while existing.contains(&name) {
        name.push('2');
    }
    name
}

/// An event's scripts ended: a failed script's exit code ends the run, as in Composer.
fn events(result: pun_packages::error::Result<()>) -> Result<()> {
    crate::composer::finish(result, false).map(|_| ())
}

/// `parseNameVersionPairs` of the package argument: its name in lowercase and its version, which the version
/// argument, when given, replaces. A version PHP reads as false (`""` or `"0"`) is none: Composer then looks the
/// package up without a constraint, at the stability `parseStability` gives it (stable).
fn package_and_version(spec: &str, version: Option<&str>) -> (String, Option<String>) {
    let falsy = |v: &String| v.is_empty() || v == "0";
    let pairs = name_version_pairs(&[spec.to_string()]);
    let (name, from_spec) = pairs.into_iter().next().unwrap_or((spec.to_string(), None));
    let version = (version.map(String::from).filter(|v| !falsy(v)))
        .or(from_spec)
        .filter(|v| !falsy(v));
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

/// `RepositoryFactory::configFromString`: a URL starting `http` is a Composer repository, a `.json` file a
/// `filesystem` one ([`json_file`]), a JSON object is the repository's config.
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
        return json_file(repository);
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

/// A `.json` file as `configFromString` reads it (from the current directory): one that lists packages inline
/// (`packages`, `includes` or `provider-includes`) is a Composer repository in the v1 format, which Pun doesn't read
/// yet; any other is a `filesystem` repository, whose packages (the file's list, or its `packages`, as
/// `FilesystemRepository` reads them) this keeps under `package` for the lookup. Composer would write it to
/// composer.json with its `json` as an empty object.
fn json_file(repository: &str) -> Result<Map<String, Value>> {
    let text = std::fs::read_to_string(repository).map_err(|e| {
        let reason = match e.kind() {
            std::io::ErrorKind::NotFound => "No such file or directory".to_string(),
            _ => e.to_string(),
        };
        // Composer reports it twice: `RemoteFilesystem`'s error, and `JsonFile`'s around it.
        let message = format!(
            "The \"{repository}\" file could not be downloaded: Failed to open stream: {reason}"
        );
        anyhow::anyhow!(message.clone()).context(message)
    })?;
    let data: Value = serde_json::from_str(&text)
        .with_context(|| format!("\"{repository}\" does not contain valid JSON"))?;
    let listed = |key: &str| data.get(key).is_some_and(|v| !empty(v));
    if listed("packages") || listed("includes") || listed("provider-includes") {
        bail!(
            "{repository} is a Composer repository in the v1 format (it lists its packages inline), which Pun does not read yet"
        );
    }
    let packages = match data.get("packages").unwrap_or(&data) {
        Value::Array(list) => list.clone(),
        Value::Object(map) => map.values().cloned().collect(),
        _ => bail!(
            "Invalid repository data in {repository}, packages could not be loaded: [UnexpectedValueException] Could not parse package list from the repository"
        ),
    };
    let mut config = Map::new();
    config.insert("type".into(), "filesystem".into());
    config.insert("json".into(), Value::Object(Map::new()));
    config.insert("package".into(), Value::Array(packages));
    Ok(config)
}

/// PHP's `empty()`: null, false, 0, an empty string or `"0"`, and an empty array.
fn empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty() || s == "0",
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

/// A repository to look the package up in, as `installRootPackage` takes it: `None` for `{"packagist.org": false}`,
/// which it passes over; a `filesystem` one's packages as a `package` repository; and a path repository without
/// `symlink` copied, not linked.
fn lookup_config(repository: &str) -> Result<Option<Map<String, Value>>> {
    let mut config = config_from_string(repository)?;
    if config.get("type").and_then(Value::as_str) == Some("filesystem") {
        config.remove("json");
        config.insert("type".into(), "package".into());
        return Ok(Some(config));
    }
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

/// Puts the package's files in `target`, as Composer's `ProjectInstaller` downloads them: a path dist linked, or
/// copied (with `symlink: false`, as a path repository's lookup sets it), any other dist archive unpacked.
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
            // `PathDownloader::computeAllowedStrategies`: `symlink` decides, else `COMPOSER_MIRROR_PATH_REPOS`.
            let mirror = match (package.0.get("transport-options")).and_then(|t| t.get("symlink")) {
                Some(Value::Bool(symlink)) => !symlink,
                _ => pun_packages::php::truthy(
                    std::env::var("COMPOSER_MIRROR_PATH_REPOS").ok().as_deref(),
                ),
            };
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
    use serde_json::json;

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
        // PHP's `!$packageVersion`: "0" is no version, so the one after the name stays.
        assert_eq!(
            p("acme/app:^1.0", Some("0")),
            ("acme/app".into(), Some("^1.0".into()))
        );
        assert_eq!(p("acme/app:0", None), ("acme/app".into(), None));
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
        assert!(
            c("missing.json")
                .unwrap_err()
                .contains("file could not be downloaded")
        );
        assert!(
            c("{nope")
                .unwrap_err()
                .contains("does not contain valid JSON")
        );
        assert!(c("[1]").is_err());
    }

    /// PHP's `empty()` on JSON values (expected values from `php -r 'var_export(empty($v))'`).
    #[test]
    fn empty_as_php() {
        for (v, want) in [
            (json!(null), true),
            (json!(false), true),
            (json!(true), false),
            (json!(0), true),
            (json!(0.0), true),
            (json!(1), false),
            (json!(""), true),
            (json!("0"), true),
            (json!("0.0"), false),
            (json!(" "), false),
            (json!([]), true),
            (json!({}), true),
            (json!([0]), false),
        ] {
            assert_eq!(empty(&v), want, "{v}");
        }
    }

    /// `configFromString` on a `.json` file: a list of packages, or an empty `packages`, is a `filesystem` repository
    /// (`FilesystemRepository` reads the list, or `packages`); one that lists its packages inline is a v1 Composer
    /// repository, which Pun refuses; and what can't be a package list is Composer's error.
    #[test]
    fn reads_json_files_as_composer() {
        let dir = std::env::temp_dir().join(format!("pun-json-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            path.to_string_lossy().into_owned()
        };
        let packages = |path: &str| config_from_string(path).map(|c| c["package"].clone());
        let a = json!({"name": "acme/a", "version": "1.0.0"});
        assert_eq!(
            packages(&file("list.json", &json!([a]).to_string())).unwrap(),
            json!([a])
        );
        assert_eq!(
            packages(&file("keyed.json", &json!({"x": a}).to_string())).unwrap(),
            json!([a])
        );
        assert_eq!(
            packages(&file("empty.json", r#"{"packages": [], "dev": true}"#)).unwrap(),
            json!([])
        );
        let refused = |path: &str| config_from_string(path).unwrap_err().to_string();
        assert!(
            refused(&file(
                "v1.json",
                &json!({"packages": {"acme/a": {"1.0.0": a}}}).to_string()
            ))
            .contains("v1 format")
        );
        assert!(
            refused(&file("includes.json", r#"{"includes": {"x.json": {}}}"#))
                .contains("v1 format")
        );
        assert!(
            refused(&file("scalar.json", "3"))
                .contains("Could not parse package list from the repository")
        );
        assert!(refused(&file("broken.json", "{")).contains("does not contain valid JSON"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Composer 2.11.2's `generateRepositoryName` over the keys `Config::merge` leaves from the global config's
    /// `repositories` and then the project's (expected values from running both in the pinned composer.phar).
    #[test]
    fn names_repositories_as_composer() {
        let name = |global: Value, local: Value, index: usize, repo: Value| {
            let existing = repository_keys(&[Some(&global), Some(&local)]);
            repository_name(index, repo.as_object().unwrap(), &existing)
        };
        assert_eq!(
            name(
                json!([{"packagist.org": false}]),
                json!([{"type": "package", "package": []}, {"type": "path", "url": "x"}]),
                0,
                json!({"type": "package", "package": []})
            ),
            "02"
        );
        assert_eq!(
            name(
                Value::Null,
                json!({"repo.example.com": {"type": "composer", "url": "https://repo.example.com"}}),
                0,
                json!({"type": "composer", "url": "HTTPS://repo.example.com"})
            ),
            "repo.example.com2"
        );
        assert_eq!(
            name(
                Value::Null,
                Value::Null,
                1,
                json!({"type": "path", "url": "../src/*"})
            ),
            "../src/*"
        );
        assert_eq!(
            name(
                json!([{"type": "vcs", "url": "a"}]),
                json!([{"type": "vcs", "url": "b"}, false]),
                1,
                json!({"type": "vcs"})
            ),
            "12"
        );
        assert_eq!(
            name(
                Value::Null,
                json!({"packagist": {"type": "composer", "url": "https://mirror"}}),
                0,
                json!({"type": "composer", "url": "packagist.org"})
            ),
            "packagist.org2"
        );
        assert_eq!(
            name(
                json!([{"packagist": false}]),
                Value::Null,
                0,
                json!({"type": "composer", "url": "packagist.org"})
            ),
            "packagist.org"
        );
        assert_eq!(
            name(
                Value::Null,
                json!([{"type": "composer", "url": "https://repo.packagist.org"}]),
                0,
                json!({"type": "composer", "url": "packagist.org"})
            ),
            "packagist.org"
        );
    }
}

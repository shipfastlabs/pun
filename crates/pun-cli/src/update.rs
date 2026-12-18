use crate::Exit;
use crate::install::{InstallArgs, Project, fetcher, install_locked, project};
use crate::render::{Look, Role};
use anyhow::{Context, Result, bail};
use pun_packages::fetch::{self, composer_dirs};
use pun_packages::lock::Lock;
use pun_packages::manifest_edit::{BumpScope, bump, json_remove, json_set, name_version_pairs};
use pun_packages::resolver::pool::Transitive;
use pun_packages::resolver::{self, Options, Resolution, explain, locker, platform, repos};
use pun_packages::version::{IgnorePlatform, compare, is_platform, name_matches, normalize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct UpdateArgs {
    /// The packages to update (`vendor/*` patterns too); without any, every package is resolved again.
    /// `vendor/name:constraint` also adds a temporary constraint, as --with does.
    packages: Vec<String>,
    #[command(flatten)]
    resolve: ResolveArgs,
    /// Resolve and print the changes without writing the lock or installing.
    #[arg(long)]
    dry_run: bool,
    /// A temporary constraint for this update (`vendor/name:^1.2`, patterns too), without editing composer.json;
    /// repeatable.
    #[arg(long, value_name = "PACKAGE:CONSTRAINT")]
    with: Vec<String>,
    /// Only refresh the lock's hash, keeping every locked package.
    #[arg(long)]
    lock: bool,
    /// Only take patch releases of the locked packages.
    #[arg(long)]
    patch_only: bool,
    /// Pick the packages to update from a list.
    #[arg(short = 'i', long)]
    interactive: bool,
    /// Update only the packages composer.json requires, not their dependencies.
    #[arg(long)]
    root_reqs: bool,
    /// After the update, raise composer.json's constraints to the installed versions: `dev` (require-dev only),
    /// `no-dev` (require only) or all.
    #[arg(long, value_name = "TYPE", num_args = 0..=1, default_missing_value = "all")]
    bump_after_update: Option<String>,
    /// Has no effect (deprecated in Composer).
    #[arg(long)]
    dev: bool,
    /// Has no effect (deprecated in Composer).
    #[arg(long)]
    no_suggest: bool,
    #[command(flatten)]
    install: InstallArgs,
}

#[derive(clap::Args, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct ResolveArgs {
    /// Also update the named packages' dependencies, except those the project requires itself.
    #[arg(short = 'w', long)]
    with_dependencies: bool,
    /// Also update the named packages' dependencies, the project's own requirements included.
    #[arg(short = 'W', long)]
    with_all_dependencies: bool,
    /// Prefer the lowest version each requirement allows (to test the declared minimums).
    #[arg(long)]
    prefer_lowest: bool,
    /// Prefer stable versions over unstable ones where both satisfy a requirement.
    #[arg(long)]
    prefer_stable: bool,
    /// Keep the locked version of every package not named, where the requirements allow.
    #[arg(short = 'm', long)]
    minimal_changes: bool,
    /// Write the lock but leave vendor/ as it is.
    #[arg(long)]
    no_install: bool,
    /// Turn off the cooldown policy's blocking for this run.
    #[arg(long)]
    pub(crate) no_cooldown: bool,
    /// Skip the audit of the new lock (also `COMPOSER_NO_AUDIT=1`).
    #[arg(long)]
    no_audit: bool,
}

#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct RequireArgs {
    /// Packages to add: `vendor/name`, `vendor/name:^1.2` or `vendor/name ^1.2`. Without a version, the newest that
    /// resolves is written as `^major.minor`.
    #[arg(required = true)]
    packages: Vec<String>,
    /// Add them to require-dev.
    #[arg(long)]
    dev: bool,
    /// Keep the section sorted (the `sort-packages` setting does this always).
    #[arg(long)]
    sort_packages: bool,
    /// Edit the manifest without resolving or installing.
    #[arg(long)]
    no_update: bool,
    /// In a workspace, the member whose manifest to edit; the default is the member holding the current directory,
    /// else the root.
    #[arg(short = 'p', long = "package", value_name = "MEMBER")]
    member: Option<String>,
    /// Resolve and print the changes, and write nothing.
    #[arg(long)]
    dry_run: bool,
    /// Write the exact version picked instead of `^major.minor` (only for a `project`, or with --dev).
    #[arg(long)]
    fixed: bool,
    /// Install without the dev dependencies after the update.
    #[arg(long)]
    update_no_dev: bool,
    /// The same as --with-dependencies.
    #[arg(long, hide = true)]
    update_with_dependencies: bool,
    /// The same as --with-all-dependencies.
    #[arg(long, hide = true)]
    update_with_all_dependencies: bool,
    /// Has no effect (deprecated in Composer).
    #[arg(long)]
    no_suggest: bool,
    #[command(flatten)]
    resolve: ResolveArgs,
    #[command(flatten)]
    install: InstallArgs,
}

#[derive(clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct RemoveArgs {
    /// Packages to remove (`vendor/*` patterns too), from require (require-dev with --dev).
    #[arg(required_unless_present = "unused")]
    packages: Vec<String>,
    /// Remove them from require-dev.
    #[arg(long)]
    dev: bool,
    /// Resolve and print the changes, and write nothing.
    #[arg(long)]
    dry_run: bool,
    /// Also remove the locked packages nothing requires any more.
    #[arg(long)]
    unused: bool,
    /// Install without the dev dependencies after the update.
    #[arg(long)]
    update_no_dev: bool,
    /// Update only the removed packages, not their dependencies too.
    #[arg(long)]
    no_update_with_dependencies: bool,
    /// Has no effect: the dependencies are updated too by default.
    #[arg(long, hide = true)]
    update_with_dependencies: bool,
    /// The same as --with-all-dependencies.
    #[arg(long, hide = true)]
    update_with_all_dependencies: bool,
    /// Edit the manifest without resolving or installing.
    #[arg(long)]
    no_update: bool,
    /// In a workspace, the member whose manifest to edit; the default is the member holding the current directory,
    /// else the root.
    #[arg(short = 'p', long = "package", value_name = "MEMBER")]
    member: Option<String>,
    #[command(flatten)]
    resolve: ResolveArgs,
    #[command(flatten)]
    install: InstallArgs,
}

impl UpdateArgs {
    pub(crate) fn common(&self) -> &crate::composer::Common {
        &self.install.common
    }
}

impl RequireArgs {
    pub(crate) fn common(&self) -> &crate::composer::Common {
        &self.install.common
    }
}

impl RemoveArgs {
    pub(crate) fn common(&self) -> &crate::composer::Common {
        &self.install.common
    }
}

impl ResolveArgs {
    /// The options Composer's environment variables turn on where the flag isn't given (`BaseCommand::initialize`):
    /// `COMPOSER_PREFER_STABLE`, `COMPOSER_PREFER_LOWEST`, `COMPOSER_MINIMAL_CHANGES`, `COMPOSER_WITH_DEPENDENCIES` and
    /// `COMPOSER_WITH_ALL_DEPENDENCIES`, each truthy as PHP's `(bool)`. Composer's `remove` has only
    /// `--minimal-changes` and `--with-all-dependencies` of these, so the others don't apply to it. The install
    /// options' variables apply too ([`InstallArgs::apply_env`]).
    pub(crate) fn apply_env(&mut self, install: &mut InstallArgs, remove: bool) {
        let env = |k: &str| std::env::var(k).ok();
        install.apply_env(&env);
        let on = |k: &str| pun_packages::php::truthy(env(k).as_deref());
        self.minimal_changes |= on("COMPOSER_MINIMAL_CHANGES");
        self.with_all_dependencies |= on("COMPOSER_WITH_ALL_DEPENDENCIES");
        self.no_audit |= on("COMPOSER_NO_AUDIT");
        // An update, a require and a remove audit what they lock unless told not to (`createAuditConfig`).
        install.audit = !self.no_audit;
        if !remove {
            self.prefer_stable |= on("COMPOSER_PREFER_STABLE");
            self.prefer_lowest |= on("COMPOSER_PREFER_LOWEST");
            self.with_dependencies |= on("COMPOSER_WITH_DEPENDENCIES");
        }
    }
}

/// What one resolution is asked for.
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) allow_list: Vec<String>,
    pub(crate) resolve: ResolveArgs,
    /// The transitive rule when no flag names one: `require` and `remove` update the dependencies too.
    pub(crate) transitive: Transitive,
    pub(crate) dry_run: bool,
    /// `--with` and `--patch-only`'s temporary constraints.
    pub(crate) temporary: Vec<(String, pun_packages::constraint::Constraint)>,
    /// `update`'s bump after a successful update (`--bump-after-update`, else `config.bump-after-update`).
    pub(crate) bump: Option<BumpScope>,
}

/// A manifest edit, written once the update resolves.
struct Edit {
    path: PathBuf,
    text: String,
    original: Option<String>,
}

pub(crate) fn run(mut a: UpdateArgs) -> Result<Exit> {
    let started = Instant::now();
    if a.dev {
        eprintln!(" ! --dev has no effect: dev packages are installed unless --no-dev");
    }
    if a.no_suggest {
        eprintln!(" ! --no-suggest has no effect");
    }
    a.resolve.apply_env(&mut a.install, false);
    let mut project = project(a.install.working_dir.as_ref(), false)?;
    // `UpdateCommand::execute`, in its order: the temporary constraints, then the package list.
    let mut reqs = with_requirements(&a.with)?;
    for package in &mut a.packages {
        if let Some(at) = package
            .find([' ', '=', ':'])
            .filter(|&at| at > 0 && at + 1 < package.len())
        {
            reqs.extend(with_requirements(std::slice::from_ref(package))?);
            package.truncate(at);
        }
    }
    let mut temporary = temporary_constraints(&project.manifest, &reqs)?;
    if a.patch_only {
        let Some(lock) = &project.lock else {
            bail!("patch-only can only be used with a lock file present");
        };
        temporary.extend(patch_only(lock)?);
    }
    if a.interactive {
        a.packages = pick_interactively(&mut project, &a)?;
    }
    if a.root_reqs {
        let mut requires: Vec<String> = section_names(&project.manifest, "require");
        if !a.install.no_dev {
            requires.extend(section_names(&project.manifest, "require-dev"));
        }
        a.packages = if a.packages.is_empty() {
            requires
        } else {
            a.packages
                .into_iter()
                .filter(|p| requires.contains(p))
                .collect()
        };
    }
    // `lock`, `nothing` and `mirrors` are not package names: they ask for the lock's metadata alone.
    let before = a.packages.len();
    a.packages
        .retain(|p| !["lock", "nothing", "mirrors"].contains(&p.as_str()));
    let mirrors = a.lock || a.packages.len() != before;
    if mirrors && !a.packages.is_empty() {
        bail!(
            "You cannot simultaneously update only a selection of packages and regenerate the lock file metadata."
        );
    }
    if mirrors && project.lock.is_none() {
        bail!(
            "Cannot update lock file information without a lock file present. Run `pun update` to generate a lock file."
        );
    }
    if let Some(lock) = &project.lock {
        for name in a.packages.iter().filter(|n| !n.contains('*')) {
            let locked = (lock.all()).any(|p| p.pretty_name().eq_ignore_ascii_case(name));
            if !locked {
                eprintln!(" ! {name} is not in the lock, so there is nothing of it to update");
            }
        }
    }
    let plan = Plan {
        // Every locked package stays as it is: an allow list that names none of them.
        allow_list: if mirrors {
            vec!["lock".into()]
        } else {
            a.packages
        },
        resolve: a.resolve,
        dry_run: a.dry_run,
        temporary,
        // `UpdateCommand`: no bump after `--lock`; `--bump-after-update` wins over the config.
        bump: if mirrors {
            None
        } else if let Some(flag) = &a.bump_after_update {
            BumpScope::from_config(Some(&Value::String(flag.clone())))
        } else {
            bump_config(&project.manifest)?
        },
        ..Plan::default()
    };
    update_and_install(&mut project, &plan, &a.install, started)
}

/// `BaseCommand::formatRequirements`: `vendor/name:constraint` pairs, each with a constraint.
fn with_requirements(args: &[String]) -> Result<Vec<(String, String)>> {
    let mut out = vec![];
    for (name, version) in name_version_pairs(args) {
        let Some(version) = version else {
            bail!("Option {name} is missing a version constraint, use e.g. {name}:^1.0");
        };
        if version.contains('@') || version.contains('#') {
            bail!(
                "{name}:{version}: a stability flag or a reference in a temporary constraint is not supported yet; add it to composer.json instead"
            );
        }
        out.push((name.to_ascii_lowercase(), version));
    }
    Ok(out)
}

/// The names a link section of composer.json lists, in lowercase.
fn section_names(manifest: &Map<String, Value>, section: &str) -> Vec<String> {
    (manifest
        .get(section)
        .and_then(Value::as_object)
        .into_iter()
        .flatten())
    .map(|(k, _)| k.to_ascii_lowercase())
    .collect()
}

/// `UpdateCommand`'s temporary constraints: each must meet the root's own constraint of the package it names (a
/// pattern names the root requirements it matches).
fn temporary_constraints(
    manifest: &Map<String, Value>,
    reqs: &[(String, String)],
) -> Result<Vec<(String, pun_packages::constraint::Constraint)>> {
    use pun_packages::constraint::parse;
    let mut root = vec![];
    for section in ["require", "require-dev"] {
        for (name, c) in (manifest.get(section).and_then(Value::as_object))
            .into_iter()
            .flatten()
        {
            if let Some(c) = c.as_str() {
                root.push((name.to_ascii_lowercase(), c.to_string()));
            }
        }
    }
    let mut out = vec![];
    for (package, constraint) in reqs {
        let parsed = parse(constraint)?;
        if package.contains('*') {
            for (name, pretty) in root.iter().filter(|(n, _)| name_matches(package, n)) {
                if !parsed.matches(&parse(pretty)?) {
                    bail!(
                        "The temporary constraint \"{constraint}\" for \"{package}\" matching \"{name}\" must be a subset of the constraint in your composer.json ({pretty})"
                    );
                }
                out.push((name.clone(), parsed.clone()));
            }
        } else {
            if let Some((_, pretty)) = root.iter().find(|(n, _)| n == package)
                && !parsed.matches(&parse(pretty)?)
            {
                bail!(
                    "The temporary constraint \"{constraint}\" for \"{package}\" must be a subset of the constraint in your composer.json ({pretty})\nRun `pun require {package}` or `pun require {package}:{constraint}` instead to replace the constraint"
                );
            }
            out.push((package.clone(), parsed));
        }
    }
    Ok(out)
}

/// `--patch-only`: `~major.minor.patch` of each locked package that has a stable numeric version.
fn patch_only(lock: &Lock) -> Result<Vec<(String, pun_packages::constraint::Constraint)>> {
    let mut out = vec![];
    for p in lock.all() {
        let version = normalize(p.version()).unwrap_or_else(|_| p.version().to_string());
        if version.starts_with("dev-") || version.ends_with("-dev") {
            continue;
        }
        let parts: Vec<&str> = version.splitn(4, '.').collect();
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        // `^(\d+\.\d+\.\d+)`: the third part's leading digits.
        let third: String = parts
            .get(2)
            .map_or("", |t| *t)
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if parts.len() < 3 || !numeric(parts[0]) || !numeric(parts[1]) || third.is_empty() {
            continue;
        }
        let constraint = format!("~{}.{}.{third}", parts[0], parts[1]);
        out.push((p.name(), pun_packages::constraint::parse(&constraint)?));
    }
    Ok(out)
}

/// `UpdateCommand::getPackagesInteractively`: the locked packages (matching the named ones), to pick from; Composer
/// asks only in a terminal.
fn pick_interactively(project: &mut Project, a: &UpdateArgs) -> Result<Vec<String>> {
    if !crate::composer::interactive() {
        bail!("--interactive cannot be used in non-interactive terminals.");
    }
    let names: Vec<String> = (project.lock.iter().flat_map(Lock::all))
        .map(|p| p.pretty_name().to_string())
        .filter(|n| {
            a.packages.is_empty()
                || (a.packages.iter())
                    .any(|p| name_matches(&p.to_ascii_lowercase(), &n.to_ascii_lowercase()))
        })
        .collect();
    let mut names = if names.is_empty() {
        (project
            .manifest
            .get("require")
            .and_then(Value::as_object)
            .into_iter()
            .flatten())
        .chain(
            project
                .manifest
                .get("require-dev")
                .and_then(Value::as_object)
                .into_iter()
                .flatten(),
        )
        .map(|(k, _)| k.clone())
        .filter(|k| !is_platform(k))
        .collect()
    } else {
        names
    };
    names.sort_by_key(|n| n.to_ascii_lowercase());
    if names.is_empty() {
        bail!("Could not find any package with new versions available");
    }
    let theme = crate::init::theme();
    let term = dialoguer::console::Term::stderr();
    let chosen = dialoguer::MultiSelect::with_theme(&theme)
        .with_prompt("Select packages")
        .items(&names)
        .interact_on_opt(&term)?
        .unwrap_or_default();
    let chosen: Vec<String> = chosen.into_iter().map(|i| names[i].clone()).collect();
    let noun = if chosen.len() == 1 {
        "package"
    } else {
        "packages"
    };
    let go = dialoguer::Confirm::with_theme(&theme)
        .with_prompt(format!(
            "Would you like to continue and update the above {noun}?"
        ))
        .default(true)
        .interact_on(&term)?;
    if !go {
        bail!("Installation aborted.");
    }
    Ok(chosen)
}

/// Resolves the project, prints what changes, writes the lock and installs it.
pub(crate) fn update_and_install(
    project: &mut Project,
    plan: &Plan,
    a: &InstallArgs,
    started: Instant,
) -> Result<Exit> {
    pre_update(project, a, plan)?;
    let (resolution, options) = match resolve(project, plan, a)? {
        Ok(r) => r,
        Err(problems) => return Ok(print_problems(&problems)),
    };
    let lock = locker::lock(&resolution, &project.manifest, &options);
    std::thread::spawn(move || drop(resolution));
    finish(project, plan, a, started, lock, None)
}

fn pre_update(project: &Project, a: &InstallArgs, plan: &Plan) -> Result<()> {
    if plan.dry_run {
        return Ok(());
    }
    Ok(project.dispatch(a, "pre-update-cmd")?)
}

/// The global config.json, when there is one. As Composer, one that can't be read or isn't JSON stops the run: its
/// repositories and policy would otherwise be dropped without a word.
pub(crate) fn global_config() -> Result<Option<Map<String, Value>>> {
    let Some((home, _)) = composer_dirs() else {
        return Ok(None);
    };
    let path = home.join("config.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
    };
    match serde_json::from_str(&text)
        .with_context(|| format!("{} does not contain valid JSON", path.display()))?
    {
        Value::Object(m) => Ok(Some(m)),
        _ => bail!("{} does not contain a JSON object", path.display()),
    }
}

/// The packages and the options they were resolved with, or the problems in sentences.
type Resolved = std::result::Result<(Resolution, Options), Vec<Vec<String>>>;

/// The project resolved.
fn resolve(project: &Project, plan: &Plan, a: &InstallArgs) -> Result<Resolved> {
    let r = &plan.resolve;
    let transitive = if r.with_all_dependencies {
        Transitive::All
    } else if r.with_dependencies {
        Transitive::Dependencies
    } else {
        plan.transitive
    };
    let options = Options {
        allow_list: plan.allow_list.clone(),
        transitive,
        prefer_stable: r.prefer_stable,
        prefer_lowest: r.prefer_lowest,
        minimal_changes: r.minimal_changes,
        ignore_platform: IgnorePlatform::new(a.ignore_platform_req.clone(), a.ignore_platform_reqs),
        temporary: plan.temporary.clone(),
    };
    let php = crate::install::php_binary();
    let overrides = (project.manifest.get("config"))
        .and_then(|c| c.get("platform"))
        .and_then(Value::as_object);
    let platform = platform::detect(&php, overrides, crate::composer::pun_cache().as_deref())?;
    let fetcher = fetcher(&project.root, &project.manifest);
    let global = global_config()?;
    let env = a.env(r.no_cooldown);
    // The global config's policy applies under the project's, as Composer merges the two configs.
    let mut manifest = std::borrow::Cow::Borrowed(&project.manifest);
    if let Some(Value::Object(g)) = global.as_ref().and_then(|g| g.get("config")) {
        let project_config = project.manifest.get("config").and_then(Value::as_object);
        let merged = resolver::filters::merge_config(g, project_config);
        if project_config != Some(&merged) && !merged.is_empty() {
            manifest
                .to_mut()
                .insert("config".into(), Value::Object(merged));
        }
    }
    let kept = (project.lock.as_ref()).filter(|_| !plan.allow_list.is_empty());
    let repositories = repos::open_keeping(
        &project.root,
        &project.manifest,
        global.as_ref().and_then(|g| g.get("repositories")),
        &fetcher,
        &env,
        kept,
    )?;
    let resolved = resolver::resolve(
        &manifest,
        platform,
        repositories,
        project.lock.as_ref(),
        &options,
        &env,
    )?;
    Ok(match resolved {
        Ok(resolution) => Ok((resolution, options)),
        Err(failure) => Err(explain::explain(&failure, &project.manifest)),
    })
}

/// Prints why the requirements don't resolve; the exit code, 2 as Composer's.
fn print_problems(problems: &[Vec<String>]) -> Exit {
    let look = Look::stderr(crate::composer::color());
    let cross = look.paint(Role::Error, look.glyph("✖", "x"));
    eprintln!("{cross} The requirements can't be resolved:");
    for (i, lines) in problems.iter().enumerate() {
        eprintln!("\n  Problem {}", i + 1);
        for l in lines {
            eprintln!("    - {l}");
        }
    }
    Exit::RunError
}

/// Prints the changes, writes the manifest edit and the lock, then installs; a failed install after an edit puts
/// both files back.
fn finish(
    project: &mut Project,
    plan: &Plan,
    a: &InstallArgs,
    started: Instant,
    lock: Lock,
    edit: Option<Edit>,
) -> Result<Exit> {
    print_changes(project.lock.as_ref(), &lock);
    if plan.dry_run {
        return match plan.bump {
            Some(scope) => {
                let old = project.lock.take();
                let code = bump_after_update(project, old.as_ref(), lock, scope, true);
                project.lock = old;
                code
            }
            None => crate::composer_audit::after_install(project, &lock, a, None, "installed"),
        };
    }
    let lock_path = project.lock_path.clone();
    let lock_file = lock_path.file_name().unwrap_or_default().to_string_lossy();
    let lock_file = lock_file.as_ref();
    let lock_backup = std::fs::read_to_string(&lock_path).ok();
    if let Some(e) = &edit {
        // Resolving takes a while: a manifest edited meanwhile is the user's, not one to overwrite (or to put back
        // over on a failed install).
        let now = std::fs::read_to_string(&e.path).ok();
        if now != e.original && now.as_deref() != Some(e.text.as_str()) {
            anyhow::bail!(
                "{} changed while the packages were being resolved; nothing was written, so run the command again",
                e.path.display()
            );
        }
        write(&e.path, &e.text)?;
    }
    // `config.lock: false`: Composer writes no lock (its locker writes to /dev/null).
    if project.use_lock {
        write_lock(&lock_path, &lock)?;
    }
    let result = if plan.resolve.no_install {
        (project
            .dispatch(a, "post-update-cmd")
            .map_err(anyhow::Error::from))
        .map(|()| {
            if project.use_lock {
                eprintln!("Wrote {lock_file}; vendor/ is unchanged (--no-install)");
            }
            Exit::Success
        })
    } else {
        install_locked(project, &lock, a, started, true)
    };
    // `Installer::run` audits after an update that wrote the lock and installed it: the lock's packages with
    // --no-install, else the installed ones.
    let result = match result {
        Ok(Exit::Success) => {
            let locked = plan.resolve.no_install.then_some(true);
            crate::composer_audit::after_install(project, &lock, a, locked, "locked")
        }
        other => other,
    };
    let previous = project.lock.take();
    if let (Some(scope), Ok(Exit::Success)) = (plan.bump, &result) {
        return bump_after_update(project, previous.as_ref(), lock, scope, false);
    }
    if let Some(e) = edit
        && !matches!(result, Ok(Exit::Success))
    {
        let name = e.path.file_name().unwrap_or_default().to_string_lossy();
        // The install's own error comes first: a failed restore is named beside it, not in its place.
        let restored = (restore(&e.path, e.original.as_deref())).and_then(|()| {
            match (project.use_lock, lock_backup.as_deref()) {
                (false, _) => Ok(()),
                (true, Some(text))
                    if std::fs::read_to_string(&lock_path).ok().as_deref() == Some(text) =>
                {
                    Ok(())
                }
                (true, backup) => restore(&lock_path, backup),
            }
        });
        if let Err(r) = restored {
            eprintln!(
                "The install failed, and putting {name} and {lock_file} back failed too: {r:#}"
            );
            return result;
        }
        // The packages already placed stay: vendor/ is between the two locks until `pun install` runs again.
        eprintln!(
            "The install failed, so {name} and {lock_file} are back as they were; vendor/ may be partly updated, so run `pun install` to match it to {lock_file} again"
        );
    } else if !plan.resolve.no_install && !matches!(result, Ok(Exit::Success)) {
        eprintln!(
            "The install failed after {lock_file} was written; vendor/ may be partly updated, so run `pun install` to finish it"
        );
    }
    project.lock = Some(lock);
    result
}

/// Writes `text` to `path` as Composer's `Filesystem::safeFilePutContents` does: through a new temporary file
/// beside it, renamed over it, so a reader never sees half of it and a link at the temporary name is never written
/// through; a symbolic link at `path` is written through to its target, and the file keeps its permissions.
fn write(path: &Path, text: &str) -> Result<()> {
    let target = match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(path)
            .with_context(|| format!("can't follow the link at {}", path.display()))?,
        _ => path.to_path_buf(),
    };
    let permissions = std::fs::metadata(&target).ok().map(|m| m.permissions());
    fetch::store(&target, text.as_bytes())
        .with_context(|| format!("can't write {}", path.display()))?;
    if let Some(p) = permissions {
        std::fs::set_permissions(&target, p)
            .with_context(|| format!("can't set the permissions of {}", path.display()))?;
    }
    Ok(())
}

/// `Locker::setLockData`: the lock is written only when its data differs from the lock on disk (decoded, in order,
/// as PHP's `!==` compares arrays), and then only when the bytes differ (`JsonFile::filePutContentsIfModified`),
/// so an update that changes nothing leaves the file, its inode and its mtime alone.
fn write_lock(path: &Path, lock: &Lock) -> Result<()> {
    let text = lock.to_composer_lock();
    let on_disk = std::fs::read_to_string(path).ok();
    let decoded = |t: &str| {
        serde_json::from_str::<Value>(t)
            .ok()
            .map(|v| php_array(&v).to_string())
    };
    if on_disk
        .as_deref()
        .and_then(decoded)
        .is_some_and(|old| Some(old) == decoded(&text))
    {
        return Ok(());
    }
    write(path, &text)
}

/// `json_decode($text, true)`'s view of a value, for comparing two locks: an empty object is an empty array.
fn php_array(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.is_empty() => Value::Array(vec![]),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), php_array(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(php_array).collect()),
        v => v.clone(),
    }
}

/// `config.bump-after-update` from composer.json, else from the global config.
fn bump_config(manifest: &Map<String, Value>) -> Result<Option<BumpScope>> {
    let global = global_config()?;
    let value = [Some(manifest), global.as_ref()]
        .into_iter()
        .flatten()
        .find_map(|m| m.get("config")?.get("bump-after-update").cloned());
    Ok(BumpScope::from_config(value.as_ref()))
}

/// `UpdateCommand`'s bump after a successful update: when the update installed or changed any package (against the
/// lock before it), composer.json's requirements of those packages, in `scope`, are raised to their new locked
/// versions (`BumpCommand::doBump`), and the lock's content-hash follows, its mtime kept (`Locker::updateHash`).
/// Under `--dry-run` it only prints the changes, and exits 1 when there are any, as Composer.
pub(crate) fn bump_after_update(
    project: &mut Project,
    old: Option<&Lock>,
    mut lock: Lock,
    scope: BumpScope,
    dry_run: bool,
) -> Result<Exit> {
    let before = old.map_or_default(versions);
    let updated: Vec<String> = (versions(&lock).into_iter())
        .filter(|p| !before.contains(p))
        .map(|(name, _, _)| name)
        .collect();
    if updated.is_empty() {
        project.lock = Some(lock);
        return Ok(Exit::Success);
    }
    eprintln!("Bumping dependencies");
    let path = project.manifest_path.clone();
    let file = path
        .strip_prefix(&project.root)
        .unwrap_or(&path)
        .display()
        .to_string();
    let text = std::fs::read_to_string(&path).with_context(|| format!("can't read {file}"))?;
    let (bumped, changes) = bump(&text, &lock, scope, &updated)?;
    let changes = changes.len();
    if changes == 0 {
        eprintln!("No requirements to update in {file}.");
        project.lock = Some(lock);
        return Ok(Exit::Success);
    }
    if dry_run {
        eprintln!("{file} would be updated with {changes} changes");
        return Ok(Exit::Failure);
    }
    write(&path, &bumped)?;
    eprintln!("{file} has been updated ({changes} changes).");
    let manifest: Map<String, Value> =
        serde_json::from_str(&bumped).with_context(|| format!("invalid {file}"))?;
    project.manifest = match &project.workspace {
        Some(w) => w.manifest(manifest),
        None => manifest,
    };
    if project.use_lock && project.lock_path.exists() {
        let mtime = std::fs::metadata(&project.lock_path)
            .and_then(|m| m.modified())
            .ok();
        lock.content_hash = pun_packages::lock::content_hash(&project.manifest);
        write(&project.lock_path, &lock.to_composer_lock())?;
        if let Some(t) = mtime {
            let _ = std::fs::File::options()
                .write(true)
                .open(&project.lock_path)
                .and_then(|f| f.set_modified(t));
        }
    }
    project.lock = Some(lock);
    Ok(Exit::Success)
}

fn restore(path: &Path, original: Option<&str>) -> Result<()> {
    match original {
        Some(text) => write(path, text),
        None => fetch::remove(path).with_context(|| format!("can't remove {}", path.display())),
    }
}

/// Each package's (lowercase name, version, short reference) in a lock, by name.
fn versions(lock: &Lock) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = (lock.all())
        .map(|p| {
            let reference = p.reference().unwrap_or_default();
            (
                p.name(),
                p.version().to_string(),
                reference.chars().take(7).collect(),
            )
        })
        .collect();
    out.sort();
    out
}

/// The lock's changes, one line per package: `+` added, `↑`/`↓` a new version, `~` a new commit of the same
/// branch, `-` removed.
fn print_changes(old: Option<&Lock>, new: &Lock) {
    let look = Look::stderr(crate::composer::color());
    let (old, new) = (old.map_or_default(versions), versions(new));
    let arrow = look.glyph("→", "->");
    let mut lines = vec![];
    for (name, version, reference) in &new {
        match old.iter().find(|(n, _, _)| n == name) {
            None => lines.push(format!(" {} {name} {version}", look.paint(Role::Ok, "+"))),
            Some((_, was, _)) if was != version => {
                let up = compare(
                    &normalize(version).unwrap_or_else(|_| version.clone()),
                    &normalize(was).unwrap_or_else(|_| was.clone()),
                ) >= 0;
                let mark = if up {
                    look.paint(Role::Ok, look.glyph("↑", "^"))
                } else {
                    look.paint(Role::Warning, look.glyph("↓", "v"))
                };
                lines.push(format!(" {mark} {name} {was} {arrow} {version}"));
            }
            Some((_, _, was)) if was != reference => lines.push(format!(
                " {} {name} {version} ({was} {arrow} {reference})",
                look.paint(Role::Ok, "~")
            )),
            Some(_) => {}
        }
    }
    for (name, version, _) in &old {
        if !new.iter().any(|(n, _, _)| n == name) {
            lines.push(format!(
                " {} {name} {version}",
                look.paint(Role::Error, "-")
            ));
        }
    }
    if lines.is_empty() {
        eprintln!("Nothing to change: the lock is up to date");
    } else {
        eprintln!("Lock changes:");
        for l in lines {
            eprintln!("{l}");
        }
    }
}

/// The composer.json an edit changes: the project's own, or a workspace member's.
struct Target {
    path: PathBuf,
    /// The file's text now; `None` when it doesn't exist yet.
    original: Option<String>,
    manifest: Map<String, Value>,
    /// The member's package name, when the edit is a member's.
    member: Option<String>,
}

impl Target {
    fn file(&self, project: &Project) -> String {
        let path = self.path.strip_prefix(&project.root).unwrap_or(&self.path);
        path.display().to_string()
    }

    fn parse(&self, text: &str) -> Result<Map<String, Value>> {
        if text.is_empty() {
            return Ok(Map::new());
        }
        serde_json::from_str(text).with_context(|| format!("invalid {}", self.path.display()))
    }

    /// Makes the edit visible to the resolver: a member's file is written now, since the workspace's path
    /// repository reads it; the root's manifest is replaced in memory.
    fn apply(&self, project: &mut Project, text: &str) -> Result<()> {
        if self.member.is_some() {
            return write(&self.path, text);
        }
        let parsed = self.parse(text)?;
        project.manifest = match &project.workspace {
            Some(w) => w.manifest(parsed),
            None => parsed,
        };
        Ok(())
    }

    /// Takes back what [`Target::apply`] wrote.
    fn undo(&self) -> Result<()> {
        match &self.member {
            Some(_) => restore(&self.path, self.original.as_deref()),
            None => Ok(()),
        }
    }
}

/// The manifest `require` and `remove` edit: `-p`'s member, the member holding the current directory, or the
/// project's own.
fn target(project: &Project, member: Option<&str>) -> Result<Target> {
    let chosen = match &project.workspace {
        Some(w) => w.member(member, &project.here)?,
        None if member.is_some() => {
            bail!("-p names a workspace member, and this project has no [workspace]")
        }
        None => None,
    };
    let (path, member) = match chosen {
        Some(m) => (m.dir.join("composer.json"), Some(m.name.clone())),
        None => (project.manifest_path.clone(), None),
    };
    let original = std::fs::read_to_string(&path).ok();
    let mut target = Target {
        path,
        original,
        manifest: Map::new(),
        member,
    };
    target.manifest = target.parse(target.original.as_deref().unwrap_or_default())?;
    Ok(target)
}

/// Resolves after an edit; when it doesn't resolve, takes the edit back and gives the exit code.
fn resolve_edit(
    project: &Project,
    plan: &Plan,
    a: &InstallArgs,
    target: &Target,
) -> Result<std::result::Result<(Resolution, Options), Exit>> {
    match resolve(project, plan, a) {
        Ok(Ok(r)) => Ok(Ok(r)),
        Ok(Err(problems)) => {
            target.undo()?;
            Ok(Err(print_problems(&problems)))
        }
        Err(e) => {
            target.undo()?;
            Err(e)
        }
    }
}

fn sort_packages(manifest: &Map<String, Value>) -> bool {
    manifest.get("config").and_then(|c| c.get("sort-packages")) == Some(&Value::Bool(true))
}

/// The names in a link section matching `pattern` (a name, or a `vendor/*` pattern).
fn required(manifest: &Map<String, Value>, section: &str, pattern: &str) -> Vec<String> {
    (manifest
        .get(section)
        .and_then(Value::as_object)
        .into_iter()
        .flatten())
    .map(|(k, _)| k.clone())
    .filter(|k| name_matches(&pattern.to_ascii_lowercase(), &k.to_ascii_lowercase()))
    .collect()
}

#[expect(
    clippy::too_many_lines,
    reason = "long; to be split (code audit: functions over 100 lines)"
)]
pub(crate) fn require(mut a: RequireArgs) -> Result<Exit> {
    let started = Instant::now();
    if a.no_suggest {
        eprintln!(" ! --no-suggest has no effect");
    }
    a.install.no_dev |= a.update_no_dev;
    a.resolve.with_dependencies |= a.update_with_dependencies;
    a.resolve.with_all_dependencies |= a.update_with_all_dependencies;
    a.install.dry_run = a.dry_run;
    a.resolve.apply_env(&mut a.install, false);
    let mut project = project(a.install.working_dir.as_ref(), true)?;
    let target = target(&project, a.member.as_deref())?;
    if a.fixed {
        let kind = target
            .manifest
            .get("type")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty());
        if kind.unwrap_or("library") != "project" && !a.dev {
            bail!(
                "The \"--fixed\" option is only allowed when the root package has a \"project\" type or for dev dependencies to prevent possible misuses."
            );
        }
    }
    let (section, other) = if a.dev {
        ("require-dev", "require")
    } else {
        ("require", "require-dev")
    };
    let own_name = (target.manifest.get("name"))
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let pairs = name_version_pairs(&a.packages);
    for (name, version) in &pairs {
        if !is_platform(name) && name.split('/').filter(|p| !p.is_empty()).count() != 2 {
            bail!("{name} is not a package name: write it as vendor/name");
        }
        if own_name.as_deref() == Some(name.to_ascii_lowercase().as_str()) {
            bail!("the project is {name}, so it can't require itself");
        }
        if let Some(v) = version.as_deref().filter(|v| *v != "self.version") {
            pun_packages::constraint::parse(v)
                .with_context(|| format!("{name}: {v} is not a version constraint"))?;
        }
    }
    let sort = a.sort_packages || sort_packages(&target.manifest);
    let set = |text: &str, name: &str, constraint: &str| -> Result<String> {
        Ok(json_set(text, section, other, name, constraint, sort)?)
    };
    let mut text = target.original.clone().unwrap_or_default();
    for (name, version) in &pairs {
        if !required(&target.manifest, other, name).is_empty() {
            eprintln!(" ! {name} moves from {other} to {section}");
        }
        text = set(&text, name, version.as_deref().unwrap_or("*"))?;
    }
    let file = target.file(&project);
    if a.no_update {
        if a.dry_run {
            return Ok(Exit::Success);
        }
        write(&target.path, &text)?;
        eprintln!("Updated {file}");
        return Ok(Exit::Success);
    }
    let mut names: Vec<String> = pairs.iter().map(|(n, _)| n.to_ascii_lowercase()).collect();
    names.extend(target.member.clone());
    let plan = Plan {
        allow_list: if project.lock.is_some() {
            names
        } else {
            vec![]
        },
        resolve: a.resolve,
        // `RequireCommand::doUpdate`: only the named packages, unless -w or -W.
        transitive: Transitive::OnlyListed,
        dry_run: a.dry_run,
        ..Plan::default()
    };
    pre_update(&project, &a.install, &plan)?;
    target.apply(&mut project, &text)?;
    let (resolution, options) = match resolve_edit(&project, &plan, &a.install, &target)? {
        Ok(r) => r,
        Err(code) => return Ok(code),
    };
    if a.dry_run {
        // A member's file was written for the resolver to read: a dry run puts it back.
        target.undo()?;
    }
    let mut lock = locker::lock(&resolution, &project.manifest, &options);
    let mut picked = vec![];
    for (name, version) in &pairs {
        if version.is_some() {
            continue;
        }
        let fixed = a.fixed.then(|| {
            (resolution.packages.iter().chain(&resolution.packages_dev))
                .map(|&p| &resolution.arena[p])
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .map(|p| p.pretty_version.clone())
        });
        let Some(constraint) = fixed.unwrap_or_else(|| locker::recommended(&resolution, name))
        else {
            continue;
        };
        eprintln!("Using version {constraint} for {name}");
        if constraint.starts_with("dev-")
            && !["dev-main", "dev-master", "dev-trunk", "dev-latest"].contains(&constraint.as_str())
        {
            eprintln!(
                " ! {constraint} looks like a feature branch, which may not keep working for long"
            );
        }
        text = set(&text, name, &constraint)?;
        picked.push((name.to_ascii_lowercase(), constraint));
    }
    if !picked.is_empty() && !a.dry_run {
        if target.member.is_some() {
            target.apply(&mut project, &text)?;
            let (resolution, options) = match resolve_edit(&project, &plan, &a.install, &target)? {
                Ok(r) => r,
                Err(code) => return Ok(code),
            };
            lock = locker::lock(&resolution, &project.manifest, &options);
        } else {
            target.apply(&mut project, &text)?;
            locker::update_hash(&mut lock, &project.manifest, &picked)?;
        }
    }
    eprintln!("Updated {file}");
    let edit = Edit {
        path: target.path,
        text,
        original: target.original,
    };
    finish(&mut project, &plan, &a.install, started, lock, Some(edit))
}

#[expect(
    clippy::too_many_lines,
    reason = "long; to be split (code audit: functions over 100 lines)"
)]
pub(crate) fn remove(mut a: RemoveArgs) -> Result<Exit> {
    let started = Instant::now();
    a.install.no_dev |= a.update_no_dev;
    a.resolve.with_all_dependencies |= a.update_with_all_dependencies;
    a.install.dry_run = a.dry_run;
    if a.update_with_dependencies {
        eprintln!(
            " ! --update-with-dependencies is deprecated: it is the default; --no-update-with-dependencies removes a package without its dependencies"
        );
    }
    a.resolve.apply_env(&mut a.install, true);
    let mut project = project(a.install.working_dir.as_ref(), false)?;
    if a.unused {
        let Some(lock) = &project.lock else {
            bail!("A valid composer.lock file is required to run this command with --unused");
        };
        let unused = unused_packages(&project.manifest, lock);
        a.packages.extend(unused);
        if a.packages.is_empty() {
            eprintln!("No unused packages to remove");
            return Ok(Exit::Success);
        }
    }
    let target = target(&project, a.member.as_deref())?;
    let mut text = target.original.clone().unwrap_or_default();
    let mut removed = vec![];
    // `RemoveCommand::execute`: the package is taken from require (require-dev with --dev); one only the other
    // section holds is named, and removed from there only when the user answers yes in a terminal.
    let (section, other) = if a.dev {
        ("require-dev", "require")
    } else {
        ("require", "require-dev")
    };
    for pattern in &a.packages {
        let lower = pattern.to_ascii_lowercase();
        let exact = |s: &str| {
            (target
                .manifest
                .get(s)
                .and_then(Value::as_object)
                .into_iter()
                .flatten())
            .map(|(k, _)| k.clone())
            .find(|k| k.to_ascii_lowercase() == lower)
        };
        let (names, from) = if let Some(n) = exact(section) {
            (vec![n], section)
        } else if let Some(n) = exact(other) {
            (vec![n], other)
        } else if !required(&target.manifest, section, pattern).is_empty() {
            (required(&target.manifest, section, pattern), section)
        } else {
            (required(&target.manifest, other, pattern), other)
        };
        if names.is_empty() {
            eprintln!(" ! {pattern} is not required, so there is nothing to remove");
        }
        for name in names {
            if from == other {
                eprintln!(" ! {name} could not be found in {section} but it is present in {other}");
                if !confirm(&format!("Do you want to remove it from {other}?"))? {
                    continue;
                }
            }
            text = json_remove(&text, from, &name)?;
            removed.push(name.to_ascii_lowercase());
        }
    }
    let file = target.file(&project);
    if a.no_update {
        if a.dry_run || removed.is_empty() {
            return Ok(Exit::Success);
        }
        write(&target.path, &text)?;
        eprintln!("Updated {file}");
        return Ok(Exit::Success);
    }
    // Composer updates the named packages even when composer.json required none of them: a locked package nothing
    // requires any more leaves the lock, and one another package requires fails the command below.
    let mut allow: Vec<String> = a.packages.iter().map(|p| p.to_ascii_lowercase()).collect();
    allow.extend(target.member.clone());
    let plan = Plan {
        allow_list: if project.lock.is_some() {
            allow
        } else {
            vec![]
        },
        resolve: a.resolve,
        transitive: if a.no_update_with_dependencies {
            Transitive::OnlyListed
        } else {
            Transitive::Dependencies
        },
        dry_run: a.dry_run,
        ..Plan::default()
    };
    pre_update(&project, &a.install, &plan)?;
    target.apply(&mut project, &text)?;
    let (resolution, options) = match resolve_edit(&project, &plan, &a.install, &target)? {
        Ok(r) => r,
        Err(code) => return Ok(code),
    };
    let lock = locker::lock(&resolution, &project.manifest, &options);
    if a.dry_run {
        target.undo()?;
        print_changes(project.lock.as_ref(), &lock);
        return Ok(Exit::Success);
    }
    let edit = (!removed.is_empty()).then(|| {
        eprintln!("Updated {file}");
        Edit {
            path: target.path,
            text,
            original: target.original,
        }
    });
    let code = finish(&mut project, &plan, &a.install, started, lock, edit)?;
    if code != Exit::Success {
        return Ok(code);
    }
    still_installed(&project, &a.packages)
}

/// Composer's `askConfirmation` with a yes default: asked only when Composer would ask, else no.
fn confirm(question: &str) -> Result<bool> {
    if !crate::composer::interactive() || crate::agent::enabled() {
        return Ok(false);
    }
    Ok(dialoguer::Confirm::with_theme(&crate::init::theme())
        .with_prompt(question)
        .default(true)
        .interact_on(&dialoguer::console::Term::stderr())?)
}

/// `remove --unused`: the locked packages that neither composer.json nor a package it needs requires.
fn unused_packages(manifest: &Map<String, Value>, lock: &Lock) -> Vec<String> {
    let mut required: std::collections::HashSet<String> = section_names(manifest, "require")
        .into_iter()
        .chain(section_names(manifest, "require-dev"))
        .collect();
    let mut left: Vec<&pun_packages::lock::LockedPackage> = lock.all().collect();
    loop {
        let before = left.len();
        left.retain(|p| {
            let names: Vec<String> = std::iter::once(p.name())
                .chain(p.link_targets("provide"))
                .chain(p.link_targets("replace"))
                .collect();
            if names.iter().any(|n| required.contains(n)) {
                required.extend(p.link_targets("require"));
                false
            } else {
                true
            }
        });
        if left.len() == before {
            break;
        }
    }
    left.iter().map(|p| p.pretty_name().to_string()).collect()
}

/// As `RemoveCommand`: a named package that is still installed, because another package requires it, fails the
/// command with exit 2, and composer.json keeps the edit.
fn still_installed(project: &Project, packages: &[String]) -> Result<Exit> {
    let base = project.root.to_string_lossy();
    let vendor = pun_packages::install::dirs(&base, &project.manifest).vendor;
    let installed = pun_packages::installed::read_installed(Path::new(&vendor))?;
    for name in packages.iter().map(|p| p.to_ascii_lowercase()) {
        if installed.iter().any(|p| p.name() == name) {
            let look = Look::stderr(crate::composer::color());
            let cross = look.paint(Role::Error, look.glyph("✖", "x"));
            eprintln!(
                "{cross} {name} is still installed: another package may require it, so it was not removed"
            );
            return Ok(Exit::RunError);
        }
    }
    Ok(Exit::Success)
}

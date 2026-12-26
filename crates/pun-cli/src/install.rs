use crate::Exit;
use crate::render::{Look, Role};
use anyhow::{Context, Result, bail};
use pun_packages::Env;
use pun_packages::autoload::{Apcu, Scan};
use pun_packages::composer_config::Config;
use pun_packages::fetch::{Auth, Fetcher, composer_dirs};
use pun_packages::install::{Options, install};
use pun_packages::lock::Lock;
use pun_packages::plugin_host::Dispatcher;
use pun_packages::store::LinkMode;
use pun_packages::vcs::Settings;
use pun_packages::verify::missing_requirements;
use pun_packages::version::IgnorePlatform;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(clap::Args, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct InstallArgs {
    /// Leave out the dev dependencies (`require-dev`).
    #[arg(long)]
    pub(crate) no_dev: bool,
    /// Put the PSR-0 and PSR-4 classes in the class map too.
    #[arg(short = 'o', long)]
    pub(crate) optimize_autoloader: bool,
    /// Load classes from the class map only (implies --optimize-autoloader).
    #[arg(short = 'a', long)]
    pub(crate) classmap_authoritative: bool,
    /// Cache found and missing classes in APCu.
    #[arg(long)]
    pub(crate) apcu_autoloader: bool,
    /// The APCu cache prefix (implies --apcu-autoloader); without it each dump picks a random one.
    #[arg(long, value_name = "PREFIX")]
    pub(crate) apcu_autoloader_prefix: Option<String>,
    /// Skip writing the autoloader.
    #[arg(long)]
    pub(crate) no_autoloader: bool,
    /// Skip the root package's scripts.
    #[arg(long)]
    pub(crate) no_scripts: bool,
    /// Skip the Composer plugins.
    #[arg(long)]
    pub(crate) no_plugins: bool,
    /// Leave this platform requirement out of the platform check (`php`, `ext-*`, globs with `*`); repeatable.
    #[arg(long, value_name = "REQ")]
    pub(crate) ignore_platform_req: Vec<String>,
    /// Leave every platform requirement out of the platform check.
    #[arg(long)]
    pub(crate) ignore_platform_reqs: bool,
    /// How package files reach vendor/ from Pun's store: hardlink, clone (copy-on-write, else copy) or copy.
    /// Default: `PUN_LINK_MODE`, else hardlink.
    #[arg(long, value_name = "MODE")]
    pub(crate) link_mode: Option<String>,
    /// Run in this directory instead of the current one.
    #[arg(short = 'd', long, value_name = "DIR")]
    pub(crate) working_dir: Option<PathBuf>,
    /// Install packages that have a source from it (Composer clones them); Pun clones only those without a dist
    /// archive, so a package to install that has both is an error.
    #[arg(long, conflicts_with = "prefer_install")]
    pub(crate) prefer_source: bool,
    /// Install packages from dist archives, as Pun does whenever a package has one.
    #[arg(long, conflicts_with = "prefer_install")]
    pub(crate) prefer_dist: bool,
    /// `dist`, `source` (as --prefer-source) or `auto`.
    #[arg(long, value_name = "TYPE", value_parser = ["dist", "source", "auto"])]
    pub(crate) prefer_install: Option<String>,
    /// Treat a PSR-0 or PSR-4 violation in the autoloader as a failure (exit 6); needs -o or -a.
    #[arg(long)]
    pub(crate) strict_psr_autoloader: bool,
    /// Turn off every blocking policy (advisories, malware, abandoned, cooldown and custom lists) for this run.
    #[arg(long)]
    pub(crate) no_security_blocking: bool,
    /// The same as --no-security-blocking.
    #[arg(long)]
    pub(crate) no_blocking: bool,
    /// Accepted as Composer takes it: Pun shows no progress bars.
    #[arg(long)]
    pub(crate) no_progress: bool,
    /// The format of the audit report after the run: `table`, `plain`, `json` or `summary` (the default).
    #[arg(long, value_name = "FORMAT", value_parser = crate::composer_audit::FORMATS)]
    pub(crate) audit_format: Option<String>,
    /// Audit the packages after the run: `install --audit`, and `update`, `require` and `remove` unless
    /// `--no-audit`.
    #[arg(skip)]
    pub(crate) audit: bool,
    /// Exit 5 when that audit fails (`install --audit`).
    #[arg(skip)]
    pub(crate) error_on_audit: bool,
    #[command(flatten)]
    pub(crate) common: crate::composer::Common,
    /// `install --dry-run`: report the operations, run no scripts and change nothing.
    #[arg(skip)]
    pub(crate) dry_run: bool,
    /// `install --download-only`.
    #[arg(skip)]
    pub(crate) download_only: bool,
}

/// `pun install`'s own options: [`InstallArgs`], and the ones only `composer install` takes.
#[derive(clap::Args, Clone, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one bool per command-line flag"
)]
pub(crate) struct InstallCmd {
    /// Composer refuses package names here: add packages with `pun require`.
    #[arg(hide = true)]
    packages: Vec<String>,
    /// Report what would be installed, updated and removed, and change nothing.
    #[arg(long)]
    dry_run: bool,
    /// Download the packages into Composer's cache and change nothing else.
    #[arg(long)]
    download_only: bool,
    /// Has no effect (deprecated in Composer).
    #[arg(long)]
    dev: bool,
    /// Has no effect (deprecated in Composer).
    #[arg(long)]
    no_suggest: bool,
    /// Composer refuses it on install: `pun update --no-install` writes the lock alone.
    #[arg(long, hide = true)]
    no_install: bool,
    /// Audit the installed packages afterwards, and exit 5 when the audit fails.
    #[arg(long)]
    audit: bool,
    #[command(flatten)]
    pub(crate) install: InstallArgs,
}

impl InstallArgs {
    /// The resolver's environment with this run's options folded in: `--no-blocking`/`--no-security-blocking` set
    /// `COMPOSER_NO_BLOCKING`, which Composer reads the same way, and `no_cooldown` turns the cooldown's blocking off.
    pub(crate) fn env(&self, no_cooldown: bool) -> impl Fn(&str) -> Option<String> {
        let no_blocking = self.no_blocking || self.no_security_blocking;
        move |k: &str| match k {
            "COMPOSER_NO_BLOCKING" if no_blocking => Some("1".into()),
            "COMPOSER_POLICY_COOLDOWN_BLOCK" if no_cooldown => Some("0".into()),
            _ => pun_packages::env::var(k),
        }
    }

    /// Whether Composer would install from source where a package has one: `--prefer-source`,
    /// `--prefer-install=source`.
    fn prefer_source(&self) -> bool {
        self.prefer_source || self.prefer_install.as_deref() == Some("source")
    }

    /// The `--strict-psr-autoloader` check Composer runs before anything else.
    pub(crate) fn check_strict_psr(&self, manifest: &Map<String, Value>) -> Result<bool> {
        let config = |k: &str| {
            (manifest.get("config"))
                .and_then(|c| c.get(k))
                .and_then(Value::as_bool)
                == Some(true)
        };
        let strict = self.strict_psr_autoloader || config("strict-psr-autoloader");
        let optimized = self.optimize_autoloader
            || self.classmap_authoritative
            || config("optimize-autoloader")
            || config("classmap-authoritative");
        if strict && !optimized {
            bail!(
                "--strict-psr-autoloader mode only works with optimized autoloader, use --optimize-autoloader or --classmap-authoritative if you want a strict return value."
            );
        }
        Ok(strict)
    }
}

/// A project's dependencies: its composer.json, and composer.lock when it exists.
pub(crate) struct Project {
    pub(crate) root: PathBuf,
    pub(crate) manifest: Map<String, Value>,
    pub(crate) lock: Option<Lock>,
    /// The workspace the project is the root of; `manifest` then holds the members too.
    pub(crate) workspace: Option<crate::workspace::Workspace>,
    /// The directory the command started in: the root, or a directory below it.
    pub(crate) here: PathBuf,
    /// The project's composer.json: `composer.json`, or the file the `COMPOSER` variable names.
    pub(crate) manifest_path: PathBuf,
    /// The lock beside it (`composer.lock`, or `other.lock` for `COMPOSER=other.json`).
    pub(crate) lock_path: PathBuf,
    /// `config.lock`: false when Composer neither reads nor writes the lock.
    pub(crate) use_lock: bool,
    /// The command's events, with the plugin host they start; made at the first event.
    events: std::cell::RefCell<Option<Dispatcher>>,
    /// The time spent in the events: Composer's plugins and the scripts, which run on PHP.
    composer: std::cell::Cell<Duration>,
}

impl Project {
    /// Dispatches `event` to the plugins and the scripts, as `a` allows them.
    pub(crate) fn dispatch(&self, a: &InstallArgs, event: &str) -> pun_packages::error::Result<()> {
        // Composer runs no scripts in a dry run.
        if a.dry_run {
            return Ok(());
        }
        let started = Instant::now();
        let mut events = self.events.borrow_mut();
        let events = events.get_or_insert_with(|| {
            Dispatcher::new(
                &self.root,
                &self.manifest,
                !a.no_dev,
                !a.no_scripts,
                !a.no_plugins,
                crate::composer::composer_cache().as_deref(),
                &|k| pun_packages::env::var(k),
            )
        });
        let result = events.dispatch(event);
        self.composer.set(self.composer.get() + started.elapsed());
        result
    }
}

/// The PHP Composer runs on: `PHP_BINARY`, else the `php` on the PATH.
pub(crate) fn php_binary() -> String {
    std::env::var("PHP_BINARY")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "php".into())
}

/// The downloader for a project: Composer's cache, the project's and the global auth.json, and `secure-http`.
pub(crate) fn fetcher(root: &Path, manifest: &Map<String, Value>) -> Result<Fetcher> {
    let home = composer_dirs().map(|(home, _)| home);
    let cache = crate::composer::composer_cache();
    let mut config = Config::of_project(
        root,
        Some(manifest),
        home.as_deref(),
        cache.as_deref(),
        std::env::var("COMPOSER_AUTH").ok(),
        std::rc::Rc::new(pun_packages::env::var),
    );
    let secure_http = config.flag("secure-http")?;
    let settings = Settings::from_config(root, &mut config, cache.is_some())?;
    let fetcher = Fetcher::new(cache, Auth::from_config(&config), secure_http)
        .with_vcs(settings)
        .with_pun_cache(crate::composer::pun_cache());
    Ok(fetcher)
}

/// Prints what reading a repository left out, or could not bring up to date.
pub(crate) fn print_warnings(fetcher: &Fetcher) {
    let look = Look::stderr(crate::composer::color());
    for w in fetcher.warnings() {
        eprintln!(" {} {w}", look.paint(Role::Warning, look.glyph("⚠", "!")));
    }
}

/// The project in `working_dir` (or the current directory). With `create`, a directory without dependencies is a
/// new project whose dependencies go in a new composer.json. In a workspace member, the project is the workspace's root.
pub(crate) fn project(working_dir: Option<&PathBuf>, create: bool) -> Result<Project> {
    open_project(working_dir, create, true)
}

/// `Factory::createComposer`: Composer stops before it reads anything else when the file `COMPOSER` names (else
/// composer.json) is not a file in `here`, and `getComposerFile` before that when `COMPOSER` names a directory.
pub(crate) fn require_composer_file(here: &Path) -> Result<()> {
    let env = |k: &str| pun_packages::env::var(k);
    let file = pun_packages::paths::composer_file(&env);
    if env("COMPOSER").is_some_and(|v| !v.trim().is_empty()) && here.join(&file).is_dir() {
        bail!(
            "The COMPOSER environment variable is set to {file} which is a directory, this variable should point to a composer.json or be left unset."
        );
    }
    if here.join(&file).is_file() {
        return Ok(());
    }
    let message = if file == "composer.json" || file == "./composer.json" {
        format!(
            "Composer could not find a composer.json file in {}",
            here.display()
        )
    } else {
        format!("Composer could not find the config file: {file}")
    };
    bail!(
        "{message}\nTo initialize a project, please create a composer.json file. See https://getcomposer.org/basic-usage"
    )
}

/// The project without its lock read yet, for a command that reads it only when it needs it, as Composer's `Locker`
/// does: [`Project::read_lock`] then reads it.
pub(crate) fn project_without_lock(working_dir: Option<&PathBuf>) -> Result<Project> {
    open_project(working_dir, false, false)
}

impl Project {
    /// The lock, as [`project`] reads it, for a project [`project_without_lock`] opened.
    pub(crate) fn read_lock(&self) -> Result<Option<Lock>> {
        Ok(if self.use_lock {
            Lock::read_file(&self.lock_path)?
        } else {
            None
        })
    }
}

fn open_project(working_dir: Option<&PathBuf>, create: bool, read_lock: bool) -> Result<Project> {
    let here = match working_dir {
        Some(d) => d
            .canonicalize()
            .with_context(|| format!("can't open {}", d.display()))?,
        None => crate::root()?,
    };
    let workspace = crate::workspace::find(&here)?;
    let root = workspace
        .as_ref()
        .map_or_else(|| here.clone(), |w| w.root.clone());
    let env = |k: &str| pun_packages::env::var(k);
    check_env(&env)?;
    protect_dirs(&env);
    let file = pun_packages::paths::composer_file(&env);
    let manifest_path = root.join(&file);
    if manifest_path.is_dir() {
        bail!(
            "The COMPOSER environment variable is set to {file} which is a directory, this variable should point to a composer.json or be left unset."
        );
    }
    let lock_path = root.join(pun_packages::paths::lock_file(&file));
    let manifest = if workspace.is_some() {
        // A workspace's root is Pun's own (plan/packages.md §7.1): it keeps the reading the workspace has, which
        // takes a root composer.json Composer would refuse as one without requirements.
        (pun_config::manifest::read_file(manifest_path.clone())?).map_or_else(Map::new, |m| m.json)
    } else if manifest_path.exists() {
        load_manifest(&manifest_path, &env)?
    } else if create {
        Map::new()
    } else {
        return Err(Unloaded::Missing.error(anyhow::anyhow!(
            "no {file} in {}: add a dependency with `pun require <package>`",
            root.display()
        )));
    };
    let use_lock = lock_enabled(&manifest)?;
    let lock = if !read_lock {
        None
    } else if use_lock {
        Lock::read_file(&lock_path)?
    } else {
        if lock_path.exists() {
            eprintln!(
                " ! {} is present but ignored as the \"lock\" config option is disabled",
                lock_path.display()
            );
        }
        None
    };
    let manifest = match &workspace {
        Some(w) => w.manifest(manifest),
        None => manifest,
    };
    Ok(Project {
        root,
        manifest,
        lock,
        workspace,
        here,
        manifest_path,
        lock_path,
        use_lock,
        events: std::cell::RefCell::new(None),
        composer: std::cell::Cell::default(),
    })
}

/// The project's composer.json at `path` as `Factory::createComposer` loads it: JSON (else jsonlint's error, which
/// stops every command), which the schema as shipped accepts and `RootPackageLoader` loads (else an error that stops a
/// command needing the project, where one that only tries it goes on without). The file is named as Composer names
/// it: `./composer.json`, or what `COMPOSER` says.
fn load_manifest(path: &Path, env: pun_packages::Env) -> Result<Map<String, Value>> {
    let display = match env("COMPOSER").map(|v| v.trim().to_string()) {
        Some(file) if !file.is_empty() => file,
        _ => "./composer.json".into(),
    };
    let data = pun_packages::validate::read_json(path, &display)
        .map_err(|e| Unloaded::Json.error(e.into()))?;
    pun_packages::validate::root(&data, &display, env)
        .map_err(|e| Unloaded::Refused.error(e.into()))
}

/// Why the project's composer.json didn't load, as `Application::getComposer` tells the cases apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unloaded {
    /// There is none.
    Missing,
    /// The environment refuses it before Composer reads it (`Factory::createConfig`): every command stops.
    Env,
    /// It isn't JSON: every command stops.
    Json,
    /// The schema or `RootPackageLoader` refuses it: a command that only tries the project (`tryComposer`) goes on
    /// without it.
    Refused,
}

impl Unloaded {
    fn error(self, error: anyhow::Error) -> anyhow::Error {
        anyhow::Error::new(LoadError { kind: self, error })
    }

    /// Why `e`, an error of [`project`], is that the project didn't load, if it is.
    pub(crate) fn of(e: &anyhow::Error) -> Option<Unloaded> {
        e.downcast_ref::<LoadError>().map(|l| l.kind)
    }
}

/// An error of [`Unloaded`]'s kind, written as its message.
#[derive(Debug)]
struct LoadError {
    kind: Unloaded,
    error: anyhow::Error,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.error)
    }
}

impl std::error::Error for LoadError {}

/// The project as a command that only tries it (`tryComposer`) has it when it didn't load: the directory, with an
/// empty composer.json and no lock.
pub(crate) fn bare_project(working_dir: Option<&PathBuf>) -> Result<Project> {
    let here = match working_dir {
        Some(d) => d
            .canonicalize()
            .with_context(|| format!("can't open {}", d.display()))?,
        None => crate::root()?,
    };
    let file = pun_packages::paths::composer_file(&|k| pun_packages::env::var(k));
    Ok(Project {
        manifest_path: here.join(&file),
        lock_path: here.join(pun_packages::paths::lock_file(&file)),
        root: here.clone(),
        here,
        manifest: Map::new(),
        lock: None,
        workspace: None,
        use_lock: true,
        events: std::cell::RefCell::new(None),
        composer: std::cell::Cell::default(),
    })
}

/// `Config::get('lock')`: composer.json's `config.lock`, else the global config's, else true; `false`, `"false"`,
/// `0` and the like turn it off (PHP's `(bool)`).
fn lock_enabled(manifest: &Map<String, Value>) -> Result<bool> {
    let global = crate::update::global_config()?;
    let value = [Some(manifest), global.as_ref()]
        .into_iter()
        .flatten()
        .find_map(|m| m.get("config")?.get("lock").cloned());
    Ok(match value {
        None => true,
        Some(Value::Bool(b)) => b,
        Some(Value::Null) => false,
        Some(Value::String(s)) => !(s.is_empty() || s == "0" || s == "false"),
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    })
}

/// The environment variables Composer refuses before it runs a command: `COMPOSER_AUDIT_ABANDONED` must be one of
/// `ListPolicyConfig::AUDITS` (`Config::get('audit')`, which install and update read), and `COMPOSER_AUTH` JSON.
pub(crate) fn check_env(env: Env) -> Result<()> {
    if let Some(v) = env("COMPOSER_AUDIT_ABANDONED")
        && !["ignore", "report", "fail"].contains(&v.as_str())
    {
        bail!(
            "Invalid value for COMPOSER_AUDIT_ABANDONED: {v}. Expected one of ignore, report, fail."
        );
    }
    check_auth_env(env)
}

/// `Factory::loadComposerAuthEnv`, which `Factory::createConfig` runs: `COMPOSER_AUTH`, when set, must decode, and
/// `json_decode` gives null for what it can't.
pub(crate) fn check_auth_env(env: Env) -> Result<()> {
    if let Some(v) = env("COMPOSER_AUTH").filter(|v| !v.is_empty())
        && serde_json::from_str::<Value>(&v).map_or(true, |data| data.is_null())
    {
        return Err(Unloaded::Env.error(anyhow::anyhow!(
            "COMPOSER_AUTH environment variable is malformed, should be a valid JSON object"
        )));
    }
    Ok(())
}

/// `Factory::createConfig`: unless `htaccess-protect` is off (`COMPOSER_HTACCESS_PROTECT`, else the global
/// config), Composer puts a `Deny from all` .htaccess in its home, cache and data directories when they have none,
/// in case the home is served by a web server. Best effort, as Composer's.
pub(crate) fn protect_dirs(env: Env) {
    let Some((home, cache)) = composer_dirs() else {
        return;
    };
    let global = || -> Option<Value> {
        let text = std::fs::read_to_string(home.join("config.json")).ok()?;
        let config: Value = serde_json::from_str(&text).ok()?;
        config.get("config")?.get("htaccess-protect").cloned()
    };
    let on = match env("COMPOSER_HTACCESS_PROTECT") {
        Some(v) => v != "false" && pun_packages::php::truthy(Some(&v)),
        None => match global() {
            Some(Value::Bool(b)) => b,
            Some(Value::String(s)) => s != "false" && pun_packages::php::truthy(Some(&s)),
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::Null) => false,
            _ => true,
        },
    };
    if !on {
        return;
    }
    for dir in [home.clone(), cache, data_dir(&home, env)] {
        let file = dir.join(".htaccess");
        if !file.exists() {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(file, "Deny from all");
        }
    }
}

/// `Factory::getDataDir`: `COMPOSER_HOME`, else `$XDG_DATA_HOME/composer` on an XDG system whose home is not
/// `~/.composer`, else the home.
fn data_dir(home: &Path, env: Env) -> PathBuf {
    if env("COMPOSER_HOME").is_some_and(|h| !h.is_empty()) {
        return home.to_path_buf();
    }
    let user = env("HOME").unwrap_or_default();
    let user = user.trim_end_matches('/');
    let xdg = Path::new("/etc/xdg").is_dir()
        || std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("XDG_"));
    if home != Path::new(&format!("{user}/.composer")) && xdg {
        let data = (env("XDG_DATA_HOME").filter(|d| !d.is_empty()))
            .unwrap_or_else(|| format!("{user}/.local/share"));
        return Path::new(&data).join("composer");
    }
    home.to_path_buf()
}

/// Whether the process runs as root (`posix_getuid() === 0`): the real user id in /proc/self/status.
fn running_as_root() -> bool {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    (status.lines())
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().next())
        == Some("0")
}

/// `Platform::isDocker`: a container marker file, or Docker's or containerd's mounts.
fn in_docker() -> bool {
    [
        "/.dockerenv",
        "/run/.containerenv",
        "/var/run/.containerenv",
    ]
    .iter()
    .any(|f| Path::new(f).exists())
        || ["/proc/self/mountinfo", "/proc/1/cgroup"].iter().any(|f| {
            std::fs::read_to_string(f).is_ok_and(|d| {
                d.contains("/var/lib/docker/") || d.contains("/io.containerd.snapshotter")
            })
        })
}

impl InstallArgs {
    /// The options Composer's environment variables turn on (`BaseCommand::initialize`), for a command that has
    /// them all: `COMPOSER_NO_DEV`, `COMPOSER_IGNORE_PLATFORM_REQS` and `COMPOSER_IGNORE_PLATFORM_REQ` (a comma list),
    /// each only where the flag isn't given. Run as root without `COMPOSER_ALLOW_SUPERUSER`, outside a container and
    /// without a terminal (or with `COMPOSER_NO_INTERACTION`), Composer disables the plugins (`Application::doRun`);
    /// with a terminal it asks, and Pun takes Composer's default answer, yes.
    pub(crate) fn apply_env(&mut self, env: Env) {
        let truthy = |k: &str| pun_packages::php::truthy(env(k).as_deref());
        if truthy("COMPOSER_NO_DEV") {
            self.no_dev = true;
        }
        if !self.ignore_platform_reqs && truthy("COMPOSER_IGNORE_PLATFORM_REQS") {
            self.ignore_platform_reqs = true;
            eprintln!(
                " ! COMPOSER_IGNORE_PLATFORM_REQS is set. You may experience unexpected errors."
            );
        }
        if let Some(list) = env("COMPOSER_IGNORE_PLATFORM_REQ").filter(|l| !l.is_empty())
            && !self.ignore_platform_reqs
            && self.ignore_platform_req.is_empty()
        {
            self.ignore_platform_req = list.split(',').map(String::from).collect();
            eprintln!(
                " ! COMPOSER_IGNORE_PLATFORM_REQ is set to ignore {list}. You may experience unexpected errors."
            );
        }
        // `-n`, `-q`, `COMPOSER_NO_INTERACTION` or no terminal (`Common::apply`, which runs first).
        let interactive = crate::composer::interactive() && !truthy("COMPOSER_NO_INTERACTION");
        if !self.no_plugins
            && !truthy("COMPOSER_ALLOW_SUPERUSER")
            && !interactive
            && running_as_root()
            && !in_docker()
        {
            eprintln!(
                " ! Composer plugins have been disabled for safety in this non-interactive session. Set COMPOSER_ALLOW_SUPERUSER=1 if you want to allow plugins to run as root/super user."
            );
            self.no_plugins = true;
        }
    }
}

pub(crate) fn run(c: InstallCmd) -> Result<Exit> {
    let started = Instant::now();
    // As `InstallCommand::execute`, in its order.
    if c.dev {
        eprintln!(" ! --dev has no effect: dev packages are installed unless --no-dev");
    }
    if c.no_suggest {
        eprintln!(" ! --no-suggest has no effect");
    }
    if !c.packages.is_empty() {
        let names = c.packages.join(" ");
        bail!(
            "Invalid argument {names}. Use \"pun require {names}\" instead to add packages to your composer.json."
        );
    }
    if c.no_install {
        bail!(
            "Invalid option \"--no-install\". Use \"pun update --no-install\" instead if you are trying to update the composer.lock file."
        );
    }
    let mut a = InstallArgs {
        dry_run: c.dry_run,
        download_only: c.download_only,
        audit: c.audit,
        error_on_audit: c.audit,
        ..c.install
    };
    a.apply_env(&|k| pun_packages::env::var(k));
    let mut project = project(a.working_dir.as_ref(), false)?;
    a.check_strict_psr(&project.manifest)?;
    if project.lock.is_none() {
        eprintln!("No composer.lock yet: resolving the dependencies to their latest versions");
        let plan = crate::update::Plan {
            dry_run: a.dry_run,
            ..crate::update::Plan::default()
        };
        return crate::update::update_and_install(&mut project, &plan, &a, started);
    }
    let lock = project.lock.take().expect("a lock");
    match install_locked(&project, &lock, &a, started, false)? {
        // A dry run audits what it would install: the lock's packages.
        // A dry run installs nothing: the audit reads what is installed already, as Composer's.
        Exit::Success => {
            crate::composer_audit::after_install(&project, &lock, &a, None, "installed")
        }
        other => Ok(other),
    }
}

/// `--link-mode`, else `PUN_LINK_MODE`, else hardlink.
fn link_mode(flag: Option<&str>) -> Result<LinkMode> {
    let env = std::env::var("PUN_LINK_MODE")
        .ok()
        .filter(|v| !v.is_empty());
    Ok(match flag.map(String::from).or(env) {
        Some(name) => LinkMode::parse(&name)?,
        None => LinkMode::default(),
    })
}

/// The class map the autoloader flags ask for.
pub(crate) fn scan(optimize: bool, authoritative: bool) -> Scan {
    if authoritative {
        Scan::Authoritative
    } else if optimize {
        Scan::Optimized
    } else {
        Scan::Classmap
    }
}

/// The APCu cache the flags ask for: a prefix implies the cache, as in Composer.
pub(crate) fn apcu(enabled: bool, prefix: Option<&String>) -> Apcu {
    match prefix {
        Some(prefix) => Apcu::Prefix(prefix.clone()),
        None if enabled => Apcu::RandomPrefix,
        None => Apcu::Off,
    }
}

/// Prints Composer's lines for each requirement of composer.json the lock doesn't meet; false when the install
/// stops there, as it does without `config.allow-missing-requirements`.
fn meets_requirements(manifest: &Map<String, Value>, lock: &Lock, no_dev: bool) -> Result<bool> {
    let missing = missing_requirements(manifest, lock, !no_dev)?;
    for line in &missing {
        eprintln!("{line}");
    }
    let allowed = (manifest
        .get("config")
        .and_then(|c| c.get("allow-missing-requirements")))
        == Some(&Value::Bool(true));
    Ok(missing.is_empty() || allowed)
}

/// Installs `lock` into the project's `vendor/` and reports it; `update` dispatches the update events instead of
/// the install ones.
#[expect(
    clippy::too_many_lines,
    reason = "long; to be split (code audit: functions over 100 lines)"
)]
pub(crate) fn install_locked(
    project: &Project,
    lock: &Lock,
    a: &InstallArgs,
    started: Instant,
    update: bool,
) -> Result<Exit> {
    let (root, manifest) = (&project.root, &project.manifest);
    let look = Look::stderr(crate::composer::color());
    let (pre, post) = if update {
        ("pre-update-cmd", "post-update-cmd")
    } else {
        ("pre-install-cmd", "post-install-cmd")
    };
    let options = Options {
        no_dev: a.no_dev,
        scan: scan(a.optimize_autoloader, a.classmap_authoritative),
        apcu: apcu(a.apcu_autoloader, a.apcu_autoloader_prefix.as_ref()),
        no_autoloader: a.no_autoloader,
        no_plugins: a.no_plugins,
        ignore_platform: IgnorePlatform::new(a.ignore_platform_req.clone(), a.ignore_platform_reqs),
        php: (!update).then(php_binary),
        cache: crate::composer::pun_cache(),
        link: link_mode(a.link_mode.as_deref())?,
        dry_run: a.dry_run,
        download_only: a.download_only,
        prefer_source: a.prefer_source(),
        strict_ambiguous: false,
        reinstall: vec![],
    };
    let strict_psr = a.check_strict_psr(manifest)?;
    let fetcher = fetcher(root, manifest)?;
    let env = a.env(false);
    let total = lock.packages.len() + if a.no_dev { 0 } else { lock.packages_dev.len() };
    eprintln!(
        "Installing {} from composer.lock",
        crate::agent::count(total, "package")
    );
    if !update {
        project.dispatch(a, pre)?;
        // Composer checks this on every install from a lock, after `pre-install-cmd`; an update has just solved it.
        if !meets_requirements(manifest, lock, a.no_dev)? {
            return Ok(Exit::LockInvalid);
        }
    }
    let mut events = |event: &str| project.dispatch(a, event);
    let report = install(root, manifest, lock, &fetcher, &options, &env, &mut events);
    print_warnings(&fetcher);
    let report = report?;
    if let Some(problems) = &report.incompatible {
        let cross = look.paint(Role::Error, look.glyph("✖", "x"));
        eprintln!(
            "{cross} Your lock file does not contain a compatible set of packages. Please run pun update.\n{problems}"
        );
        return Ok(Exit::RunError);
    }
    // Composer's `ERROR_PSR_AUTOLOAD_VIOLATION`, before the post event.
    if strict_psr && psr_violations(&report.warnings) {
        return Ok(Exit::PsrViolation);
    }
    project.dispatch(a, post)?;
    if let Some(pending) = &report.fingerprint {
        pending.save();
    }

    let ok = look.paint(Role::Ok, look.glyph("✔", "+"));
    let warn = look.paint(Role::Warning, look.glyph("⚠", "!"));
    if a.dry_run || a.download_only {
        print_preview(&report, a.dry_run);
        return Ok(Exit::Success);
    }
    if report.stale_lock {
        eprintln!(
            " {warn} composer.lock is out of date with composer.json: the dependencies changed since it was written, so run `pun update` to refresh it"
        );
    }
    let mut changes = vec![];
    for (what, n) in [
        ("installed", report.installed.len()),
        ("updated", report.updated.len()),
        ("removed", report.removed.len()),
    ] {
        if n > 0 {
            changes.push(format!("{n} {what}"));
        }
    }
    if report.kept > 0 {
        changes.push(format!("{} up to date", report.kept));
    }
    let cached = if report.cached > 0 {
        format!(" ({} from the cache)", report.cached)
    } else {
        String::new()
    };
    eprintln!(
        " {ok} packages: {}{cached}",
        if changes.is_empty() {
            "none".into()
        } else {
            changes.join(", ")
        }
    );
    if !a.no_autoloader {
        let noun = if report.classes == 1 {
            "class"
        } else {
            "classes"
        };
        eprintln!(" {ok} autoloader: {} {noun}", report.classes);
    }
    for w in &report.warnings {
        eprintln!(" {warn} {w}");
    }
    eprintln!(
        "{}",
        look.paint(
            Role::Summary,
            &format!(
                "Installed in {}",
                took(started.elapsed(), project.composer.get())
            )
        )
    );
    Ok(Exit::Success)
}

/// Prints the PSR violations among an install's warnings, which are in Composer's words for them (`... does not
/// comply with psr-4 autoloading standard ...`); whether there are any.
fn psr_violations(warnings: &[String]) -> bool {
    let violations = (warnings.iter())
        .filter(|w| w.contains(" does not comply with "))
        .count();
    if violations == 0 {
        return false;
    }
    let look = Look::stderr(crate::composer::color());
    for w in warnings {
        eprintln!(" {} {w}", look.paint(Role::Warning, look.glyph("⚠", "!")));
    }
    let cross = look.paint(Role::Error, look.glyph("✖", "x"));
    eprintln!(
        "{cross} {} in the autoloader (--strict-psr-autoloader)",
        crate::agent::count(violations, "PSR violation")
    );
    true
}

/// What `--dry-run` or `--download-only` would install, update and remove.
fn print_preview(report: &pun_packages::install::Report, dry_run: bool) {
    let look = Look::stderr(crate::composer::color());
    for p in &report.installed {
        eprintln!(" {} {} {}", look.paint(Role::Ok, "+"), p.name, p.version);
    }
    for p in &report.updated {
        let arrow = look.glyph("→", "->");
        eprintln!(
            " {} {} {} {arrow} {}",
            look.paint(Role::Ok, "~"),
            p.name,
            p.from,
            p.to
        );
    }
    for name in &report.removed {
        eprintln!(" {} {name}", look.paint(Role::Error, "-"));
    }
    let what = if dry_run {
        "nothing was changed (--dry-run)"
    } else {
        "downloaded into the cache; vendor/ is unchanged (--download-only)"
    };
    eprintln!(
        " {} packages: {what}",
        look.paint(Role::Ok, look.glyph("✔", "+"))
    );
}

/// The time a command took: the total, and when Composer's plugins and scripts ran, how it splits between Pun and
/// them, such as `3.2s (Pun 0.4s, Composer scripts and plugins 2.8s)`. Under 0.05s of Composer time shows the total
/// alone, as it rounds to nothing.
fn took(total: Duration, composer: Duration) -> String {
    let secs = total.as_secs_f64();
    let composer = composer.as_secs_f64();
    if composer < 0.05 {
        return format!("{secs:.1}s");
    }
    format!(
        "{secs:.1}s (Pun {:.1}s, Composer scripts and plugins {composer:.1}s)",
        (secs - composer).max(0.0)
    )
}

#[cfg(test)]
mod tests {
    use super::took;
    use std::time::Duration;

    #[test]
    fn took_splits_the_total_between_pun_and_composer() {
        let ms = Duration::from_millis;
        assert_eq!(took(ms(3240), ms(0)), "3.2s");
        assert_eq!(took(ms(3240), ms(40)), "3.2s");
        assert_eq!(
            took(ms(3240), ms(2810)),
            "3.2s (Pun 0.4s, Composer scripts and plugins 2.8s)"
        );
    }
}

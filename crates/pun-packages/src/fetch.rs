use crate::composer_config::Config;
use crate::error::{Context, Error, Result, bail};
use crate::php::sha1;
use pcre2::bytes::Regex;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write as _};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Duration;

/// The credentials Composer's IO holds: for each origin a user name and a password, where some passwords only name
/// the kind of token the user name is (`x-oauth-basic`, `private-token`, `oauth2`, `bearer`).
#[derive(Clone)]
pub struct Auth {
    logins: Vec<Login>,
    /// The `gitlab-token` setting, which another login for the same origin may have replaced in `logins`.
    gitlab_tokens: Vec<Login>,
    pub(crate) github_domains: Vec<String>,
    pub(crate) gitlab_domains: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct Login {
    origin: String,
    username: String,
    /// The password, or the kind of token `username` is.
    password_or_kind: String,
}

impl Default for Auth {
    fn default() -> Auth {
        Auth {
            logins: vec![],
            gitlab_tokens: vec![],
            github_domains: vec!["github.com".into()],
            gitlab_domains: vec!["gitlab.com".into()],
        }
    }
}

/// Only the origins: a credential never reaches a log.
impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let origins = self.logins.iter().map(|l| &l.origin);
        f.debug_list().entries(origins).finish()
    }
}

impl Auth {
    /// The credentials of auth.json in `home` and in `project`, and of `env` (`COMPOSER_AUTH`), which wins.
    pub fn load(project: &Path, home: Option<&Path>, env: Option<String>) -> Auth {
        let config = Config::of_project(project, None, home, None, env, Rc::new(|_| None));
        Auth::from_config(&config)
    }

    /// `BaseIO::loadConfiguration`: the auth settings in Composer's order, a later one replacing an earlier one for
    /// the same origin.
    pub fn from_config(config: &Config) -> Auth {
        let mut auth = Auth {
            logins: vec![],
            gitlab_tokens: vec![],
            github_domains: config.strings("github-domains"),
            gitlab_domains: config.strings("gitlab-domains"),
        };
        for (origin, token) in config.logins("github-oauth", "", "") {
            auth.set(&origin, token.0, "x-oauth-basic".into());
        }
        for (origin, token) in config.logins("gitlab-oauth", "token", "token") {
            auth.set(&origin, token.0, "oauth2".into());
        }
        for (origin, (username, password)) in config.logins("gitlab-token", "username", "token") {
            let password = password.unwrap_or_else(|| "private-token".into());
            auth.gitlab_tokens.push(Login {
                origin: origin.clone(),
                username: username.clone(),
                password_or_kind: password.clone(),
            });
            auth.set(&origin, username, password);
        }
        for (origin, (username, password)) in config.logins("http-basic", "username", "password") {
            if let Some(password) = password {
                auth.set(&origin, username, password);
            }
        }
        for (origin, token) in config.logins("bearer", "", "") {
            auth.set(&origin, token.0, "bearer".into());
        }
        auth
    }

    fn set(&mut self, origin: &str, username: String, password_or_kind: String) {
        self.logins.retain(|l| l.origin != origin);
        self.logins.push(Login {
            origin: origin.into(),
            username,
            password_or_kind,
        });
    }

    /// `getAuthentication`: the user name for `origin`, and the password or the kind of token.
    fn login(&self, origin: &str) -> Option<(&str, &str)> {
        (self.logins.iter().find(|l| l.origin == origin))
            .map(|l| (l.username.as_str(), l.password_or_kind.as_str()))
    }

    /// `Url::getOrigin`: the URL's host, plus the port when the URL names one, so a credential for `host` never goes
    /// to `host:8443`, which may be another service; GitHub's subdomains share github.com's credential, and a GitLab
    /// domain configured with a port or a path is found by its host.
    fn origin(&self, url: &str) -> Option<String> {
        let host = url.split("://").nth(1)?.split(['/', '?', '#']).next()?;
        let host = host.rsplit_once('@').map_or(host, |h| h.1);
        if host.ends_with(".github.com") && host != "codeload.github.com" {
            return Some("github.com".into());
        }
        if host == "repo.packagist.org" && self.login(host).is_none() {
            return Some("packagist.org".into());
        }
        if !self.gitlab_domains.iter().any(|d| d == host) {
            for domain in &self.gitlab_domains {
                let (at, path) = domain.split_once('/').unwrap_or((domain, ""));
                let without_port = at.split_once(':').map_or(at, |h| h.0);
                if without_port == host && (without_port != at || !path.is_empty()) {
                    return Some(domain.clone());
                }
            }
        }
        Some(host.into())
    }

    /// `AuthHelper::addAuthenticationOptions`: the header that authenticates a request for `url`, if any.
    fn header(&self, url: &str) -> Option<(&'static str, String)> {
        static REGISTRY: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^[^?#]*/api/v4/(?:group/[^/]+/-|projects/[^/]+)/packages/composer(?:/|[?#]|$)")
                .expect("valid pattern")
        });
        let origin = self.origin(url)?;
        let (username, password) = self.login(&origin)?;
        let authorization = |value: String| Some(("Authorization", value));
        if password == "bearer" {
            return authorization(format!("Bearer {username}"));
        }
        if origin == "github.com" && password == "x-oauth-basic" {
            // The token is for the API alone.
            let api = url
                .get(..23)
                .is_some_and(|u| u.eq_ignore_ascii_case("https://api.github.com/"));
            return api
                .then(|| format!("token {username}"))
                .and_then(authorization);
        }
        if self.gitlab_domains.contains(&origin) {
            if username == "gitlab-ci-token" || password == "gitlab-ci-token" {
                let token = if password == "gitlab-ci-token" {
                    username
                } else {
                    password
                };
                if REGISTRY.is_match(url.as_bytes()).unwrap_or(false) {
                    return authorization(basic("gitlab-ci-token", token));
                }
                return Some(("JOB-TOKEN", token.into()));
            }
            match password {
                "oauth2" => return authorization(format!("Bearer {username}")),
                "private-token" => return Some(("PRIVATE-TOKEN", username.into())),
                _ => {}
            }
        }
        authorization(basic(username, password))
    }
}

/// A URL as errors show it: without the user information and the query, which can carry a token or a signature
/// that grants the download, as Composer's `Url::sanitize` hides passwords and access tokens.
pub fn redact(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    let authority = authority
        .rsplit_once('@')
        .map_or(authority.to_string(), |(_, h)| format!("***@{h}"));
    let path = match path.find(['?', '#']) {
        Some(i) => format!("{}?***", &path[..i]),
        None => path.to_string(),
    };
    let prefix = if url.contains("://") {
        format!("{scheme}://")
    } else {
        String::new()
    };
    format!("{prefix}{authority}{path}")
}

fn basic(user: &str, password_or_kind: &str) -> String {
    format!(
        "Basic {}",
        base64(format!("{user}:{password_or_kind}").as_bytes())
    )
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

pub fn composer_dirs() -> Option<(PathBuf, PathBuf)> {
    composer_dirs_in(&|k| crate::env::var(k))
}

/// [`composer_dirs`] with the variables `env` gives. Whether XDG applies still comes from the process's own
/// environment, which Composer reads from `$_SERVER`; it only decides which directory under `HOME` comes first.
pub fn composer_dirs_in(env: crate::Env) -> Option<(PathBuf, PathBuf)> {
    let xdg_env = std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("XDG_"));
    let xdg = Path::new("/etc/xdg").is_dir() || xdg_env;
    dirs_in(env, xdg, cfg!(target_os = "macos"))
}

fn dirs_in(
    env: &dyn Fn(&str) -> Option<String>,
    xdg: bool,
    macos: bool,
) -> Option<(PathBuf, PathBuf)> {
    let env = |k: &str| env(k).filter(|v| !v.is_empty());
    let composer_home = env("COMPOSER_HOME");
    let user = || env("HOME").map(|h| h.trim_end_matches('/').to_string());
    let home = if let Some(home) = &composer_home {
        home.clone()
    } else {
        let user = user()?;
        let mut dirs = vec![];
        if xdg {
            let config = env("XDG_CONFIG_HOME").unwrap_or_else(|| format!("{user}/.config"));
            dirs.push(format!("{config}/composer"));
        }
        dirs.push(format!("{user}/.composer"));
        (dirs.iter().find(|d| Path::new(d).is_dir()))
            .unwrap_or(&dirs[0])
            .clone()
    };
    let cache = if let Some(dir) = env("COMPOSER_CACHE_DIR") {
        dir
    } else if let Some(home) = &composer_home {
        format!("{home}/cache")
    } else {
        let user = user()?;
        if macos {
            format!("{user}/Library/Caches/composer")
        } else if home == format!("{user}/.composer") && Path::new(&home).join("cache").is_dir() {
            format!("{home}/cache")
        } else if xdg {
            let cache = env("XDG_CACHE_HOME").unwrap_or_else(|| format!("{user}/.cache"));
            format!("{cache}/composer")
        } else {
            format!("{home}/cache")
        }
    };
    Some((PathBuf::from(home), PathBuf::from(cache)))
}

pub fn dist_url(url: &str, reference: Option<&str>) -> String {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?i)^https?://(?:www\.)?github\.com/([^/]+)/([^/]+)/(zip|tar)ball/(.+)$", "github"),
            (r"(?i)^https?://(?:www\.)?github\.com/([^/]+)/([^/]+)/archive/.+\.(zip|tar)(?:\.gz)?$", "github"),
            (r"(?i)^https?://api\.github\.com/repos/([^/]+)/([^/]+)/(zip|tar)ball(?:/.+)?$", "github"),
            (r"(?i)^https?://(?:www\.)?bitbucket\.org/([^/]+)/([^/]+)/get/(.+)\.(zip|tar\.gz|tar\.bz2)$", "bitbucket"),
            (r"(?i)^https?://(?:www\.)?gitlab\.com/api/v[34]/projects/([^/]+)/repository/archive\.(zip|tar\.gz|tar\.bz2|tar)\?sha=.+$", "gitlab"),
        ]
        .into_iter()
        .map(|(p, kind)| (Regex::new(p).expect("valid pattern"), kind))
        .collect()
    });
    let Some(reference) = reference.filter(|r| !r.is_empty()) else {
        return url.to_string();
    };
    for (re, kind) in RULES.iter() {
        let Ok(Some(c)) = re.captures(url.as_bytes()) else {
            continue;
        };
        let g = |i: usize| String::from_utf8_lossy(&c[i]).into_owned();
        return match *kind {
            "github" => format!(
                "https://api.github.com/repos/{}/{}/{}ball/{reference}",
                g(1),
                g(2),
                g(3)
            ),
            "bitbucket" => format!(
                "https://bitbucket.org/{}/{}/get/{reference}.{}",
                g(1),
                g(2),
                g(4)
            ),
            _ => format!(
                "https://gitlab.com/api/v4/projects/{}/repository/archive.{}?sha={reference}",
                g(1),
                g(2)
            ),
        };
    }
    url.to_string()
}

/// `CurlDownloader`'s `$maxRedirects`.
const MAX_REDIRECTS: usize = 20;

/// `CurlDownloader`'s `CURLOPT_CONNECTTIMEOUT`.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// `CurlDownloader`'s `CURLOPT_TIMEOUT`: the most one request may take, however steadily its answer comes.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);
/// The same for a POST, which Composer gives the security-advisories and filter APIs.
const POST_TIMEOUT: Duration = Duration::from_secs(10);
/// `restartJobWithDelay`'s waits before each of the `$maxRetries` retries.
const RETRIES: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_millis(100),
    Duration::from_millis(500),
];

/// `CurlDownloader`'s `$stallTimeout`: the seconds a request may go without a byte, from
/// `COMPOSER_HTTP_STALL_TIMEOUT` when that is all digits; `None` for no limit.
pub fn stall_timeout() -> Option<u32> {
    stall_seconds(crate::env::var("COMPOSER_HTTP_STALL_TIMEOUT").as_deref())
}

fn stall_seconds(variable: Option<&str>) -> Option<u32> {
    match variable.filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())) {
        // More seconds than fit is no limit either.
        Some(seconds) => seconds.parse().ok().filter(|s| *s > 0),
        None => Some(30),
    }
}

/// The settings of Pun's HTTP clients: a request ends after `CONNECT_TIMEOUT` without a connection, or `stall` seconds
/// without a byte.
pub fn client(stall: Option<u32>) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    let silence = stall.map(|s| Duration::from_secs(s.into()));
    ureq::Agent::config_builder()
        .user_agent(format!("pun/{}", env!("CARGO_PKG_VERSION")))
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        // Each read and write starts these again, so a download that moves never reaches them.
        .timeout_per_read(silence)
        .timeout_per_write(silence)
}

/// `error` when the request may be tried again after it: one of the transport, not one of what was asked.
fn passing(error: Error) -> Result<Error> {
    match error {
        Error::Http(_) => Ok(error),
        _ => Err(error),
    }
}

/// The most bytes an answer of a repository or an API may hold.
const MAX_ANSWER: u64 = 256 << 20;

/// What [`Fetcher::repo_api`] gets back.
pub enum Api {
    Body(Vec<u8>),
    /// An answer but a 2xx: its code, its status line (`HTTP/1.1 404 Not Found`), and its body when the answer is
    /// JSON.
    Failed {
        code: u16,
        status: String,
        json: Option<Vec<u8>>,
    },
}

/// A failed answer as Composer reports it: curl's status line (no reason after an HTTP/2 or HTTP/3 code), and the body
/// of an `application/json` answer (`CurlDownloader::failResponse` checks the type in lowercase, with or without
/// `; charset=utf-8`).
fn failed(res: ureq::http::Response<ureq::Body>) -> Api {
    use ureq::http::Version;
    let status = res.status();
    let reason = status.canonical_reason().unwrap_or_default();
    let line = match res.version() {
        Version::HTTP_09 => format!("HTTP/0.9 {} {reason}", status.as_u16()),
        Version::HTTP_10 => format!("HTTP/1.0 {} {reason}", status.as_u16()),
        Version::HTTP_2 => format!("HTTP/2 {}", status.as_u16()),
        Version::HTTP_3 => format!("HTTP/3 {}", status.as_u16()),
        _ => format!("HTTP/1.1 {} {reason}", status.as_u16()),
    };
    let kind = (res.headers().get("content-type"))
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase);
    let is_json = matches!(
        kind.as_deref(),
        Some("application/json" | "application/json; charset=utf-8")
    );
    let json = is_json.then(|| body(res, MAX_ANSWER).unwrap_or_default());
    Api::Failed {
        code: status.as_u16(),
        status: line,
        json,
    }
}

/// The body of `res`, at most `limit` bytes. A timeout is the transport's error, as one before the body is.
fn body(mut res: ureq::http::Response<ureq::Body>, limit: u64) -> Result<Vec<u8>> {
    let mut body = vec![];
    let read = (res.body_mut().with_config().limit(limit))
        .reader()
        .read_to_end(&mut body);
    match read.map_err(ureq::Error::from) {
        Ok(_) => Ok(body),
        Err(e @ ureq::Error::Timeout(_)) => Err(Error::Http(e)),
        Err(e) => Err(Error::Io(e.into_io())),
    }
}

/// A page of an API: the answer's status and body, the page its `Link` header names next, and whether it says the
/// rate limit is used up.
#[derive(Debug)]
pub(crate) struct Page {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
    pub(crate) next: Option<String>,
    pub(crate) rate_limited: bool,
}

/// `getNextPage`: the `rel="next"` URL of a `Link` header.
fn next_page(link: &str) -> Option<String> {
    static NEXT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"<(.+?)>; *rel="next""#).expect("valid pattern"));
    (link.split(',')).find_map(|l| {
        let found = NEXT.captures(l.as_bytes()).ok()??;
        Some(String::from_utf8_lossy(&found[1]).into_owned())
    })
}

/// `CurlDownloader::handleRedirect`: where `location` leads from `url`; `None` for a scheme other than http(s).
fn redirected(url: &str, location: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let web = |u: &str| {
        let scheme = u.split_once("://").map_or("", |(s, _)| s);
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let target = if location.contains("://") && !location.starts_with(['/', '?']) {
        location.to_string()
    } else if location.starts_with("//") {
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        format!("{scheme}://{authority}{location}")
    } else if location.is_empty() {
        return None;
    } else {
        let path = &rest[authority.len()..];
        let path = path.split(['?', '#']).next()?;
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        format!("{scheme}://{authority}{dir}/{location}")
    };
    web(&target).then_some(target)
}

#[derive(Debug)]
pub enum Fetched {
    NotModified,
    NotFound,
    Body(Vec<u8>, Option<String>),
}

/// A host's addresses, once known; its lock is held while they are looked up.
type Resolved = Arc<Mutex<Option<ureq::unversioned::resolver::ResolvedSocketAddrs>>>;

#[derive(Debug, Default)]
struct OnceResolver {
    resolved: Mutex<HashMap<String, Resolved>>,
}

impl ureq::unversioned::resolver::Resolver for OnceResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let key = format!("{:?}{:?}", uri.scheme(), uri.authority());
        let asked = std::time::Instant::now();
        // Only requests to the same host wait for its lookup.
        let host = (self.resolved.lock().expect("the resolver's cache"))
            .entry(key)
            .or_default()
            .clone();
        let mut host = host.lock().expect("the host's addresses");
        if let Some(addrs) = &*host {
            return Ok(addrs.clone());
        }
        // The lookup this one waited for failed after its whole time: another would double the wait, for each request
        // in line.
        if asked.elapsed() >= *timeout.after {
            return Err(ureq::Error::Timeout(timeout.reason));
        }
        let mut addrs = ureq::unversioned::resolver::DefaultResolver::default()
            .resolve(uri, config, timeout)?;
        prefer_reachable(&mut addrs, ATTEMPT_DELAY, GIVE_UP, |addr, limit| {
            std::net::TcpStream::connect_timeout(&addr, limit).is_ok()
        });
        *host = Some(addrs.clone());
        Ok(addrs)
    }
}

/// RFC 8305's connection attempt delay: how long one address has before the next is tried as well.
const ATTEMPT_DELAY: Duration = Duration::from_millis(250);
/// How long the race waits for any address; after it, ureq tries them in the resolver's order.
const GIVE_UP: Duration = CONNECT_TIMEOUT;

/// Moves the first of `addrs` that accepts a TCP connection to the front, racing them as happy eyeballs (RFC 8305)
/// does: the families interleaved, a new attempt every `delay` or as soon as one fails. ureq tries a host's
/// addresses one after another, each for its share of the connect timeout, so on a network whose IPv6 route drops
/// packets every connection to a host with an AAAA record (repo.packagist.org) would wait seconds before it tried
/// IPv4. curl, and so Composer, races the families.
fn prefer_reachable(
    addrs: &mut [SocketAddr],
    delay: Duration,
    give_up: Duration,
    connect: fn(SocketAddr, Duration) -> bool,
) {
    if addrs.len() < 2 {
        return;
    }
    let (v6, v4): (Vec<usize>, Vec<usize>) = (0..addrs.len()).partition(|&i| addrs[i].is_ipv6());
    let first_v6 = addrs[0].is_ipv6();
    let (a, b) = if first_v6 { (v6, v4) } else { (v4, v6) };
    let mut order = vec![];
    for i in 0..a.len().max(b.len()) {
        order.extend(a.get(i));
        order.extend(b.get(i));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let deadline = std::time::Instant::now() + give_up;
    let (mut started, mut failed) = (0, 0);
    let won = loop {
        if let Some(&i) = order.get(started) {
            let (tx, addr) = (tx.clone(), addrs[i]);
            // Detached: an attempt into a black hole outlives the race, until `give_up`.
            std::thread::spawn(move || tx.send((i, connect(addr, give_up))));
            started += 1;
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let wait = if started < order.len() {
            delay.min(left)
        } else {
            left
        };
        match rx.recv_timeout(wait) {
            Ok((i, true)) => break Some(i),
            Ok(_) => failed += 1,
            Err(_) if started < order.len() => {}
            Err(_) => break None,
        }
        if failed == order.len() {
            break None;
        }
    };
    if let Some(i) = won {
        addrs[..=i].rotate_right(1);
    }
}

pub struct Fetcher {
    agent: ureq::Agent,
    cache: Option<PathBuf>,
    auth: RwLock<Auth>,
    secure_http: bool,
    /// The seconds without a byte after which a request fails.
    stall: Option<u32>,
    pub(crate) vcs: crate::vcs::Settings,
    /// Whether git's own config has a token for an origin auth.json has none for, by origin; see `authorize`.
    authorized: Mutex<HashMap<String, bool>>,
    warnings: Mutex<Vec<String>>,
    /// The hosts a test serves itself: requests for the first URL prefix go to the second.
    #[cfg(test)]
    pub(crate) routes: Vec<(String, String)>,
    /// Where Pun keeps what it worked out from Composer's cached metadata, beside that cache, never in it.
    parsed: Option<PathBuf>,
    /// The shared lock on Pun's package caches, held while the fetcher keeps metadata in them.
    cache_lock: Option<std::fs::File>,
}

impl Fetcher {
    pub fn new(cache: Option<PathBuf>, auth: Auth, secure_http: bool) -> Fetcher {
        Fetcher::stalling_after(stall_timeout(), cache, auth, secure_http)
    }

    fn stalling_after(
        stall: Option<u32>,
        cache: Option<PathBuf>,
        auth: Auth,
        secure_http: bool,
    ) -> Fetcher {
        let config = client(stall)
            // The tests' own servers have no certificate; `send` checks each URL itself.
            .https_only(secure_http && !cfg!(test))
            .http_status_as_error(false)
            .max_redirects(0)
            .max_idle_connections(64)
            .max_idle_connections_per_host(64)
            .timeout_per_call(Some(REQUEST_TIMEOUT))
            .build();
        let agent = ureq::Agent::with_parts(
            config,
            ureq::unversioned::transport::DefaultConnector::new(),
            OnceResolver::default(),
        );
        Fetcher {
            agent,
            vcs: crate::vcs::Settings::in_cache(cache.as_deref()),
            cache,
            auth: RwLock::new(auth),
            secure_http,
            stall,
            authorized: Mutex::default(),
            warnings: Mutex::default(),
            #[cfg(test)]
            routes: vec![],
            parsed: None,
            cache_lock: None,
        }
    }

    /// Reads version control repositories with these settings.
    #[must_use]
    pub fn with_vcs(mut self, settings: crate::vcs::Settings) -> Fetcher {
        self.vcs = settings;
        self
    }

    pub(crate) fn warn(&self, message: String) {
        (self.warnings.lock().expect("the warnings")).push(message);
    }

    /// The warnings since the last call, for the command to print.
    pub fn warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().expect("the warnings"))
    }

    pub(crate) fn github_domains(&self) -> Vec<String> {
        self.auth.read().expect("the auth").github_domains.clone()
    }

    pub(crate) fn gitlab_domains(&self) -> Vec<String> {
        self.auth.read().expect("the auth").gitlab_domains.clone()
    }

    pub(crate) fn secure_http(&self) -> bool {
        self.secure_http
    }

    /// The user name and the password for `origin`, a host with its port.
    pub(crate) fn login(&self, origin: &str) -> Option<(String, String)> {
        let auth = self.auth.read().expect("the auth");
        auth.login(origin).map(|(u, p)| (u.into(), p.into()))
    }

    /// Whether the login for `origin` is a GitLab token, which Composer doesn't replace once it was refused.
    pub(crate) fn has_gitlab_token(&self, origin: &str) -> bool {
        const KINDS: [&str; 3] = ["gitlab-ci-token", "private-token", "oauth2"];
        let auth = self.auth.read().expect("the auth");
        auth.gitlab_domains.iter().any(|d| d == origin)
            && (auth.login(origin)).is_some_and(|(u, p)| KINDS.contains(&p) || u == KINDS[0])
    }

    /// `GitHub::authorizeOAuth` and `GitLab::authorizeOAuth`: takes the token git's config has for `origin`
    /// (`github.accesstoken`, `gitlab.accesstoken`, `gitlab.deploytoken`), or the `gitlab-token` setting; whether
    /// there is one.
    pub(crate) fn authorize(&self, origin: &str) -> bool {
        let mut known = self.authorized.lock().expect("the auth");
        if let Some(found) = known.get(origin) {
            return *found;
        }
        let auth = self.auth.read().expect("the auth").clone();
        let bare = origin.split_once(':').map_or(origin, |o| o.0);
        let is = |domains: &[String]| domains.iter().any(|d| d == origin);
        let config = |key: &str| crate::vcs::git_config(&self.vcs.root, key);
        let login = if is(&auth.github_domains) {
            config("github.accesstoken").map(|t| (t, "x-oauth-basic".into()))
        } else if is(&auth.gitlab_domains) || auth.gitlab_domains.iter().any(|d| d == bare) {
            let deploy = || {
                let user = config("gitlab.deploytoken.user")?;
                Some((user, config("gitlab.deploytoken.token")?))
            };
            let own = |at: &str| auth.gitlab_tokens.iter().find(|l| l.origin == at);
            (config("gitlab.accesstoken").map(|t| (t, "oauth2".into())))
                .or_else(deploy)
                .or_else(|| {
                    let token = own(bare).or_else(|| own(origin))?;
                    Some((token.username.clone(), token.password_or_kind.clone()))
                })
        } else {
            None
        };
        known.insert(origin.into(), login.is_some());
        let Some((username, password)) = login else {
            return false;
        };
        (self.auth.write().expect("the auth")).set(origin, username, password);
        true
    }

    /// `Config::prohibitUrlByConfig`: refuses an unencrypted `url` under `secure-http`, also behind a git transport
    /// prefix (`ext::http://`).
    pub(crate) fn prohibited(&self, url: &str) -> Result<()> {
        static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^(?:[a-z][a-z0-9+.-]*::)*(?:http|git|ftp|svn)://")
                .expect("valid pattern")
        });
        if self.secure_http && PREFIX.is_match(url.as_bytes())? {
            bail!(
                "Your configuration does not allow connections to {}. See https://getcomposer.org/doc/06-config.md#secure-http for details.",
                redact(url)
            );
        }
        Ok(())
    }

    /// GETs `url`, or POSTs the content type and the body in `post` to it, following redirects as Composer does: each
    /// hop is the same request with the credential of its own origin, never the one before's, and only http and https
    /// are followed. `total` is the most a hop may take.
    fn send(
        &self,
        url: &str,
        since: Option<&str>,
        post: Option<(&str, &[u8])>,
        total: Option<Duration>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        if let Some(path) = local_path(url) {
            return local(path, url);
        }
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            self.prohibited(&url)?;
            #[cfg(test)]
            let target = &(self.routes.iter())
                .find_map(|(from, to)| Some(format!("{to}{}", url.strip_prefix(from.as_str())?)))
                .unwrap_or_else(|| url.clone());
            #[cfg(not(test))]
            let target = &url;
            let mut headers = vec![];
            headers.extend(self.auth.read().expect("the auth").header(&url));
            headers.extend(since.map(|s| ("If-Modified-Since", s.to_string())));
            let res = if let Some((content_type, body)) = post {
                let req = self.agent.post(target).header("Content-Type", content_type);
                let req = req.config().timeout_per_call(total).build();
                (headers
                    .into_iter()
                    .fold(req, |req, (k, v)| req.header(k, v)))
                .send(body)?
            } else {
                let mut req = self.agent.get(target);
                // The agent's own needs no config of the request's.
                if total != Some(REQUEST_TIMEOUT) {
                    req = req.config().timeout_per_call(total).build();
                }
                (headers
                    .into_iter()
                    .fold(req, |req, (k, v)| req.header(k, v)))
                .call()?
            };
            if !matches!(res.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok(res);
            }
            let location = (res.headers().get("location")).and_then(|v| v.to_str().ok());
            url = (location.and_then(|l| redirected(&url, l)))
                .with_context(|| format!("{} redirects nowhere Pun can follow", redact(&url)))?;
        }
        bail!("{} redirects too many times", redact(&url))
    }

    /// Waits for the next try of a request that failed with `error`, after `attempt` retries (`tick`'s and
    /// `restartJobWithDelay`'s); returns `error` when there is none left.
    fn again(&self, attempt: &mut usize, error: Error) -> Result<()> {
        let Some(wait) = RETRIES.get(*attempt) else {
            return Err(self.worded(error, REQUEST_TIMEOUT));
        };
        std::thread::sleep(*wait);
        *attempt += 1;
        Ok(())
    }

    /// A timeout in curl's words, with Composer's hint when the server stalled.
    fn worded(&self, error: Error, total: Duration) -> Error {
        use ureq::Timeout::{Connect, PerRead, PerWrite, Resolve};
        let Error::Http(ureq::Error::Timeout(timeout)) = error else {
            return error;
        };
        Error::msg(match (timeout, self.stall) {
            (PerRead | PerWrite, Some(seconds)) => format!(
                "Operation too slow. Less than 1 bytes/sec transferred the last {seconds} seconds (if the server is merely slow to respond, set COMPOSER_HTTP_STALL_TIMEOUT to a higher number of seconds, or 0 to disable this check)"
            ),
            (Resolve | Connect, _) => format!(
                "Connection timed out after {} seconds",
                CONNECT_TIMEOUT.as_secs()
            ),
            _ => format!("Operation timed out after {} seconds", total.as_secs()),
        })
    }

    /// GETs a page of a hosting service's API; a status that isn't a success comes back as it is, once a passing
    /// failure was tried again (as `CurlDownloader::isStatusCodeRetryNeeded` picks them) and git's own token was.
    pub(crate) fn api(&self, url: &str) -> Result<Page> {
        let mut attempt = 0;
        let mut authorized = false;
        loop {
            let res = match self.send(url, None, None, Some(REQUEST_TIMEOUT)) {
                Ok(res) => res,
                Err(e) => {
                    self.again(&mut attempt, passing(e)?)?;
                    continue;
                }
            };
            let status = res.status().as_u16();
            let header = |name: &str| {
                (res.headers().get(name).and_then(|v| v.to_str().ok())).map(str::to_string)
            };
            let wait = header("retry-after").and_then(|v| v.parse::<u64>().ok());
            let (next, remaining) = (header("link"), header("x-ratelimit-remaining"));
            let transient = matches!(status, 423 | 425 | 500 | 502 | 503 | 504 | 507 | 510)
                || status == 429 && wait.is_some_and(|w| w <= 60);
            if transient && let Some(delay) = RETRIES.get(attempt) {
                let wait = wait.filter(|w| *w <= 60).map(Duration::from_secs);
                std::thread::sleep(wait.unwrap_or(*delay));
                attempt += 1;
                continue;
            }
            let origin = self.auth.read().expect("the auth").origin(url);
            if matches!(status, 401 | 403)
                && !std::mem::replace(&mut authorized, true)
                && origin.is_some_and(|o| !self.has_gitlab_token(&o) && self.authorize(&o))
            {
                continue;
            }
            let body = match body(res, MAX_ANSWER) {
                Ok(body) => body,
                Err(e) => {
                    self.again(&mut attempt, passing(e)?)?;
                    continue;
                }
            };
            return Ok(Page {
                status,
                body,
                next: next.as_deref().and_then(next_page),
                rate_limited: remaining.is_some_and(|r| r.trim() == "0"),
            });
        }
    }

    /// Keeps what Pun works out from repository metadata in Pun's `cache` (`metadata/v1`), with the shared lock on
    /// Pun's package caches (see [`crate::store::lock_caches`]) for as long as the fetcher lives.
    #[must_use]
    pub fn with_pun_cache(mut self, cache: Option<PathBuf>) -> Fetcher {
        self.cache_lock = (cache.as_deref())
            .and_then(|c| crate::store::lock_caches(c, false, || true).ok().flatten());
        self.with_parsed_cache(cache.map(|c| c.join("metadata").join("v1")))
    }

    /// Keeps what Pun works out from the metadata in Composer's cache under `dir` (in Pun's own cache), so a file
    /// that comes back unchanged is not parsed again.
    #[must_use]
    pub fn with_parsed_cache(mut self, dir: Option<PathBuf>) -> Fetcher {
        self.parsed = dir;
        self
    }

    pub(crate) fn parsed_cache(&self) -> Option<&Path> {
        self.parsed.as_deref()
    }

    pub fn archive(&self, package: &Map<String, Value>) -> Result<(Vec<u8>, bool)> {
        let name = package["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let dist = package
            .get("dist")
            .and_then(Value::as_object)
            .context("no dist")?;
        let kind = dist.get("type").and_then(Value::as_str).unwrap_or("zip");
        // The type names the cache file, so one `unpack` can't extract is refused before the cache is touched.
        if !matches!(kind, "zip" | "tar") {
            bail!("dist type `{kind}` is not supported yet");
        }
        let raw = dist
            .get("url")
            .and_then(Value::as_str)
            .context("dist without a url")?;
        let url = dist_url(raw, dist.get("reference").and_then(Value::as_str));
        let shasum = dist
            .get("shasum")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let cached = self.archive_path(&name, &url, kind);
        if let Some(path) = &cached
            && let Ok(bytes) = std::fs::read(path)
            && shasum.is_none_or(|s| s == sha1(&bytes))
        {
            return Ok((bytes, true));
        }
        self.prohibited(&url)?;
        let shown = redact(&url);
        let bytes = self
            .get(&url)
            .with_context(|| format!("downloading {name} from {shown}"))?;
        if let Some(want) = shasum {
            let got = sha1(&bytes);
            if got != want {
                bail!(
                    "the {name} archive from {shown} has sha1 {got}, but composer.lock expects {want}; it may have been tampered with"
                );
            }
        }
        if let Some(path) = cached.filter(|_| !self.vcs.read_only) {
            // The cache is best effort, as Composer's: a failed write only costs a download next time.
            let _ = store(&path, &bytes);
        }
        Ok((bytes, false))
    }

    /// Where Composer's cache keeps the archive of `name` from `url`.
    fn archive_path(&self, name: &str, url: &str, kind: &str) -> Option<PathBuf> {
        (self.cache.as_ref()).map(|c| {
            c.join("files")
                .join(name)
                .join(format!("{}.{kind}", sha1(url.as_bytes())))
        })
    }

    /// The size of the archive `archive` would read from Composer's cache; `None` when it would download it.
    pub fn cached_archive_size(&self, package: &Map<String, Value>) -> Option<u64> {
        let name = package.get("name")?.as_str()?.to_ascii_lowercase();
        let dist = package.get("dist")?.as_object()?;
        let kind = dist.get("type").and_then(Value::as_str).unwrap_or("zip");
        let url = dist_url(
            dist.get("url")?.as_str()?,
            dist.get("reference").and_then(Value::as_str),
        );
        let path = self.archive_path(&name, &url, kind)?;
        Some(std::fs::metadata(path).ok()?.len())
    }

    pub fn cache_dir(&self) -> Option<&Path> {
        self.cache.as_deref()
    }

    pub fn metadata(&self, url: &str, since: Option<&str>) -> Result<Fetched> {
        let mut attempt = 0;
        loop {
            let error = match self.send(url, since, None, Some(REQUEST_TIMEOUT)) {
                Ok(res) if res.status().as_u16() == 304 => return Ok(Fetched::NotModified),
                Ok(res) if res.status().as_u16() == 404 => return Ok(Fetched::NotFound),
                Ok(res) if res.status().is_success() => {
                    let modified = (res.headers().get("last-modified"))
                        .and_then(|v| v.to_str().ok())
                        .map(String::from);
                    match body(res, MAX_ANSWER) {
                        Ok(body) => return Ok(Fetched::Body(body, modified)),
                        Err(e) => passing(e)?,
                    }
                }
                Ok(res) => {
                    let status = res.status().as_u16();
                    if !(status == 429 || status >= 500) {
                        bail!("HTTP {status} from {}", redact(url));
                    }
                    Error::msg(format!("HTTP {status} from {}", redact(url)))
                }
                Err(e) => passing(e)?,
            };
            self.again(&mut attempt, error)?;
        }
    }

    /// GETs `url` as Composer's `HttpDownloader::get` asks a repository's search API or package list: a 2xx answer's
    /// body; for any other answer its status line and, when it is JSON, its body, which Composer's
    /// `CurlDownloader::failResponse` puts in its error. A passing failure is tried again as
    /// `CurlDownloader::isStatusCodeRetryNeeded` picks them, as [`Fetcher::api`] does.
    pub fn repo_api(&self, url: &str) -> Result<Api> {
        let mut attempt = 0;
        loop {
            let error = match self.send(url, None, None, Some(REQUEST_TIMEOUT)) {
                Ok(res) if res.status().is_success() => match body(res, MAX_ANSWER) {
                    Ok(body) => return Ok(Api::Body(body)),
                    Err(e) => passing(e)?,
                },
                Ok(res) => {
                    let code = res.status().as_u16();
                    let wait = (res.headers().get("retry-after"))
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok());
                    let transient = matches!(code, 423 | 425 | 500 | 502 | 503 | 504 | 507 | 510)
                        || code == 429 && wait.is_some_and(|w| w <= 60);
                    if !(transient && RETRIES.get(attempt).is_some()) {
                        return Ok(failed(res));
                    }
                    Error::msg(format!("HTTP {code} from {}", redact(url)))
                }
                Err(e) => passing(e)?,
            };
            self.again(&mut attempt, error)?;
        }
    }

    /// POSTs `content` (of `content_type`) to `url`, as Composer's security-advisories and filter APIs are asked; any
    /// answer but a 2xx is an error, and a 429 or 5xx is tried again twice. A timeout is not, as Composer retries
    /// no POST.
    pub fn post(&self, url: &str, content_type: &str, content: &[u8]) -> Result<Vec<u8>> {
        let mut attempt = 0;
        loop {
            let sent = self.send(url, None, Some((content_type, content)), Some(POST_TIMEOUT));
            let answer = sent.and_then(|res| {
                let status = res.status();
                let content = if status.is_success() {
                    body(res, MAX_ANSWER)?
                } else {
                    vec![]
                };
                Ok((status, content))
            });
            let error = match answer {
                Ok((status, content)) if status.is_success() => return Ok(content),
                Ok((status, _)) => {
                    let status = status.as_u16();
                    let error = Error::msg(format!("HTTP {status} from {}", redact(url)));
                    if !(status == 429 || status >= 500) {
                        return Err(error);
                    }
                    error
                }
                Err(e @ Error::Http(ureq::Error::Timeout(_))) => {
                    return Err(self.worded(e, POST_TIMEOUT))
                        .with_context(|| format!("posting to {}", redact(url)));
                }
                Err(Error::Http(e)) => Error::msg(format!("posting to {}: {e}", redact(url))),
                Err(e) => return Err(e),
            };
            attempt += 1;
            if attempt == 3 {
                return Err(error);
            }
            std::thread::sleep(std::time::Duration::from_millis(500 << (attempt - 1)));
        }
    }

    /// Downloads `url`, for as long as bytes come: Composer also ends a download after `REQUEST_TIMEOUT`, but a PHP
    /// setting (`default_socket_timeout`), which Pun doesn't read, gives a slow line longer.
    pub(crate) fn get(&self, url: &str) -> Result<Vec<u8>> {
        let mut attempt = 0;
        loop {
            let error = match self.send(url, None, None, None) {
                Ok(res) if res.status().is_success() => match body(res, MAX_DOWNLOAD) {
                    Ok(body) => return Ok(body),
                    Err(e) => passing(e)?,
                },
                Ok(res) => {
                    let status = res.status().as_u16();
                    if !(status == 429 || status >= 500) {
                        bail!("HTTP {status}");
                    }
                    Error::msg(format!("HTTP {status}"))
                }
                Err(e) => passing(e)?,
            };
            self.again(&mut attempt, error)?;
        }
    }
}

/// `HttpDownloader` hands a URL that isn't http(s) to `RemoteFilesystem`, whose `file_get_contents` reads a `file://`
/// URL, or a path, from the disk: the path, for one of those.
fn local_path(url: &str) -> Option<&str> {
    match url.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file://") => Some(&url[7..]),
        _ => (!url.contains("://")).then_some(url),
    }
}

/// The file at `path` as `RemoteFilesystem` answers it: its bytes, without headers, or its error, which is not tried
/// again.
fn local(path: &str, url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(ureq::http::Response::new(ureq::Body::builder().data(bytes))),
        Err(e) => {
            // PHP's warning, as `strerror` words it, without Rust's "(os error N)".
            let text = e.to_string();
            let reason = text.split(" (os error").next().unwrap_or(&text);
            bail!("The \"{url}\" file could not be downloaded: Failed to open stream: {reason}")
        }
    }
}

/// Writes `bytes` to `path` through a temporary file, so a reader never sees half a file. The temporary file is
/// created new (`O_EXCL`), so an entry already at its name, such as a link to another file, is never written through.
pub fn store(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/")))?;
    let mut attempt = 0;
    let (tmp, mut file) = loop {
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}-{attempt}.tmp", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(file) => break (PathBuf::from(tmp), file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(bytes);
    drop(file);
    written
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

static METADATA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\._.*|\.DS_Store|__MACOSX|\.AppleDouble|\.fseventsd|\.Spotlight-V100|\.Trashes|(?i:thumbs\.db|desktop\.ini))$")
        .expect("valid pattern")
});

/// The most bytes a download may hold, the most one archive may expand to, and the most entries it may hold. The
/// largest Composer dists are a few hundred MB with some tens of thousands of files, so these only stop an archive
/// made to fill the memory or the disk.
const MAX_DOWNLOAD: u64 = 2 << 30;
const MAX_EXPANDED: u64 = 8 << 30;
const MAX_ENTRIES: usize = 1_000_000;

/// Reads `inner`, failing once the readers sharing `used` have read more than `MAX_EXPANDED` bytes.
struct Budget<'a, R> {
    inner: R,
    used: &'a AtomicU64,
}

impl<R: Read> Read for Budget<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if self.used.fetch_add(n as u64, Ordering::Relaxed) + n as u64 > MAX_EXPANDED {
            return Err(std::io::Error::other(format!(
                "the archive expands past {} GiB",
                MAX_EXPANDED >> 30
            )));
        }
        Ok(n)
    }
}

pub fn unpack(kind: &str, bytes: &[u8], target: &Path) -> Result<()> {
    let parent = target.parent().context("target without a parent")?;
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".pun-{}-{}",
        target.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let used = AtomicU64::new(0);
    let result = (|| -> Result<()> {
        let links = match kind {
            "zip" => unzip(bytes, &tmp, &used)?,
            "tar" => untar(bytes, &tmp, &used)?,
            other => bail!("dist type `{other}` is not supported yet"),
        };
        let entries: Vec<PathBuf> = std::fs::read_dir(&tmp)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        let mut content: Vec<&PathBuf> = vec![];
        for p in &entries {
            if !METADATA.is_match(p.file_name().unwrap_or_default().as_encoded_bytes())? {
                content.push(p);
            }
        }
        // A sole directory is the archive's wrapper; a sole symlink is not, so the package root is a directory.
        let from = match content.as_slice() {
            [only] if std::fs::symlink_metadata(only).is_ok_and(|m| m.is_dir()) => (*only).clone(),
            _ => tmp.clone(),
        };
        // Links are checked against the package as installed, below the wrapper.
        for link in links.iter().filter(|l| l.starts_with(&from)) {
            if escapes(&from, link) {
                let _ = std::fs::remove_file(link);
            }
        }
        remove(target)?;
        std::fs::rename(&from, target)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Whether the symlink `link` below `root` leads outside it, following each link on the way as the kernel would: an
/// absolute target, or a `..` that climbs past `root`.
fn escapes(root: &Path, link: &Path) -> bool {
    use std::ffi::OsString;
    use std::path::Component;
    let Ok(rel) = link.strip_prefix(root) else {
        return true;
    };
    let path = |at: &[OsString]| root.join(at.iter().collect::<PathBuf>());
    let mut at: Vec<OsString> = rel.iter().map(Into::into).collect();
    // The components still to walk, the next one last; `None` is a `..`.
    let mut todo: Vec<Option<OsString>> = vec![];
    // `at` is a symlink here; 40 is Linux's limit on the links one lookup follows.
    for _ in 0..40 {
        let Ok(target) = std::fs::read_link(path(&at)) else {
            return true;
        };
        at.pop();
        let mut parts = vec![];
        for c in target.components() {
            match c {
                Component::Normal(n) => parts.push(Some(n.to_os_string())),
                Component::ParentDir => parts.push(None),
                Component::CurDir => {}
                Component::RootDir | Component::Prefix(_) => return true,
            }
        }
        todo.extend(parts.into_iter().rev());
        loop {
            match todo.pop() {
                None => return false,
                Some(None) => {
                    if at.pop().is_none() {
                        return true;
                    }
                }
                Some(Some(name)) => {
                    at.push(name);
                    if std::fs::symlink_metadata(path(&at)).is_ok_and(|m| m.is_symlink()) {
                        break;
                    }
                }
            }
        }
    }
    true
}

/// Unpacks a tar into `dir` as `tar::Archive::unpack` does (directories last, so their modes don't stop their
/// files); the symlinks it made.
fn untar(bytes: &[u8], dir: &Path, used: &AtomicU64) -> Result<Vec<PathBuf>> {
    let reader: Box<dyn Read> = if bytes.starts_with(&[0x1f, 0x8b]) {
        Box::new(flate2::read::GzDecoder::new(bytes))
    } else {
        Box::new(bytes)
    };
    let mut archive = tar::Archive::new(Budget {
        inner: reader,
        used,
    });
    let mut directories = vec![];
    let mut links = vec![];
    for (n, entry) in archive.entries()?.enumerate() {
        if n == MAX_ENTRIES {
            bail!("the archive holds more than {MAX_ENTRIES} entries");
        }
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        if kind == tar::EntryType::Directory {
            directories.push(entry);
            continue;
        }
        let path: PathBuf = (entry.path()?.components())
            .filter(|c| matches!(c, std::path::Component::Normal(_)))
            .collect();
        if entry.unpack_in(dir)? && kind == tar::EntryType::Symlink {
            links.push(dir.join(path));
        }
    }
    directories.sort_by(|a, b| b.path_bytes().cmp(&a.path_bytes()));
    for mut d in directories {
        d.unpack_in(dir)?;
    }
    Ok(links)
}

/// Unpacks a zip into `dir`; the symlinks it made.
fn unzip(bytes: &[u8], dir: &Path, used: &AtomicU64) -> Result<Vec<PathBuf>> {
    use rayon::prelude::*;
    use std::os::unix::fs::PermissionsExt;
    let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    if archive.len() > MAX_ENTRIES {
        bail!("the archive holds more than {MAX_ENTRIES} entries");
    }
    // Every directory first, each once and parents before children, so writing a file creates nothing: a
    // `create_dir_all` per file costs a failed `mkdir` per file, thousands in a large package.
    let mut dirs = std::collections::BTreeSet::new();
    let mut raw = archive.clone();
    for i in 0..raw.len() {
        let entry = raw.by_index_raw(i)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let leaf = if entry.is_dir() {
            Some(name.as_path())
        } else {
            name.parent()
        };
        dirs.extend(
            leaf.into_iter()
                .flat_map(Path::ancestors)
                .filter(|a| !a.as_os_str().is_empty())
                .map(Path::to_path_buf),
        );
    }
    for d in &dirs {
        std::fs::create_dir(dir.join(d))?;
    }
    let links = std::sync::Mutex::new(vec![]);
    (0..archive.len()).into_par_iter().try_for_each_init(
        || archive.clone(),
        |archive, i| -> Result<()> {
            let mut entry = archive.by_index(i)?;
            let Some(name) = entry.enclosed_name() else {
                return Ok(());
            };
            if entry.is_dir() {
                return Ok(());
            }
            let path = dir.join(name);
            let mode = entry.unix_mode();
            if entry.is_symlink() {
                // PATH_MAX: a longer target can't be followed.
                let mut target = String::new();
                (&mut entry).take(4097).read_to_string(&mut target)?;
                if target.len() <= 4096 {
                    (links
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner))
                    .push((path, target));
                }
                return Ok(());
            }
            let mut out = std::fs::File::create(&path)?;
            std::io::copy(
                &mut Budget {
                    inner: &mut entry,
                    used,
                },
                &mut out,
            )?;
            if let Some(mode) = mode.filter(|m| m & 0o111 != 0) {
                std::fs::set_permissions(
                    &path,
                    std::fs::Permissions::from_mode((mode & 0o777) | 0o600),
                )?;
            }
            Ok(())
        },
    )?;
    // Last, so no file is written through a link.
    Ok((links
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner))
    .into_iter()
    .filter(|(path, target)| {
        !target.starts_with('/') && std::os::unix::fs::symlink(target, path).is_ok()
    })
    .map(|(path, _)| path)
    .collect())
}

/// Links the path repository `url` into `target`, or with `mirror` (its `symlink: false`) copies it there, as
/// Composer's `PathDownloader` does.
pub fn link_path(url: &str, base: &Path, target: &Path, mirror: bool) -> Result<()> {
    let source = if Path::new(url).is_absolute() {
        PathBuf::from(url)
    } else {
        base.join(url)
    };
    let source = std::fs::canonicalize(&source)
        .with_context(|| format!("path repository {url} does not exist"))?;
    remove(target)?;
    std::fs::create_dir_all(target.parent().context("target without a parent")?)?;
    if mirror {
        return Ok(copy_tree(&source, &source, target)?);
    }
    let parent = std::fs::canonicalize(target.parent().unwrap_or(target))?;
    let relative =
        crate::paths::shortest(&parent.to_string_lossy(), &source.to_string_lossy(), true);
    std::os::unix::fs::symlink(format!("{}/", relative.trim_end_matches('/')), target)?;
    Ok(())
}

/// Copies `from`, below the path repository `root`, to `to` as Composer's mirror does (Symfony's `mirror` over an
/// `ArchivableFilesFinder`): without version control directories, and without a symlink that leads outside `root`.
fn copy_tree(root: &Path, from: &Path, to: &Path) -> std::io::Result<()> {
    const VCS: [&str; 9] = [
        ".svn",
        "_svn",
        "CVS",
        "_darcs",
        ".arch-params",
        ".monotone",
        ".bzr",
        ".git",
        ".hg",
    ];
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if VCS.iter().any(|v| name == *v) {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        let kind = e.file_type()?;
        if kind.is_symlink() {
            if std::fs::canonicalize(&src).is_ok_and(|real| real.starts_with(root)) {
                std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)?;
            }
        } else if kind.is_dir() {
            copy_tree(root, &src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

pub fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    /// A URL that isn't http(s) is read from the disk, as Composer's `RemoteFilesystem` reads it with
    /// `file_get_contents`: a `file://` URL in any case, or a path, for metadata (without a date to ask again with)
    /// and archives alike, whatever secure-http says; a missing file is Composer's error (its own output).
    #[test]
    fn reads_local_files_as_composer() {
        let t = scratch("local");
        let file = t.join("packages.json");
        std::fs::write(&file, b"{}").unwrap();
        let path = file.to_str().unwrap();
        let fetcher = Fetcher::new(None, Auth::default(), true);
        for url in [
            format!("file://{path}"),
            format!("FILE://{path}"),
            path.to_string(),
        ] {
            assert_eq!(fetcher.get(&url).unwrap(), b"{}", "{url}");
        }
        let since = Some("Mon, 01 Jan 2024 00:00:00 GMT");
        match fetcher.metadata(&format!("file://{path}"), since).unwrap() {
            Fetched::Body(body, modified) => assert_eq!((body, modified), (b"{}".to_vec(), None)),
            _ => panic!("the file"),
        }
        let package =
            json!({"name": "acme/z", "dist": {"type": "zip", "url": format!("file://{path}")}});
        assert_eq!(
            fetcher.archive(package.as_object().unwrap()).unwrap(),
            (b"{}".to_vec(), false)
        );
        assert_eq!(
            fetcher
                .get("file:///nope/acme/missing.json")
                .unwrap_err()
                .to_string(),
            "The \"file:///nope/acme/missing.json\" file could not be downloaded: Failed to open stream: No such file or directory"
        );
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn composer_dirs_match_composer() {
        let t = scratch("dirs");
        for d in [
            "a",
            "b/.composer/cache",
            "c/cfg/composer",
            "d/.config/composer",
            "d/.composer",
        ] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        let t = t.to_string_lossy();
        let dirs = |vars: &[(&str, String)], xdg: bool, macos: bool| {
            let env = |k: &str| vars.iter().find(|v| v.0 == k).map(|v| v.1.clone());
            dirs_in(&env, xdg, macos).map(|(h, c)| {
                (
                    h.to_string_lossy().into_owned(),
                    c.to_string_lossy().into_owned(),
                )
            })
        };
        let pair = |h: &str, c: &str| Some((h.to_string(), c.to_string()));
        let home = |d: &str| ("HOME", format!("{t}/{d}"));
        let set = |k: &'static str, v: &str| (k, v.to_string());
        assert_eq!(
            dirs(
                &[
                    set("COMPOSER_HOME", "/x"),
                    set("COMPOSER_CACHE_DIR", "/c"),
                    home("a")
                ],
                true,
                false
            ),
            pair("/x", "/c")
        );
        assert_eq!(
            dirs(&[set("COMPOSER_HOME", "/x"), home("a")], true, true),
            pair("/x", "/x/cache")
        );
        assert_eq!(
            dirs(&[home("a/")], true, false),
            pair(
                &format!("{t}/a/.config/composer"),
                &format!("{t}/a/.cache/composer")
            )
        );
        assert_eq!(
            dirs(&[home("b")], true, false),
            pair(
                &format!("{t}/b/.composer"),
                &format!("{t}/b/.composer/cache")
            )
        );
        let xdg = [
            home("c"),
            ("XDG_CONFIG_HOME", format!("{t}/c/cfg")),
            ("XDG_CACHE_HOME", format!("{t}/c/cch")),
        ];
        assert_eq!(
            dirs(&xdg, true, false),
            pair(
                &format!("{t}/c/cfg/composer"),
                &format!("{t}/c/cch/composer")
            )
        );
        assert_eq!(
            dirs(&[home("d")], true, false),
            pair(
                &format!("{t}/d/.config/composer"),
                &format!("{t}/d/.cache/composer")
            )
        );
        assert_eq!(
            dirs(&[home("a")], false, false),
            pair(
                &format!("{t}/a/.composer"),
                &format!("{t}/a/.composer/cache")
            )
        );
        assert_eq!(
            dirs(&[home("b")], false, true),
            pair(
                &format!("{t}/b/.composer"),
                &format!("{t}/b/Library/Caches/composer")
            )
        );
        assert_eq!(dirs(&[set("HOME", "")], true, false), None);
        assert_eq!(dirs(&[set("COMPOSER_CACHE_DIR", "/c")], true, false), None);
        assert!(composer_dirs().is_some(), "HOME is set in tests");
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pun-fetch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Links planted at the temporary names a write uses (the process id is no secret) are neither written
    /// through nor removed; the file still lands.
    #[test]
    fn store_never_writes_through_a_planted_temporary_name() {
        let d = scratch("store-planted");
        let (sentinel, path) = (d.join("sentinel"), d.join("composer.lock"));
        std::fs::write(&sentinel, "kept").unwrap();
        let pid = std::process::id();
        let planted = [
            d.join(format!("composer.lock.{pid}.tmp")),
            d.join(format!("composer.lock.{pid}-0.tmp")),
        ];
        for link in &planted {
            std::os::unix::fs::symlink(&sentinel, link).unwrap();
        }
        store(&path, b"new").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(&sentinel).unwrap(), "kept");
        assert!(planted.iter().all(|l| l.is_symlink()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A black hole (an attempt that never connects within the race) costs one attempt delay, not a connect
    /// timeout per address; a refused address costs nothing; IPv4 and IPv6 take turns.
    #[test]
    fn the_first_reachable_address_goes_first() {
        // 2001:db8::1 is the black hole, 10.0.0.9 refuses, the rest connect.
        fn connect(addr: SocketAddr, _: Duration) -> bool {
            match addr.ip().to_string().as_str() {
                "2001:db8::1" => {
                    std::thread::sleep(Duration::from_secs(2));
                    false
                }
                "10.0.0.9" => false,
                // Slow: fails after the next attempt has started, which connects later still.
                "2001:db8::3" => {
                    std::thread::sleep(Duration::from_millis(300));
                    false
                }
                "10.0.0.2" => {
                    std::thread::sleep(Duration::from_millis(500));
                    true
                }
                _ => true,
            }
        }
        let v4 = |n: u8| SocketAddr::from(([10, 0, 0, n], 443));
        let v6 = |n: u16| SocketAddr::from(([0x2001, 0xdb8, 0, 0, 0, 0, 0, n], 443));
        let delay = Duration::from_millis(200);
        let give_up = Duration::from_secs(5);
        let mut addrs = [v6(1), v6(2), v4(9), v4(1)];
        let t = std::time::Instant::now();
        prefer_reachable(&mut addrs, delay, give_up, connect);
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        // Tried 2001:db8::1, then 10.0.0.9 (refused at once), then 2001:db8::2.
        assert_eq!(addrs, [v6(2), v6(1), v4(9), v4(1)]);
        let mut addrs = [v4(9), v4(1)];
        prefer_reachable(&mut addrs, delay, give_up, connect);
        assert_eq!(addrs, [v4(1), v4(9)]);
        // Every attempt started and one failed: the race waits on for the last.
        let mut addrs = [v6(3), v4(2)];
        prefer_reachable(&mut addrs, delay, give_up, connect);
        assert_eq!(addrs, [v4(2), v6(3)]);

        // Nothing connects: the order stays, after every attempt failed or the race gave up.
        let mut addrs = [v4(9), v6(1)];
        prefer_reachable(&mut addrs, delay, Duration::from_millis(200), connect);
        assert_eq!(addrs, [v4(9), v6(1)]);
        let mut addrs = [v4(9), v4(9)];
        prefer_reachable(&mut addrs, delay, give_up, connect);
        assert_eq!(addrs, [v4(9), v4(9)]);
        let mut one = [v6(1)];
        prefer_reachable(&mut one, delay, give_up, |_, _| unreachable!());
        assert_eq!(one, [v6(1)]);
    }

    #[test]
    fn dist_urls_match_composer() {
        for (url, want) in [
            (
                "https://github.com/acme/lib/zipball/old",
                "https://api.github.com/repos/acme/lib/zipball/abc123",
            ),
            (
                "https://www.github.com/acme/lib/tarball/v1",
                "https://api.github.com/repos/acme/lib/tarball/abc123",
            ),
            (
                "https://github.com/acme/lib/archive/v1.2.zip",
                "https://api.github.com/repos/acme/lib/zipball/abc123",
            ),
            (
                "https://api.github.com/repos/acme/lib/zipball",
                "https://api.github.com/repos/acme/lib/zipball/abc123",
            ),
            (
                "https://api.github.com/repos/Acme/Lib/zipball/abc",
                "https://api.github.com/repos/Acme/Lib/zipball/abc123",
            ),
            (
                "https://bitbucket.org/acme/lib/get/v1.tar.gz",
                "https://bitbucket.org/acme/lib/get/abc123.tar.gz",
            ),
            (
                "https://gitlab.com/api/v4/projects/acme%2Flib/repository/archive.zip?sha=old",
                "https://gitlab.com/api/v4/projects/acme%2Flib/repository/archive.zip?sha=abc123",
            ),
            (
                "https://repo.example.com/dist/acme-lib-1.0.zip",
                "https://repo.example.com/dist/acme-lib-1.0.zip",
            ),
        ] {
            assert_eq!(dist_url(url, Some("abc123")), want, "{url}");
        }
        assert_eq!(
            dist_url("https://github.com/acme/lib/zipball/old", None),
            "https://github.com/acme/lib/zipball/old"
        );
    }

    fn serve(
        body: &'static [u8],
        requests: usize,
    ) -> (String, std::sync::mpsc::Receiver<Option<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let mut stream = stream.unwrap();
                let mut head = vec![];
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let auth = head.lines().find_map(|l| {
                    l.strip_prefix("authorization: ")
                        .or_else(|| l.strip_prefix("Authorization: "))
                });
                tx.send(auth.map(String::from)).unwrap();
                let response = if head.starts_with("GET /busy") {
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                } else if head.starts_with("GET /missing") {
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                } else {
                    [
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                        body,
                    ]
                    .concat()
                };
                stream.write_all(&response).unwrap();
            }
        });
        (base, rx)
    }

    fn package(url: &str, shasum: &str) -> Map<String, Value> {
        json!({"name": "Acme/Lib", "dist": {"type": "zip", "url": url, "reference": "", "shasum": shasum}}).as_object().unwrap().clone()
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one test walks every case of the behaviour it checks"
    )]
    fn archives_are_checked_cached_and_authorized() {
        const BODY: &[u8] = b"archive bytes";
        let dir = scratch("archive");
        let (base, seen) = serve(BODY, 3);
        let origin = base.trim_start_matches("http://");
        std::fs::write(
            dir.join("auth.json"),
            format!(
                r#"{{"http-basic": {{"{origin}": {{"username": "user", "password": "pass"}}}}}}"#
            ),
        )
        .unwrap();
        let auth = Auth::load(&dir, None, None);
        let url = format!("{base}/a.zip");
        let fetcher = Fetcher::new(Some(dir.join("cache")), auth.clone(), false);

        assert_eq!(
            fetcher.archive(&package(&url, &sha1(BODY))).unwrap(),
            (BODY.to_vec(), false)
        );
        assert_eq!(seen.recv().unwrap().as_deref(), Some("Basic dXNlcjpwYXNz"));
        let cached = dir
            .join("cache/files/acme/lib")
            .join(format!("{}.zip", sha1(url.as_bytes())));
        assert_eq!(std::fs::read(&cached).unwrap(), BODY);
        assert_eq!(
            fetcher.archive(&package(&url, &sha1(BODY))).unwrap(),
            (BODY.to_vec(), true)
        );

        let error = format!("{:#}", fetcher.archive(&package(&url, "0000")).unwrap_err());
        assert!(
            error.contains("has sha1")
                && error.contains("composer.lock expects 0000; it may have been tampered with"),
            "{error}"
        );
        let error = format!(
            "{:#}",
            fetcher
                .archive(&package(&format!("{base}/missing"), ""))
                .unwrap_err()
        );
        assert!(error.contains("HTTP 404"), "{error}");

        let (base, seen) = serve(BODY, 8);
        let uncached = Fetcher::new(None, Auth::default(), false);
        let url = format!("{base}/a.zip");
        assert_eq!(
            uncached.archive(&package(&url, "")).unwrap(),
            (BODY.to_vec(), false)
        );
        let readonly = dir.join("readonly");
        std::fs::create_dir_all(readonly.join("files/acme/lib")).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o555);
        std::fs::set_permissions(readonly.join("files/acme/lib"), mode).unwrap();
        let fetcher = Fetcher::new(Some(readonly.clone()), Auth::default(), false);
        assert_eq!(
            fetcher.archive(&package(&url, "")).unwrap(),
            (BODY.to_vec(), false)
        );
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(readonly.join("files/acme/lib"), mode).unwrap();
        std::fs::write(dir.join("not-a-dir"), "").unwrap();
        let unwritable = Fetcher::new(Some(dir.join("not-a-dir")), Auth::default(), false);
        assert_eq!(
            unwritable.archive(&package(&url, "")).unwrap(),
            (BODY.to_vec(), false)
        );
        let taken = dir.join("taken");
        let slot = taken
            .join("files/acme/lib")
            .join(format!("{}.zip", sha1(url.as_bytes())));
        std::fs::create_dir_all(slot.join("x")).unwrap();
        let fetcher = Fetcher::new(Some(taken), Auth::default(), false);
        assert_eq!(
            fetcher.archive(&package(&url, "")).unwrap(),
            (BODY.to_vec(), false)
        );
        assert_eq!(
            std::fs::read_dir(slot.parent().unwrap()).unwrap().count(),
            1
        );
        let error = format!(
            "{:#}",
            uncached
                .archive(&package(&format!("{base}/busy"), ""))
                .unwrap_err()
        );
        assert!(error.ends_with("/busy: HTTP 503"), "{error}");
        // Four for the 503: Composer 2.11.2 asks a server that answers one four times.
        assert_eq!(seen.iter().take(8).count(), 8);
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = format!("http://{closed}/a.zip");
        let error = format!("{:#}", uncached.archive(&package(&url, "")).unwrap_err());
        assert!(
            error.starts_with(&format!("downloading acme/lib from {url}: ")),
            "{error}"
        );

        let secure = Fetcher::new(None, auth, true);
        let error = format!("{:#}", secure.archive(&package(&url, "")).unwrap_err());
        assert_eq!(
            error,
            format!(
                "Your configuration does not allow connections to {url}. See https://getcomposer.org/doc/06-config.md#secure-http for details."
            )
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `ctype_digit`, then `(int)`: anything but digits leaves Composer's 30 seconds, and 0 turns the check off.
    #[test]
    fn reads_the_stall_timeout_as_composer() {
        for (variable, want) in [
            (None, Some(30)),
            (Some(""), Some(30)),
            (Some("5"), Some(5)),
            (Some("007"), Some(7)),
            (Some("0"), None),
            (Some("-1"), Some(30)),
            (Some("1.5"), Some(30)),
            (Some(" 5"), Some(30)),
            (Some("99999999999999999999"), None),
        ] {
            assert_eq!(stall_seconds(variable), want, "{variable:?}");
        }
    }

    /// Serves each connection on its own thread, and counts the requests for each path. `/silent` never answers,
    /// `/half` stops in the middle of its body, `/late` answers after 1.5 s, and `/slow` sends a byte every 200 ms for
    /// 2.4 s.
    fn slow_server() -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut head = vec![];
                    let mut byte = [0];
                    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                    log.lock().unwrap().push(path.clone());
                    let ms = |n| std::thread::sleep(Duration::from_millis(n));
                    let mut send = |bytes: &[u8]| {
                        let _ = stream.write_all(bytes);
                    };
                    let start =
                        b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\n";
                    match path.split('?').next().unwrap() {
                        "/silent" => ms(60_000),
                        "/half" => {
                            send(start);
                            send(b"half");
                            ms(60_000);
                        }
                        "/slow" => {
                            send(start);
                            for _ in 0..12 {
                                ms(200);
                                send(b"x");
                            }
                        }
                        _ => {
                            ms(if path == "/late" { 1500 } else { 0 });
                            send(start);
                            send(b"twelve bytes");
                        }
                    }
                });
            }
        });
        (base, seen)
    }

    /// A request whose server goes silent, before its answer or within it, fails once each of Composer's four tries
    /// went the stall timeout without a byte, in Composer 2.11.2's words (its own output); a POST has one try. The
    /// others meanwhile go on.
    #[test]
    fn a_silent_server_ends_the_request() {
        let (base, seen) = slow_server();
        let fetcher = Fetcher::stalling_after(Some(1), None, Auth::default(), false);
        let url = |path: &str| format!("{base}{path}");
        let started = std::time::Instant::now();
        let errors: Vec<Error> = std::thread::scope(|scope| {
            let requests = [
                scope.spawn(|| fetcher.metadata(&url("/silent"), None).map(drop)),
                scope.spawn(|| fetcher.metadata(&url("/half?1"), None).map(drop)),
                scope.spawn(|| fetcher.api(&url("/silent?2")).map(drop)),
                scope.spawn(|| fetcher.api(&url("/half?2")).map(drop)),
                scope.spawn(|| fetcher.get(&url("/half?3")).map(drop)),
                scope.spawn(|| {
                    fetcher
                        .post(&url("/silent?3"), "text/plain", b"x")
                        .map(drop)
                }),
            ];
            for _ in 0..3 {
                assert_eq!(fetcher.get(&url("/fast")).unwrap(), b"twelve bytes");
            }
            let quick = started.elapsed();
            assert!(quick < Duration::from_secs(4), "{quick:?}");
            (requests.into_iter())
                .map(|r| r.join().unwrap().unwrap_err())
                .collect()
        });
        let took = started.elapsed();
        assert!(took < Duration::from_secs(20), "{took:?}");
        let words = "Operation too slow. Less than 1 bytes/sec transferred the last 1 seconds (if the server is merely slow to respond, set COMPOSER_HTTP_STALL_TIMEOUT to a higher number of seconds, or 0 to disable this check)";
        for error in &errors[..5] {
            assert_eq!(format!("{error:#}"), words);
        }
        assert_eq!(
            format!("{:#}", errors[5]),
            format!("posting to {base}/silent?***: {words}")
        );
        let seen = seen.lock().unwrap();
        let count = |path: &str| seen.iter().filter(|p| *p == path).count();
        for path in ["/silent", "/half?1", "/silent?2", "/half?2", "/half?3"] {
            assert_eq!(count(path), 4, "{path}");
        }
        assert_eq!(count("/silent?3"), 1);
    }

    /// The limit is on the time without a byte, not on the whole: an answer that takes longer but keeps coming
    /// arrives, and so does a late one when the check is off.
    #[test]
    fn a_slow_server_is_waited_for() {
        let (base, seen) = slow_server();
        let fetcher = |stall| Fetcher::stalling_after(stall, None, Auth::default(), false);
        let slow = format!("{base}/slow");
        assert_eq!(fetcher(Some(2)).get(&slow).unwrap(), b"xxxxxxxxxxxx");
        let late = format!("{base}/late");
        assert_eq!(fetcher(None).get(&late).unwrap(), b"twelve bytes");
        assert_eq!(*seen.lock().unwrap(), ["/slow", "/late"]);
    }

    /// The other limits, which take too long to reach here.
    #[test]
    fn words_a_timeout() {
        let fetcher = Fetcher::stalling_after(None, None, Auth::default(), false);
        let words = |timeout| {
            let error = Error::Http(ureq::Error::Timeout(timeout));
            fetcher.worded(error, POST_TIMEOUT).to_string()
        };
        assert_eq!(
            words(ureq::Timeout::Connect),
            "Connection timed out after 10 seconds"
        );
        assert_eq!(
            words(ureq::Timeout::PerCall),
            "Operation timed out after 10 seconds"
        );
    }

    /// A host whose lookup hangs holds up no other host, and a request that waited its whole time for that lookup
    /// fails rather than starting it again.
    #[test]
    fn a_hanging_lookup_holds_up_its_own_host() {
        use ureq::unversioned::resolver::Resolver;
        let resolver = OnceResolver::default();
        let resolve = |url: &str, limit: u64| {
            let timeout = ureq::unversioned::transport::NextTimeout {
                after: Duration::from_millis(limit).into(),
                reason: ureq::Timeout::Resolve,
                ..Default::default()
            };
            let config = ureq::Agent::config_builder().build();
            resolver.resolve(&url.parse().unwrap(), &config, timeout)
        };
        // The slot of 127.0.0.1:1, held as a lookup holds it.
        resolve("http://127.0.0.1:1/", 10_000).unwrap();
        let slot = resolver
            .resolved
            .lock()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .clone();
        let mut held = slot.lock().unwrap();
        *held = None;
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| resolve("http://127.0.0.1:1/", 50));
            assert!(resolve("http://127.0.0.1:2/", 10_000).is_ok());
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
            let failed = waiting.join().unwrap().unwrap_err();
            assert!(matches!(
                failed,
                ureq::Error::Timeout(ureq::Timeout::Resolve)
            ));
        });
        assert!(resolve("http://127.0.0.1:1/", 10_000).is_ok());
    }

    #[test]
    fn redacts_urls_as_composer_hides_secrets() {
        for (url, want) in [
            (
                "https://a.test/p.zip?X-Amz-Signature=s3cr3t&x=1",
                "https://a.test/p.zip?***",
            ),
            ("https://u:s3cr3t@a.test/p.zip", "https://***@a.test/p.zip"),
            (
                "https://a.test:8443/p.zip#frag",
                "https://a.test:8443/p.zip?***",
            ),
            ("https://a.test?t=s3cr3t", "https://a.test?***"),
            ("https://a.test/p.zip", "https://a.test/p.zip"),
            ("../local", "../local"),
        ] {
            assert_eq!(redact(url), want, "{url}");
        }
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let url = format!("http://u:s3cr3t@{closed}/a.zip?sig=s3cr3t");
        let fetcher = Fetcher::new(None, Auth::default(), false);
        let error = format!("{:#}", fetcher.archive(&package(&url, "")).unwrap_err());
        assert!(
            !error.contains("s3cr3t") && error.contains(&format!("***@{closed}/a.zip?***")),
            "{error}"
        );
        let error = format!(
            "{:#}",
            Fetcher::new(None, Auth::default(), true)
                .archive(&package(&url, ""))
                .unwrap_err()
        );
        assert!(!error.contains("s3cr3t"), "{error}");
    }

    #[test]
    fn credentials_by_host() {
        let dir = scratch("auth");
        std::fs::write(
            dir.join("auth.json"),
            r#"{"github-oauth": {"github.com": "gh", "github.acme.test": "ghe"}, "gitlab-token": {"gitlab.com": "gl", "git.acme.test": {"username": "u", "token": "t"}, "ci.test": {"username": "gitlab-ci-token", "token": "job"}, "lab.test:8443": "port", "job.test": {"username": "job2", "token": "gitlab-ci-token"}}, "gitlab-oauth": {"oauth.test": {"token": "oa"}}, "bearer": {"repo.acme.test": "br"}}"#,
        )
        .unwrap();
        let home = scratch("auth-home");
        std::fs::write(
            home.join("auth.json"),
            r#"{"bearer": {"repo.acme.test": "home", "other.test": "o", "port.test:8443": "p"}}"#,
        )
        .unwrap();
        let env = r#"{"http-basic": {"basic.test": {"username": "ab", "password": "c"}, "skip.test": "x"}, "github-oauth": {"skip.test": 1}, "gitlab-token": {"skip.test": 1}, "bearer": {"skip.test": 1}}"#;
        let auth = Auth::load(&dir, Some(&home), Some(env.into()));
        let header = |url: &str| {
            auth.header(url)
                .map(|(name, value)| format!("{name}: {value}"))
        };
        for (url, want) in [
            (
                "https://basic.test/x",
                Some("Authorization: Basic YWI6Yw=="),
            ),
            ("https://skip.test/x", None),
            (
                "https://api.github.com/repos/a/b/zipball/c",
                Some("Authorization: token gh"),
            ),
            // Composer sends a github.com token to the API alone, and names each kind of GitLab token.
            ("https://github.com/a/b", None),
            ("https://uploads.github.com/a/b", None),
            ("https://codeload.github.com/a/b", None),
            (
                "https://github.acme.test/x",
                Some("Authorization: Basic Z2hlOngtb2F1dGgtYmFzaWM="),
            ),
            ("https://gitlab.com/api/v4/x", Some("PRIVATE-TOKEN: gl")),
            ("https://git.acme.test/x", Some("Authorization: Basic dTp0")),
            ("https://oauth.test/x", Some("Authorization: Bearer oa")),
            ("https://ci.test/api/v4/projects/1", Some("JOB-TOKEN: job")),
            (
                "https://job.test/api/v4/projects/1",
                Some("JOB-TOKEN: job2"),
            ),
            (
                "https://ci.test/api/v4/group/1/-/packages/composer/packages.json",
                Some("Authorization: Basic Z2l0bGFiLWNpLXRva2VuOmpvYg=="),
            ),
            ("https://lab.test/x", Some("PRIVATE-TOKEN: port")),
            ("https://lab.test:8443/x", Some("PRIVATE-TOKEN: port")),
            (
                "https://me@repo.acme.test/p.zip",
                Some("Authorization: Bearer br"),
            ),
            ("https://repo.acme.test:8443/p.zip", None),
            (
                "https://port.test:8443/p.zip",
                Some("Authorization: Bearer p"),
            ),
            ("https://port.test/p.zip", None),
            ("https://other.test/x", Some("Authorization: Bearer o")),
            ("https://packagist.org/x", None),
        ] {
            assert_eq!(header(url).as_deref(), want, "{url}");
        }
        assert_eq!(
            Auth::load(&dir, None, Some("not json".into())).header("https://other.test/x"),
            None
        );
        // An auth file sets credentials only, and no credential shows when one is printed.
        let env = std::rc::Rc::new(|_: &str| None) as crate::composer_config::Env;
        let mut config = Config::of_project(
            &dir,
            None,
            None,
            None,
            Some(r#"{"secure-http": false}"#.into()),
            env,
        );
        assert!(config.flag("secure-http").unwrap());
        assert!(
            !format!("{auth:?}").contains("gl\"") && format!("{auth:?}").contains("gitlab.com")
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&home).unwrap();
    }

    fn zip_archive() -> Vec<u8> {
        use zip::write::SimpleFileOptions;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let file = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        w.add_directory("acme-lib-1a2b/", file).unwrap();
        w.start_file("acme-lib-1a2b/src/A.php", file).unwrap();
        w.write_all(b"<?php class A {}\n").unwrap();
        w.start_file("acme-lib-1a2b/bin/run", file.unix_permissions(0o755))
            .unwrap();
        w.write_all(b"#!/bin/sh\n").unwrap();
        w.add_symlink("acme-lib-1a2b/link.php", "src/A.php", file)
            .unwrap();
        w.add_symlink("acme-lib-1a2b/escape", "../../outside", file)
            .unwrap();
        w.start_file("../evil.php", file).unwrap();
        w.write_all(b"evil").unwrap();
        w.add_directory("__MACOSX/", file).unwrap();
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn unpack_unwraps_and_stays_inside() {
        let dir = scratch("unpack");
        let target = dir.join("vendor/acme/lib");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("stale.php"), "old").unwrap();
        unpack("zip", &zip_archive(), &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("src/A.php")).unwrap(),
            "<?php class A {}\n"
        );
        assert!(!target.join("stale.php").exists());
        assert_eq!(
            std::fs::metadata(target.join("bin/run"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert_eq!(
            std::fs::read_link(target.join("link.php")).unwrap(),
            Path::new("src/A.php")
        );
        assert!(std::fs::symlink_metadata(target.join("escape")).is_err());
        assert!(
            !dir.join("vendor/acme/evil.php").exists() && !dir.join("vendor/evil.php").exists()
        );
        assert_eq!(
            std::fs::read_dir(dir.join("vendor/acme")).unwrap().count(),
            1,
            "no temporary directory is left"
        );

        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            vec![],
            flate2::Compression::fast(),
        ));
        let mut h = tar::Header::new_gnu();
        h.set_size(5);
        h.set_mode(0o644);
        h.set_cksum();
        tar.append_data(&mut h, "pkg-v1/README", &b"hello"[..])
            .unwrap();
        let tgz = tar.into_inner().unwrap().finish().unwrap();
        unpack("tar", &tgz, &target).unwrap();
        assert_eq!(
            std::fs::read_to_string(target.join("README")).unwrap(),
            "hello"
        );
        assert!(!target.join("src").exists());
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let file = zip::write::SimpleFileOptions::default();
        w.start_file("a", file).unwrap();
        w.start_file("a/b", file).unwrap();
        let clash = w.finish().unwrap().into_inner();
        assert!(unpack("zip", &clash, &dir.join("vendor/acme/clash")).is_err());

        let mut tar = tar::Builder::new(vec![]);
        for name in ["README", "LICENSE"] {
            let mut h = tar::Header::new_gnu();
            h.set_size(5);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, &b"hello"[..]).unwrap();
        }
        unpack("tar", &tar.into_inner().unwrap(), &target).unwrap();
        assert!(target.join("README").exists() && target.join("LICENSE").exists());
        for kind in ["rar", "xz"] {
            let error = unpack(kind, b"", &target).unwrap_err().to_string();
            assert_eq!(error, format!("dist type `{kind}` is not supported yet"));
        }

        let package_dir = dir.join("packages/x");
        std::fs::create_dir_all(&package_dir).unwrap();
        let link = dir.join("vendor/acme/x");
        link_path("packages/x", &dir, &link, false).unwrap();
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            Path::new("../../packages/x/")
        );
        link_path(&package_dir.to_string_lossy(), Path::new("/"), &link, false).unwrap();
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            Path::new("../../packages/x/")
        );
        let error = link_path("packages/gone", &dir, &link, false)
            .unwrap_err()
            .to_string();
        assert_eq!(error, "path repository packages/gone does not exist");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_repository_without_symlinks_is_copied() {
        let dir = scratch("mirror");
        let package_dir = dir.join("packages/x");
        let link = dir.join("vendor/acme/x");
        std::fs::create_dir_all(&package_dir).unwrap();
        link_path("packages/x", &dir, &link, false).unwrap();
        // `symlink: false` copies the package, without its .git or a link out of it, and replaces the old link.
        std::fs::create_dir_all(package_dir.join(".git")).unwrap();
        std::fs::create_dir_all(package_dir.join("src")).unwrap();
        std::fs::write(package_dir.join("src/A.php"), "a").unwrap();
        std::os::unix::fs::symlink("src/A.php", package_dir.join("in")).unwrap();
        std::os::unix::fs::symlink("../../vendor", package_dir.join("out")).unwrap();
        link_path("packages/x", &dir, &link, true).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_dir());
        std::fs::write(package_dir.join("src/A.php"), "changed").unwrap();
        assert_eq!(
            std::fs::read_to_string(link.join("src/A.php")).unwrap(),
            "a"
        );
        assert_eq!(
            std::fs::read_link(link.join("in")).unwrap(),
            Path::new("src/A.php")
        );
        assert!(
            !link.join(".git").exists() && std::fs::symlink_metadata(link.join("out")).is_err()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every link left in the package resolves inside it as installed: a root-level `..`, a link that only escapes
    /// once the wrapper is stripped, and a chain whose parts each look inside are dropped; links within stay.
    #[test]
    fn links_stay_inside_the_installed_package() {
        let dir = scratch("links");
        let target = dir.join("vendor/acme/lib");
        let zip = |links: &[(&str, &str)]| {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            let file = zip::write::SimpleFileOptions::default();
            w.start_file("w/src/A.php", file).unwrap();
            w.write_all(b"a").unwrap();
            w.add_directory("w/d/e/", file).unwrap();
            for (name, to) in links {
                w.add_symlink(*name, *to, file).unwrap();
            }
            w.finish().unwrap().into_inner()
        };
        let bytes = zip(&[
            ("w/up", "../secret"),
            ("w/ok", "src/A.php"),
            ("w/d/e/ok", "../../src"),
            ("w/d/hop", "e/.."),
            ("w/d/chain", "hop/../../.."),
            ("w/d/abs", "/etc/passwd"),
        ]);
        unpack("zip", &bytes, &target).unwrap();
        let link = |n: &str| std::fs::symlink_metadata(target.join(n)).is_ok();
        assert!(link("ok") && link("d/e/ok") && link("d/hop"));
        assert!(!link("up") && !link("d/chain") && !link("d/abs"));
        assert_eq!(
            std::fs::read_to_string(target.join("d/e/ok/A.php")).unwrap(),
            "a"
        );

        // Without a wrapper, a root-level `..` leaves the package.
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let file = zip::write::SimpleFileOptions::default();
        w.start_file("README", file).unwrap();
        w.add_symlink("up", "../lib2", file).unwrap();
        unpack("zip", &w.finish().unwrap().into_inner(), &target).unwrap();
        assert!(target.join("README").exists() && !link("up"));

        // A sole symlink is not a wrapper: the package root stays a directory.
        std::fs::create_dir_all(dir.join("host")).unwrap();
        std::fs::write(dir.join("host/private"), "p").unwrap();
        let mut tar = tar::Builder::new(vec![]);
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        tar.append_link(&mut h, "root", dir.join("host")).unwrap();
        unpack("tar", &tar.into_inner().unwrap(), &target).unwrap();
        assert!(std::fs::symlink_metadata(&target).unwrap().is_dir());
        assert!(!link("root") && !target.join("private").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A dist type `unpack` can't extract never reaches the cache, whose file name it would form.
    #[test]
    fn an_unsupported_dist_type_is_refused_before_the_cache() {
        let dir = scratch("kind");
        let fetcher = Fetcher::new(Some(dir.join("cache")), Auth::default(), true);
        let package = json!({"name": "a/b", "dist": {"type": "zip/../../../evil", "url": "https://a.test/x"}});
        let error = fetcher.archive(package.as_object().unwrap()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "dist type `zip/../../../evil` is not supported yet"
        );
        assert!(!dir.join("cache").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

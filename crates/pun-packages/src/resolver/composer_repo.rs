use super::filters::{Advisory, ListEntry};
use super::package::{Origin, Package, load_with, stability_value};
use super::pool::{Found, Loaded, Repository, Stabilities};
use crate::constraint::Constraint;
use crate::error::{Context, Error, Result, bail};
use crate::fetch::{Fetched, Fetcher, redact};
use crate::kept::{Reader, Writer};
use crate::version::{branch_alias, is_platform, name_matches, normalize, stability_of};
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const PACKAGIST: &str = "https://repo.packagist.org";

pub struct ComposerRepository<'a> {
    fetcher: &'a Fetcher,
    url: String,
    cache: Option<PathBuf>,
    metadata_url: String,
    notify: Option<String>,
    /// Whether the root advertises policy data in its per-package files (`filter.metadata` and
    /// `security-advisories.metadata`): Composer then reads those files for every package in the pool, not only the
    /// ones this repository supplied.
    filter_metadata: bool,
    advisory_metadata: bool,
    /// What the root says about audits: `security-advisories.api-url`, the `filter` lists, and the names
    /// `available-packages` and `available-package-patterns` limit the repository to.
    audit: AuditInfo,
    files: HashMap<String, Option<File>>,
    /// The files `prefetch` named, asked for with the next wave `load` sends.
    wanted_ahead: Vec<String>,
    /// Answers to requests sent ahead, not yet applied: the cache is written or touched only when `load` (or a
    /// policy check) reads the file, as Composer does.
    ahead: HashMap<String, Answer>,
}

/// A metadata request's answer before it touches the cache: the cached text it was sent with, what Pun's own cache
/// had worked out from that text, and the response.
struct Answer {
    cached: Option<Vec<u8>>,
    known: Option<Parsed>,
    response: Result<Fetched>,
}

/// A metadata file as `load` reads it: its text, and what `load` needs from it, worked out once.
struct File {
    text: Vec<u8>,
    parsed: Parsed,
}

impl File {
    /// The fields of `version`, each name with its value's JSON text, in the version's order.
    fn fields(&self, version: &Ver) -> Result<Vec<(&str, &str)>> {
        (version.fields.iter())
            .map(|&(key, start, end)| {
                let value = (self.text.get(start as usize..end as usize))
                    .and_then(|v| std::str::from_utf8(v).ok())
                    .context("a field outside the metadata")?;
                let key = self
                    .parsed
                    .keys
                    .get(key as usize)
                    .context("an unknown field")?;
                Ok((key.as_str(), value))
            })
            .collect()
    }
}

/// What `load` and the policy checks read from a metadata file, worked out in one pass: each version of each name in
/// `packages`, expanded from the minified format, with the versions `load` compares and the places of its fields
/// in the text, so a version the constraint turns down is never parsed. Pun keeps it beside Composer's cache, in
/// its own (`Parsed::load`), for a file that comes back unchanged.
#[derive(Debug, Default, PartialEq)]
struct Parsed {
    /// `last_modified` of the text.
    #[expect(clippy::option_option, reason = "last_modified's answer")]
    stamp: Option<Option<String>>,
    /// The versions under each name; `None` when the file has no `packages` object.
    packages: Option<HashMap<String, Vec<Ver>>>,
    keys: Vec<String>,
    advisories: Option<Value>,
    filter: Option<Value>,
}

/// A version in a metadata file: what `load` reads before it knows whether it takes it, and where its fields are.
#[derive(Debug, PartialEq)]
struct Ver {
    pretty: String,
    /// The normalized version, or the error normalizing it gives.
    normalized: std::result::Result<String, String>,
    /// A branch's alias (`branch_alias`); `Ok(None)` for a version that is not a branch.
    alias: std::result::Result<Option<String>, String>,
    /// Each field: its name in `Parsed::keys`, and where its value starts and ends in the text.
    fields: Vec<(u32, u32, u32)>,
}

impl Parsed {
    fn of(text: &[u8]) -> serde_json::Result<Parsed> {
        #[derive(Deserialize)]
        struct Top<'a> {
            #[serde(borrow)]
            packages: Option<&'a RawValue>,
            minified: Option<String>,
            #[serde(rename = "security-advisories")]
            advisories: Option<Value>,
            filter: Option<Value>,
        }
        let top: Top = serde_json::from_slice(text)?;
        let mut parsed = Parsed {
            stamp: last_modified(text),
            advisories: top.advisories,
            filter: top.filter,
            ..Parsed::default()
        };
        let Some(packages) = top.packages else {
            return Ok(parsed);
        };
        let Ok(all) = serde_json::from_str::<HashMap<String, &RawValue>>(packages.get()) else {
            return Ok(parsed);
        };
        let minified = top.minified.as_deref() == Some("composer/2.0");
        let base = text.as_ptr() as usize;
        let mut ids: HashMap<String, u32> = HashMap::new();
        let mut names = HashMap::new();
        for name in all.keys() {
            let mut versions = vec![];
            let _ = raw_versions(packages, name, minified, |raw| {
                let mut fields = vec![];
                for (key, value) in &raw.0 {
                    let id = if let Some(&id) = ids.get(key.as_ref()) {
                        id
                    } else {
                        let id = u32::try_from(parsed.keys.len()).map_err(Error::msg)?;
                        ids.insert(key.to_string(), id);
                        parsed.keys.push(key.to_string());
                        id
                    };
                    let start = value.get().as_ptr() as usize - base;
                    let at = |n: usize| u32::try_from(n).map_err(Error::msg);
                    fields.push((id, at(start)?, at(start + value.get().len())?));
                }
                let pretty = raw_str(raw, "version").unwrap_or_default();
                let normalized = match raw_str(raw, "version_normalized") {
                    Some(v) if v != "9999999-dev" => Ok(v),
                    _ => normalize(&pretty).map_err(|e| format!("{e:#}")),
                };
                let alias = if pretty.starts_with("dev-") || pretty.ends_with("-dev") {
                    (materialize(&raw.pairs(), &["version", "extra"]))
                        .map(|m| branch_alias(&m).map(|a| a.0))
                        .map_err(|e| format!("{e:#}"))
                } else {
                    Ok(None)
                };
                versions.push(Ver {
                    pretty,
                    normalized,
                    alias,
                    fields,
                });
                Ok(())
            });
            names.insert(name.clone(), versions);
        }
        parsed.packages = Some(names);
        Ok(parsed)
    }

    /// What `save` kept for the file at `path` in Pun's cache `dir`, when it was worked out from `text` by this build.
    fn load(dir: &Path, path: &Path, text: &[u8]) -> Option<Parsed> {
        let kept = std::fs::read(Parsed::file(dir, path)).ok()?;
        let rest = kept.strip_prefix(Parsed::header(text).as_bytes())?;
        let parsed = Parsed::decode(&mut Reader(rest))?;
        // A field outside the text, or a name not in the list, is a file this build did not write.
        let fits = (parsed.packages.iter().flat_map(HashMap::values).flatten())
            .flat_map(|v| &v.fields)
            .all(|&(key, start, end)| {
                (key as usize) < parsed.keys.len() && start <= end && end as usize <= text.len()
            });
        fits.then_some(parsed)
    }

    /// Keeps what was worked out from `text`, the file at `path`, in Pun's cache `dir`. Best effort: a failed write
    /// only costs the parse next time.
    fn save(&self, dir: &Path, path: &Path, text: &[u8]) {
        let mut out = Writer(Parsed::header(text).into_bytes());
        if self.encode(&mut out).is_some() {
            let _ = crate::fetch::store(&Parsed::file(dir, path), &out.0);
        }
    }

    fn file(dir: &Path, path: &Path) -> PathBuf {
        dir.join(format!(
            "{}.bin",
            crate::php::sha1(path.as_os_str().as_encoded_bytes())
        ))
    }

    /// What a kept file must start with: the build that wrote it and the text it was worked out from.
    fn header(text: &[u8]) -> String {
        static BUILD: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            let exe = std::env::current_exe().unwrap_or_default();
            format!(
                "pun-metadata 1 {} {}",
                env!("CARGO_PKG_VERSION"),
                crate::fingerprint::stamp(&exe, true)
            )
        });
        format!("{}\n{}\n", *BUILD, crate::php::sha1(text))
    }

    fn encode(&self, out: &mut Writer) -> Option<()> {
        match &self.stamp {
            None => out.byte(0),
            Some(None) => out.byte(1),
            Some(Some(m)) => {
                out.byte(2);
                out.str(m)?;
            }
        }
        for value in [&self.advisories, &self.filter] {
            out.opt(value.as_ref().map(Value::to_string).as_deref())?;
        }
        out.count(self.keys.len())?;
        for key in &self.keys {
            out.str(key)?;
        }
        let Some(packages) = &self.packages else {
            out.byte(0);
            return Some(());
        };
        out.byte(1);
        out.count(packages.len())?;
        for (name, versions) in packages {
            out.str(name)?;
            out.count(versions.len())?;
            for v in versions {
                out.str(&v.pretty)?;
                out.result(v.normalized.as_deref().map_err(String::as_str))?;
                match &v.alias {
                    Ok(alias) => {
                        out.byte(0);
                        out.opt(alias.as_deref())?;
                    }
                    Err(e) => {
                        out.byte(1);
                        out.str(e)?;
                    }
                }
                out.count(v.fields.len())?;
                for &(key, start, end) in &v.fields {
                    for n in [key, start, end] {
                        out.0.extend_from_slice(&n.to_le_bytes());
                    }
                }
            }
        }
        Some(())
    }

    fn decode(r: &mut Reader<'_>) -> Option<Parsed> {
        let stamp = match r.byte()? {
            0 => None,
            1 => Some(None),
            2 => Some(Some(r.str()?)),
            _ => return None,
        };
        let mut json = || -> Option<Option<Value>> {
            Some(match r.opt()? {
                Some(text) => Some(serde_json::from_str(&text).ok()?),
                None => None,
            })
        };
        let (advisories, filter) = (json()?, json()?);
        let keys = (0..r.u32()?).map(|_| r.str()).collect::<Option<Vec<_>>>()?;
        let packages = match r.byte()? {
            0 => None,
            1 => {
                let mut packages = HashMap::new();
                for _ in 0..r.u32()? {
                    let name = r.str()?;
                    let mut versions = vec![];
                    for _ in 0..r.u32()? {
                        let pretty = r.str()?;
                        let normalized = r.result()?;
                        let alias = match r.byte()? {
                            0 => Ok(r.opt()?),
                            1 => Err(r.str()?),
                            _ => return None,
                        };
                        let fields = (0..r.u32()?)
                            .map(|_| Some((r.u32()?, r.u32()?, r.u32()?)))
                            .collect::<Option<Vec<_>>>()?;
                        versions.push(Ver {
                            pretty,
                            normalized,
                            alias,
                            fields,
                        });
                    }
                    packages.insert(name, versions);
                }
                Some(packages)
            }
            _ => return None,
        };
        r.0.is_empty().then_some(Parsed {
            stamp,
            packages,
            keys,
            advisories,
            filter,
        })
    }
}

#[expect(
    clippy::option_option,
    reason = "None: the cached file is not JSON; Some(None): it has no stamp"
)]
fn last_modified(text: &[u8]) -> Option<Option<String>> {
    #[derive(Deserialize)]
    struct Stamp {
        #[serde(rename = "last-modified")]
        modified: Option<Value>,
    }
    let stamp: Stamp = serde_json::from_slice(text).ok()?;
    Some(stamp.modified.and_then(|m| m.as_str().map(String::from)))
}

fn object(text: &[u8], url: &str) -> Result<Map<String, Value>> {
    match serde_json::from_slice(text)
        .with_context(|| format!("{} is not valid JSON", redact(url)))?
    {
        Value::Object(m) => Ok(m),
        _ => bail!("{} does not hold a JSON object", redact(url)),
    }
}

/// A downloaded metadata file as the cache keeps it: the object with its `last-modified` stamp, for the next
/// request's If-Modified-Since. The stamp is appended to the text, so the document is not built and written again;
/// a body that is not a plain object, or already has the key, goes through the document.
fn stamped(body: Vec<u8>, modified: Option<String>, url: &str) -> Result<Vec<u8>> {
    #[derive(Deserialize)]
    struct Top {
        #[serde(rename = "last-modified")]
        stamp: Option<serde::de::IgnoredAny>,
    }
    let text = body.trim_ascii();
    let plain = text.first() == Some(&b'{')
        && serde_json::from_slice::<Top>(text).is_ok_and(|t| t.stamp.is_none());
    if !plain {
        let mut data = object(&body, url)?;
        if let Some(m) = modified {
            data.insert("last-modified".into(), m.into());
        }
        return Ok(Value::Object(data).to_string().into_bytes());
    }
    let Some(m) = modified else { return Ok(body) };
    let inner = text[1..text.len() - 1].trim_ascii();
    let mut out = Vec::with_capacity(text.len() + m.len() + 20);
    out.extend_from_slice(&text[..text.len() - 1]);
    if !inner.is_empty() {
        out.push(b',');
    }
    out.extend_from_slice(b"\"last-modified\":");
    out.extend_from_slice(serde_json::to_string(&m)?.as_bytes());
    out.push(b'}');
    Ok(out)
}

fn cache_name(url: &str) -> String {
    url.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn canonical(base: &str, url: &str) -> String {
    if !url.starts_with('/') {
        return url.to_string();
    }
    if url.starts_with("//") {
        let scheme = base.split("://").next().unwrap_or("https");
        return format!("{scheme}:{url}");
    }
    let host_end = base
        .find("://")
        .and_then(|i| base[i + 3..].find('/').map(|j| i + 3 + j))
        .unwrap_or(base.len());
    format!("{}{url}", &base[..host_end])
}

impl<'a> ComposerRepository<'a> {
    pub fn open(fetcher: &'a Fetcher, url: &str) -> ComposerRepository<'a> {
        let url = url.trim_end_matches('/').to_string();
        let cache = (fetcher.cache_dir()).map(|c| c.join("repo").join(cache_name(&url)));
        ComposerRepository {
            fetcher,
            url,
            cache,
            metadata_url: String::new(),
            notify: None,
            filter_metadata: false,
            advisory_metadata: false,
            audit: AuditInfo::default(),
            files: HashMap::new(),
            wanted_ahead: vec![],
            ahead: HashMap::new(),
        }
    }

    /// The jobs that read `files` now: each answered ahead already, or sent with this wave.
    fn jobs(&mut self, files: &[&String], read: bool) -> Vec<Job> {
        (files.iter())
            .map(|file| {
                let url = self.metadata_url.replace("%package%", file);
                let key = format!("provider-{}.json", file.replace('/', "~"));
                Job {
                    file: (*file).clone(),
                    url,
                    path: self.cache_path(&key),
                    answer: self.ahead.remove(*file),
                    read,
                }
            })
            .collect()
    }

    /// Runs `jobs` with the files `prefetch` named that are not read or held yet, keeping the answers of those.
    fn run(&mut self, mut jobs: Vec<Job>) -> Result<()> {
        let ahead: Vec<String> = std::mem::take(&mut self.wanted_ahead);
        let ahead: Vec<&String> = (ahead.iter())
            .filter(|f| {
                !self.files.contains_key(*f)
                    && !self.ahead.contains_key(*f)
                    && !jobs.iter().any(|j| j.file == **f)
            })
            .collect();
        jobs.extend(self.jobs(&ahead, false));
        for (file, done) in fetch_all(self.fetcher, jobs) {
            match done {
                Done::Read(data) => {
                    self.files.insert(file, data?);
                }
                Done::Held(answer) => {
                    self.ahead.insert(file, answer);
                }
            }
        }
        Ok(())
    }

    fn root(&mut self) -> Result<()> {
        if !self.metadata_url.is_empty() {
            return Ok(());
        }
        let url = self.url.clone();
        let root = self
            .cached_or_fetch(&format!("{url}/packages.json"), "packages.json", 600)?
            .with_context(|| format!("{} has no packages.json", redact(&url)))?;
        let Some(metadata) = root.get("metadata-url").and_then(Value::as_str) else {
            bail!(
                "{} is a Composer repository without a metadata-url (the v1 format), which Pun does not read",
                redact(&url)
            );
        };
        self.metadata_url = canonical(&url, metadata);
        self.notify = (root.get("notify-batch").or_else(|| root.get("notify")))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|n| canonical(&url, n));
        let flag =
            |key: &str| root.get(key).and_then(|f| f.get("metadata")) == Some(&Value::Bool(true));
        self.filter_metadata = flag("filter");
        self.advisory_metadata = flag("security-advisories");
        self.audit = AuditInfo::of(&root, &url)?;
        Ok(())
    }

    /// Fetches the per-package files of `names` not read yet, as Composer's `getFilter` and
    /// `getSecurityAdvisories` do for the packages in the pool: a package locked by a partial update, or supplied by
    /// another repository, is still checked against this repository's lists.
    fn fetch_missing(&mut self, names: &[String]) -> Result<()> {
        let missing: Vec<&String> = (names.iter())
            .filter(|n| !is_platform(n) && *n != "__root__" && !self.files.contains_key(*n))
            .collect();
        let jobs = self.jobs(&missing, true);
        self.run(jobs)
    }

    /// Reads the root and the files of `names` when the root says its files carry `which` policy data.
    fn policy_files(&mut self, names: &[String], which: fn(&Self) -> bool) -> Result<()> {
        if names.is_empty() {
            return Ok(());
        }
        self.root()?;
        if which(self) {
            self.fetch_missing(names)?;
        }
        Ok(())
    }

    fn cache_path(&self, key: &str) -> Option<PathBuf> {
        let key: String = (key.chars())
            .map(|c| {
                if c.is_ascii_lowercase() || c.is_ascii_digit() || ".$~_".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        self.cache.as_ref().map(|c| c.join(key))
    }

    fn read_cache(&self, key: &str) -> Option<(Vec<u8>, SystemTime)> {
        let path = self.cache_path(key)?;
        let text = std::fs::read(&path).ok()?;
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
        Some((text, modified))
    }

    fn cached_or_fetch(
        &self,
        url: &str,
        key: &str,
        max_age: u64,
    ) -> Result<Option<Map<String, Value>>> {
        let cached = self.read_cache(key);
        if let Some((text, at)) = &cached
            && at.elapsed().unwrap_or(Duration::MAX) < Duration::from_secs(max_age)
            && let Ok(data) = object(text, url)
        {
            return Ok(Some(data));
        }
        let text = fetch_file(self.fetcher, url, self.cache_path(key), cached.map(|c| c.0))?;
        text.map(|t| object(&t, url)).transpose()
    }
}

fn fetch_file(
    fetcher: &Fetcher,
    url: &str,
    cache: Option<PathBuf>,
    cached: Option<Vec<u8>>,
) -> Result<Option<Vec<u8>>> {
    Ok(apply(url, cache, ask(fetcher, url, cached, None))?.map(|got| got.0))
}

/// Sends the request for a metadata file, conditional on the cached copy's stamp, without touching the cache.
/// `known` is what Pun's cache had worked out from the cached copy, stamp included.
fn ask(fetcher: &Fetcher, url: &str, cached: Option<Vec<u8>>, known: Option<Parsed>) -> Answer {
    let stamp = match &known {
        Some(parsed) => parsed.stamp.clone(),
        None => cached.as_deref().and_then(last_modified),
    };
    let (cached, since) = match (cached, stamp) {
        (Some(text), Some(since)) => (Some(text), since),
        _ => (None, None),
    };
    Answer {
        response: fetcher.metadata(url, since.as_deref()),
        known: known.filter(|_| cached.is_some()),
        cached,
    }
}

/// The file an answer gives, refreshing the cache with it as Composer does when it reads the file. When that is the
/// cached copy, what Pun's cache had worked out from it comes along.
fn apply(
    url: &str,
    cache: Option<PathBuf>,
    answer: Answer,
) -> Result<Option<(Vec<u8>, Option<Parsed>)>> {
    let Answer {
        cached,
        known,
        response,
    } = answer;
    let cached = cached.map(|text| (text, known));
    let response = match response {
        Ok(r) => r,
        Err(_) if cached.is_some() => return Ok(cached),
        Err(e) => return Err(e).with_context(|| format!("fetching {}", redact(url))),
    };
    match response {
        Fetched::NotModified => {
            let touch = |path: &PathBuf| {
                std::fs::File::options()
                    .append(true)
                    .open(path)
                    .and_then(|f| f.set_modified(SystemTime::now()))
            };
            let _ = cache.as_ref().map(touch);
            Ok(cached)
        }
        Fetched::NotFound => Ok(None),
        Fetched::Body(body, modified) => {
            let text = stamped(body, modified, url)?;
            if let Some(path) = cache {
                // The cache is best effort, as Composer's: a failed write only costs a download next time.
                let _ = crate::fetch::store(&path, &text);
            }
            Ok(Some((text, None)))
        }
    }
}

const PARALLEL: usize = 48;

/// A metadata file to read (`read`) or only to ask for ahead, with the answer already given ahead, if any.
struct Job {
    file: String,
    url: String,
    path: Option<PathBuf>,
    answer: Option<Answer>,
    read: bool,
}

enum Done {
    Read(Result<Option<File>>),
    Held(Answer),
}

fn fetch_all(fetcher: &Fetcher, jobs: Vec<Job>) -> Vec<(String, Done)> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let jobs: Vec<std::sync::Mutex<Option<_>>> = jobs
        .into_iter()
        .map(|j| std::sync::Mutex::new(Some(j)))
        .collect();
    let results: Vec<std::sync::Mutex<Option<_>>> = (0..jobs.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..jobs.len().min(PARALLEL) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(job) = jobs.get(i) else { break };
                    let Job {
                        file,
                        url,
                        path,
                        answer,
                        read,
                    } = job
                        .lock()
                        .expect("a job")
                        .take()
                        .expect("each job runs once");
                    let kept = fetcher.parsed_cache().zip(path.clone());
                    let answer = answer.unwrap_or_else(|| {
                        let cached = path.as_ref().and_then(|p| std::fs::read(p).ok());
                        let known = (kept.as_ref().zip(cached.as_deref()))
                            .and_then(|((dir, path), text)| Parsed::load(dir, path, text));
                        ask(fetcher, &url, cached, known)
                    });
                    let done = if read {
                        let file = |(text, known): (Vec<u8>, Option<Parsed>)| -> Result<File> {
                            let parsed = if let Some(parsed) = known {
                                parsed
                            } else {
                                let parsed = Parsed::of(&text).with_context(|| {
                                    format!("{} is not valid metadata", redact(&url))
                                })?;
                                if let Some((dir, path)) = &kept {
                                    parsed.save(dir, path, &text);
                                }
                                parsed
                            };
                            Ok(File { text, parsed })
                        };
                        Done::Read(
                            apply(&url, path, answer).and_then(|got| got.map(file).transpose()),
                        )
                    } else {
                        Done::Held(answer)
                    };
                    *results[i].lock().expect("a result") = Some((file, done));
                }
            });
        }
    });
    (results.into_iter())
        .map(|r| r.into_inner().expect("a result").expect("every job ran"))
        .collect()
}

pub fn expand(
    versions: &[Value],
    mut each: impl FnMut(&Map<String, Value>) -> Result<()>,
) -> Result<()> {
    let mut current: Option<Map<String, Value>> = None;
    for v in versions {
        let Value::Object(v) = v else { continue };
        let next = match current.as_mut() {
            None => current.insert(v.clone()),
            Some(c) => {
                for (k, val) in v {
                    if val == "__unset" {
                        c.shift_remove(k);
                    } else {
                        c.insert(k.clone(), val.clone());
                    }
                }
                c
            }
        };
        each(next)?;
    }
    Ok(())
}

/// Whether the pool takes `version` of `name`, or the version a branch's `branch-alias` gives it (`alias`).
fn acceptable(
    c: &Constraint,
    name: &str,
    version: &str,
    alias: Option<String>,
    s: &Stabilities,
) -> bool {
    std::iter::once(version.to_string()).chain(alias).any(|v| {
        s.accepts(&[name], stability_value(stability_of(&v))) && c.matches(&Constraint::exact(&v))
    })
}

/// One version's fields in their order, each still JSON text: most versions in a metadata file fail the constraint,
/// and only their `version`, `version_normalized` and (for a branch) `extra` are read before that.
#[derive(Clone)]
struct RawVersion<'a>(Vec<(Key<'a>, &'a RawValue)>);

/// A field name, borrowed from the metadata unless it has escapes.
type Key<'a> = std::borrow::Cow<'a, str>;

/// A version holds a few dozen fields at most: a list searched in order beats a hash map here.
impl<'a> RawVersion<'a> {
    fn get(&self, key: &str) -> Option<&'a RawValue> {
        self.0.iter().find(|(k, _)| k == key).map(|f| f.1)
    }

    /// A repeated key keeps its first place and its last value, as `serde_json::Map` keeps it.
    fn set(&mut self, key: Key<'a>, value: &'a RawValue) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some(field) => field.1 = value,
            None => self.0.push((key, value)),
        }
    }

    fn remove(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }

    /// Each field's name and JSON text.
    fn pairs(&self) -> Vec<(&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_ref(), v.get())).collect()
    }
}

impl<'de> Deserialize<'de> for RawVersion<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Fields;
        impl<'de> serde::de::Visitor<'de> for Fields {
            type Value = RawVersion<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a version object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut fields = RawVersion(Vec::with_capacity(map.size_hint().unwrap_or(16)));
                while let Some((k, v)) = map.next_entry::<KeyOf<'de>, &'de RawValue>()? {
                    fields.set(k.0, v);
                }
                Ok(fields)
            }
        }
        d.deserialize_map(Fields)
    }
}

/// A `Key` as serde reads it: borrowed when it can be (serde's `borrow` on a `Cow`).
#[derive(Deserialize)]
#[serde(transparent)]
struct KeyOf<'a>(#[serde(borrow)] std::borrow::Cow<'a, str>);

/// Calls `each` with the versions of `name` in a metadata file's `packages`, expanded from Composer's minified format
/// (each version lists only the fields that changed, `__unset` removing one) as `expand` does, in place. Entries that
/// are not objects are skipped. `None` when the file has no list for `name`.
fn raw_versions<'a>(
    packages: &'a RawValue,
    name: &str,
    minified: bool,
    mut each: impl FnMut(&RawVersion<'a>) -> Result<()>,
) -> Option<Result<()>> {
    let all: HashMap<String, &'a RawValue> = serde_json::from_str(packages.get()).ok()?;
    // A name the file has stays found even when its list is not one, so no other repository supplies it: Composer
    // marks the name found before it reads the versions.
    let Ok(listed) = serde_json::from_str::<Vec<&'a RawValue>>(all.get(name)?.get()) else {
        return Some(Ok(()));
    };
    let mut current: Option<RawVersion<'a>> = None;
    for v in listed {
        let Ok(v) = serde_json::from_str::<RawVersion<'a>>(v.get()) else {
            continue;
        };
        let next = match current.as_mut() {
            Some(previous) if minified => {
                for (k, val) in v.0 {
                    if val.get() == "\"__unset\"" {
                        previous.remove(&k);
                    } else {
                        previous.set(k, val);
                    }
                }
                previous
            }
            _ => current.insert(v),
        };
        if let Err(e) = each(next) {
            return Some(Err(e));
        }
    }
    Some(Ok(()))
}

/// A field of a raw version as a string; `None` when it is missing or not a string.
fn raw_str(version: &RawVersion<'_>, key: &str) -> Option<String> {
    serde_json::from_str(version.get(key)?.get()).ok()
}

/// The fields of a version `load` reads.
const LOADED_FIELDS: &[&str] = &[
    "name",
    "version",
    "version_normalized",
    "type",
    "abandoned",
    "require",
    "require-dev",
    "conflict",
    "provide",
    "replace",
    "extra",
];

/// The `fields` of a raw version, parsed, in the version's order.
fn materialize(version: &[(&str, &str)], fields: &[&str]) -> Result<Map<String, Value>> {
    (version.iter())
        .filter(|(k, _)| fields.contains(k))
        .map(|(k, v)| Ok(((*k).to_string(), serde_json::from_str(v)?)))
        .collect()
}

/// The JSON a package from this repository keeps (`Package::data`): the version's fields without
/// `transport-options`, and the repository's `notification-url` when the version has none, each value as the
/// metadata wrote it.
fn version_text(version: &[(&str, &str)], notify: Option<&str>) -> Result<std::sync::Arc<str>> {
    let mut fields = vec![];
    for (k, v) in version.iter().filter(|(k, _)| *k != "transport-options") {
        fields.push(format!("{}:{v}", serde_json::to_string(k)?));
    }
    if let Some(n) = notify.filter(|_| !version.iter().any(|(k, _)| *k == "notification-url")) {
        fields.push(format!(
            "\"notification-url\":{}",
            serde_json::to_string(n)?
        ));
    }
    Ok(std::sync::Arc::from(format!("{{{}}}", fields.join(","))))
}

impl Repository for ComposerRepository<'_> {
    fn load(
        &mut self,
        index: usize,
        arena: &mut Vec<Package>,
        batch: &[(String, Constraint)],
        stabilities: &Stabilities,
        loaded: &Loaded,
    ) -> Result<Found> {
        let mut wanted: Vec<(String, String, &Constraint)> = vec![];
        for (name, constraint) in batch {
            if is_platform(name) || name == "__root__" {
                continue;
            }
            wanted.push((name.clone(), name.clone(), constraint));
            if stabilities.accepts(&[name], stability_value("dev")) {
                wanted.push((format!("{name}~dev"), name.clone(), constraint));
            }
        }
        if wanted.is_empty() {
            return Ok(Found {
                names: vec![],
                packages: vec![],
            });
        }
        self.root()?;
        let missing: Vec<String> = (wanted.iter().map(|w| w.0.clone()))
            .filter(|f| !self.files.contains_key(f))
            .collect();
        let missing: Vec<&String> = missing.iter().collect();
        let jobs = self.jobs(&missing, true);
        self.run(jobs)?;
        let (url, notify) = (&self.url, &self.notify);
        let decoded: Vec<Option<Result<_>>> = (wanted.par_iter())
            .map(|(file, name, constraint)| {
                let data = self.files.get(file)?.as_ref()?;
                let versions = data.parsed.packages.as_ref()?.get(name)?;

                let (mut local, mut order) = (vec![], vec![]);
                let mut take = |v: &Ver| -> Result<()> {
                    let normalized = v.normalized.as_deref().map_err(Error::msg)?;
                    let known = loaded.get(name).is_some_and(|l| l.contains(normalized));
                    let branch = v.pretty.starts_with("dev-") || v.pretty.ends_with("-dev");
                    let alias = if branch && !known {
                        v.alias.clone().map_err(Error::msg)?
                    } else {
                        None
                    };
                    if known || !acceptable(constraint, name, normalized, alias, stabilities) {
                        return Ok(());
                    }
                    // The fields `load` reads; the rest stays text.
                    let fields = data.fields(v)?;
                    let read = materialize(&fields, LOADED_FIELDS)?;
                    let text = version_text(&fields, notify.as_deref())?;
                    let loaded = load_with(&read, text, Origin::Repository(index), &mut local)
                        .with_context(|| {
                            format!("Could not load packages in {} from {file}", redact(url))
                        })?;
                    order.extend(loaded);
                    Ok(())
                };
                let expanded = versions.iter().try_for_each(&mut take);
                Some(expanded.map(|()| (local, order)))
            })
            .collect();
        let mut names = vec![];
        let mut packages = vec![];
        for ((_, name, _), decoded) in wanted.iter().zip(decoded) {
            let Some(decoded) = decoded else {
                continue;
            };
            if !names.contains(name) {
                names.push(name.clone());
            }
            let (local, order) = decoded?;
            let offset = arena.len();
            arena.extend(local.into_iter().map(|mut p| {
                p.alias_of = p.alias_of.map(|of| of + offset);
                p
            }));
            packages.extend(order.into_iter().map(|p| p + offset));
        }
        Ok(Found { names, packages })
    }

    /// The default branches of `names`, from each name's `~dev` file, in one wave: a repository with a
    /// `metadata-url` lists the branches there, and a default branch is a branch.
    fn default_branches(&mut self, names: &[String]) -> Result<Vec<Map<String, Value>>> {
        let wanted: Vec<(String, &String)> = (names.iter())
            .filter(|n| !is_platform(n) && *n != "__root__")
            .map(|n| (format!("{n}~dev"), n))
            .collect();
        if wanted.is_empty() {
            return Ok(vec![]);
        }
        self.root()?;
        let files: Vec<&String> = (wanted.iter().map(|w| &w.0))
            .filter(|f| !self.files.contains_key(*f))
            .collect();
        let jobs = self.jobs(&files, true);
        self.run(jobs)?;
        let mut out = vec![];
        for (file, name) in &wanted {
            let Some(Some(data)) = self.files.get(file) else {
                continue;
            };
            let versions = (data.parsed.packages.as_ref()).and_then(|p| p.get(*name));
            for v in versions.into_iter().flatten() {
                let fields = data.fields(v)?;
                let default =
                    |(k, val): &(&str, &str)| *k == "default-branch" && val.trim() == "true";
                if fields.iter().any(default) {
                    let keys: Vec<&str> = fields.iter().map(|f| f.0).collect();
                    out.push(materialize(&fields, &keys)?);
                }
            }
        }
        Ok(out)
    }

    /// The files `load` reads for `names`, as it names them, go out with its next wave.
    fn prefetch(&mut self, names: &[String], stabilities: &Stabilities) {
        for name in names {
            if is_platform(name) || name == "__root__" {
                continue;
            }
            self.wanted_ahead.push(name.clone());
            if stabilities.accepts(&[name], stability_value("dev")) {
                self.wanted_ahead.push(format!("{name}~dev"));
            }
        }
    }

    fn advisories(&mut self, names: &[String]) -> Result<Vec<Advisory>> {
        self.policy_files(names, |r| r.advisory_metadata)?;
        let mut out = vec![];
        for name in names {
            let Some(Some(data)) = self.files.get(name) else {
                continue;
            };
            for a in (data
                .parsed
                .advisories
                .as_ref()
                .and_then(Value::as_array)
                .into_iter()
                .flatten())
            .filter_map(Value::as_object)
            {
                out.push(Advisory::parse(name, a)?);
            }
        }
        Ok(out)
    }

    fn list_entries(&mut self, names: &[String]) -> Result<Vec<ListEntry>> {
        self.policy_files(names, |r| r.filter_metadata)?;
        let mut out = vec![];
        for name in names {
            let Some(Some(data)) = self.files.get(name) else {
                continue;
            };
            for (list, entries) in data
                .parsed
                .filter
                .as_ref()
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                for e in entries
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                {
                    let mut e = e.clone();
                    e.entry("package").or_insert_with(|| name.clone().into());
                    if e.contains_key("constraint") {
                        out.push(ListEntry::parse(list, &e)?);
                    }
                }
            }
        }
        Ok(out)
    }
}

/// What a repository's packages.json says about audits (`ComposerRepository::loadRootServerFile`).
#[derive(Debug, Default)]
struct AuditInfo {
    /// `security-advisories`: whether its per-package files carry advisories, and its API's URL.
    advisories: Option<(bool, Option<String>)>,
    /// `filter`: whether its per-package files carry filter entries, the lists it serves, its summary's URL and its
    /// API's URL.
    filter: Option<FilterInfo>,
    /// `available-packages` and `available-package-patterns`, when the root names them.
    available: Option<(Vec<String>, Vec<String>)>,
}

#[derive(Debug, Default)]
struct FilterInfo {
    metadata: bool,
    lists: Vec<String>,
    summary: Option<String>,
    api: Option<String>,
}

impl AuditInfo {
    fn of(root: &Map<String, Value>, url: &str) -> Result<AuditInfo> {
        let strings = |k: &str| -> Option<Vec<String>> {
            let list = root.get(k)?.as_array()?;
            Some(
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .collect(),
            )
        };
        let available = match (
            strings("available-packages"),
            strings("available-package-patterns"),
        ) {
            (None, None) => None,
            (names, patterns) => Some((names.unwrap_or_default(), patterns.unwrap_or_default())),
        };
        let link = |v: Option<&Value>| {
            v.and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(|s| canonical(url, s))
        };
        let advisories = match root.get("security-advisories") {
            Some(a @ (Value::Object(_) | Value::Array(_))) => {
                let api = link(a.get("api-url"));
                if api.is_none() && available.is_none() {
                    bail!(
                        "Invalid security advisory configuration on {}: If the repository does not provide a security-advisories.api-url then available-packages or available-package-patterns are required to be provided for performance reason.",
                        redact(url)
                    );
                }
                let metadata = a.get("metadata").is_some_and(truthy);
                Some((metadata, api))
            }
            _ => None,
        };
        let filter = match root.get("filter") {
            Some(f @ (Value::Object(_) | Value::Array(_))) => {
                const RESERVED: [&str; 13] = [
                    "advisories",
                    "abandoned",
                    "cooldown",
                    "package",
                    "packages",
                    "license",
                    "licence",
                    "licenses",
                    "licences",
                    "support",
                    "maintenance",
                    "security",
                    "minimum-release-age",
                ];
                let lists = (f
                    .get("lists")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten())
                .filter(|(name, config)| {
                    config.is_object()
                        && config.get("enabled").is_some_and(truthy)
                        && !RESERVED.contains(&name.as_str())
                        && !name.starts_with("ignore")
                })
                .map(|(name, _)| name.clone())
                .collect();
                Some(FilterInfo {
                    metadata: f.get("metadata").is_some_and(truthy),
                    lists,
                    summary: link(f.get("summary-url")),
                    api: link(f.get("api-url")),
                })
            }
            _ => None,
        };
        Ok(AuditInfo {
            advisories,
            filter,
            available,
        })
    }
}

/// PHP's `(bool)` of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !(s.is_empty() || s == "0"),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A list of `names` as PHP's `http_build_query(['packages' => $names])` writes it.
fn packages_query(names: &[&str]) -> String {
    let encode = |s: &str| -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    (b as char).to_string()
                }
                b' ' => "+".into(),
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    (names.iter().enumerate())
        .map(|(i, name)| format!("packages%5B{i}%5D={}", encode(name)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Composer's `ADVISORY_API_BATCH_SIZE`: the names one security-advisories request asks about.
const ADVISORY_BATCH: usize = 500;

/// A package's advisories or filter entries as the repository gives them, by lowercase package name.
pub type Raw = Vec<(String, Map<String, Value>)>;

impl ComposerRepository<'_> {
    /// The names of `names` the repository may hold: all of them, unless its root lists what it has.
    fn available<'n>(&self, names: &[&'n str]) -> Vec<&'n str> {
        match &self.audit.available {
            None => names.to_vec(),
            Some((listed, patterns)) => (names.iter().copied())
                .filter(|n| {
                    listed.iter().any(|l| l == n) || patterns.iter().any(|p| name_matches(p, n))
                })
                .collect(),
        }
    }

    /// Composer's `hasSecurityAdvisories`.
    pub fn has_advisories(&mut self) -> Result<bool> {
        self.root()?;
        Ok(matches!(self.audit.advisories, Some((metadata, ref api)) if metadata || api.is_some()))
    }

    /// Composer's `getSecurityAdvisories` without partial advisories: each advisory the repository has for `names`
    /// (lowercase), unmatched yet against the versions. The API answers in batches of 500 names, one request each,
    /// sent at once; a repository without one has its advisories in its per-package files.
    pub fn security_advisories(&mut self, names: &[&str]) -> Result<Raw> {
        self.root()?;
        let Some((_, api)) = self.audit.advisories.clone() else {
            return Ok(vec![]);
        };
        let names: Vec<&str> = (self.available(names).into_iter())
            .filter(|n| !is_platform(n) && *n != "__root__")
            .collect();
        let mut out = vec![];
        let Some(api) = api else {
            let owned: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
            self.fetch_missing(&owned)?;
            for name in &owned {
                let Some(Some(file)) = self.files.get(name) else {
                    continue;
                };
                for a in (file
                    .parsed
                    .advisories
                    .as_ref()
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten())
                .filter_map(Value::as_object)
                {
                    out.push((name.clone(), a.clone()));
                }
            }
            return Ok(out);
        };
        if names.is_empty() {
            return Ok(out);
        }
        let fetcher = self.fetcher;
        let answers: Vec<Result<Vec<u8>>> = std::thread::scope(|scope| {
            // Collected first, so every batch is sent before any answer is awaited.
            #[expect(clippy::needless_collect, reason = "the requests run at once")]
            let posts: Vec<_> = (names.chunks(ADVISORY_BATCH))
                .map(|batch| {
                    let (api, body) = (&api, packages_query(batch));
                    scope.spawn(move || {
                        fetcher.post(api, "application/x-www-form-urlencoded", body.as_bytes())
                    })
                })
                .collect();
            posts
                .into_iter()
                .map(|p| p.join().expect("a request thread"))
                .collect()
        });
        for answer in answers {
            #[derive(Deserialize)]
            struct Answer {
                advisories: Option<Map<String, Value>>,
            }
            let body = answer?;
            let parsed: Answer = serde_json::from_slice(&body)
                .with_context(|| format!("{} is not valid JSON", redact(&api)))?;
            for (name, list) in parsed.advisories.into_iter().flatten() {
                let name = name.to_ascii_lowercase();
                // Composer drops a name it did not ask about.
                if !names.contains(&name.as_str()) {
                    continue;
                }
                for a in list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                {
                    out.push((name.clone(), a.clone()));
                }
            }
        }
        Ok(out)
    }

    /// Composer's `getFilterLists` behind `hasFilter`: the lists the repository's filter metadata serves, less the
    /// ones its config (`skipped`) turns off.
    pub fn filter_lists(&mut self, skipped: &[String]) -> Result<Vec<String>> {
        self.root()?;
        Ok(match &self.audit.filter {
            Some(f) if f.metadata => (f.lists.iter())
                .filter(|l| !skipped.contains(l))
                .cloned()
                .collect(),
            _ => vec![],
        })
    }

    /// Composer's `getFilter`: the filter entries of `lists` the repository has for `versions` (each lowercase name
    /// with the normalized versions it is installed at), unmatched yet against the versions. With an API, one
    /// request; with a summary, only the names it lists at a matching version have their per-package file read;
    /// else every name's.
    pub fn filter_entries(
        &mut self,
        versions: &[(&str, Vec<&str>)],
        lists: &[String],
    ) -> Result<Raw> {
        self.root()?;
        let Some(info) = &self.audit.filter else {
            return Ok(vec![]);
        };
        let (summary, api) = (info.summary.clone(), info.api.clone());
        let names: Vec<&str> = versions.iter().map(|(n, _)| *n).collect();
        let mut names = self.available(&names);
        let mut out = vec![];
        if let Some(api) = api {
            let purls: Vec<String> = names
                .iter()
                .map(|n| format!("pkg://composer/{n}"))
                .collect();
            let body = serde_json::json!({"packages": purls, "lists": lists}).to_string();
            let answer = self
                .fetcher
                .post(&api, "application/json", body.as_bytes())?;
            let filter = serde_json::from_slice::<Value>(&answer)
                .ok()
                .and_then(|v| v.get("filter").and_then(Value::as_object).cloned())
                .with_context(|| {
                    format!(
                        "Filter api-url {} returned an unexpected response for {}",
                        redact(&api),
                        redact(&self.url)
                    )
                })?;
            push_entries(&mut out, &filter, None);
            return Ok(out);
        }
        if let Some(summary) = summary {
            let data = self
                .cached_or_fetch(&summary, "filter-summary.json", 0)?
                .with_context(|| {
                    format!(
                        "Filter summary URL {} returned 404 for {}",
                        redact(&summary),
                        redact(&self.url)
                    )
                })?;
            let filter = data
                .get("filter")
                .and_then(Value::as_object)
                .with_context(|| {
                    format!(
                        "Filter summary URL {} returned 404 for {}",
                        redact(&summary),
                        redact(&self.url)
                    )
                })?;
            let mut candidates: Vec<&str> = vec![];
            for list in lists {
                let Some(listed) = filter.get(list) else {
                    continue;
                };
                let Some(listed) = listed.as_object() else {
                    bail!(
                        "Invalid filter summary received from {}: list \"{list}\" must map to an object of package => constraint",
                        redact(&self.url)
                    );
                };
                for (package, constraint) in listed {
                    let Some(constraint) = constraint.as_str() else {
                        bail!(
                            "Invalid filter summary received from {}: list \"{list}\" entries must be strings",
                            redact(&self.url)
                        );
                    };
                    let package = package.to_ascii_lowercase();
                    let Some((name, at)) = versions.iter().find(|(n, _)| *n == package) else {
                        continue;
                    };
                    let constraint = crate::constraint::parse(constraint)?;
                    if at.iter().any(|v| constraint.matches(&Constraint::exact(v))) {
                        candidates.push(name);
                    }
                }
            }
            names.retain(|n| candidates.contains(n));
        }
        let owned: Vec<String> = (names.iter())
            .filter(|n| !is_platform(n) && **n != "__root__")
            .map(|n| (*n).to_string())
            .collect();
        self.fetch_missing(&owned)?;
        for name in &owned {
            if let Some(Some(file)) = self.files.get(name)
                && let Some(filter) = file.parsed.filter.as_ref().and_then(Value::as_object)
            {
                push_entries(&mut out, filter, Some(name));
            }
        }
        Ok(out)
    }
}

/// Each entry of `filter` (list name to entries) with a constraint, as `FilterListEntryBuilder::build` takes it:
/// its list's name under `list`, and `package` set to `default` when it has none (else it is skipped).
fn push_entries(out: &mut Raw, filter: &Map<String, Value>, default: Option<&str>) {
    for (list, entries) in filter {
        for entry in entries
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
        {
            if !entry.contains_key("constraint") {
                continue;
            }
            let mut entry = entry.clone();
            if !entry.contains_key("package") {
                let Some(name) = default else {
                    continue;
                };
                entry.insert("package".into(), name.into());
            }
            out.push((list.clone(), entry));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expands_as_composer() {
        let versions = [
            json!({"name": "a/a", "version": "2.0", "require": {"php": ">=8"}, "extra": {"x": 1}}),
            json!({"version": "1.0", "extra": "__unset"}),
            json!({"version": "0.9", "require": {"php": ">=7"}}),
        ];
        let mut got = vec![];
        expand(&versions, |v| {
            got.push(Value::Object(v.clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            got,
            [
                json!({"name": "a/a", "version": "2.0", "require": {"php": ">=8"}, "extra": {"x": 1}}),
                json!({"name": "a/a", "version": "1.0", "require": {"php": ">=8"}}),
                json!({"name": "a/a", "version": "0.9", "require": {"php": ">=7"}}),
            ]
        );
    }

    /// `raw_versions` reads what `expands_as_composer` expands: the same versions, an entry that is not an object
    /// skipped, and a field name with an escape read as its text.
    #[test]
    fn raw_versions_expand_as_composer() {
        let packages = RawValue::from_string(
            r#"{"a/a": [{"name": "a/a", "version": "2.0", "require": {"php": ">=8"}, "extra": {"x": 1}}, "oops", {"version": "1.0", "extra": "__unset"}, {"version": "0.9", "requir\u0065": {"php": ">=7"}}]}"#
                .to_string(),
        )
        .unwrap();
        let mut got = vec![];
        let expanded = raw_versions(&packages, "a/a", true, |v| {
            let fields: Vec<String> = (v.0.iter())
                .map(|(k, val)| format!("{k}={}", val.get()))
                .collect();
            got.push(fields.join(" "));
            Ok(())
        });
        assert!(matches!(expanded, Some(Ok(()))));
        assert_eq!(
            got,
            [
                r#"name="a/a" version="2.0" require={"php": ">=8"} extra={"x": 1}"#,
                r#"name="a/a" version="1.0" require={"php": ">=8"}"#,
                r#"name="a/a" version="0.9" require={"php": ">=7"}"#,
            ]
        );
        assert!(raw_versions(&packages, "b/b", true, |_| Ok(())).is_none());
    }

    /// The cached copy of a download keeps the body's text and adds the stamp once, as the document would hold it.
    #[test]
    fn stamps_a_download_for_the_cache() {
        let m = || Some("Tue, 01 Sep 2026 10:00:00 GMT".to_string());
        let stamp = |body: &str, m: Option<String>| {
            String::from_utf8(stamped(body.as_bytes().to_vec(), m, "u").unwrap()).unwrap()
        };
        assert_eq!(
            stamp(" {\"packages\": {\"a\\/b\": []}}\n", m()),
            r#"{"packages": {"a\/b": []},"last-modified":"Tue, 01 Sep 2026 10:00:00 GMT"}"#
        );
        assert_eq!(
            stamp("{ }", m()),
            r#"{ "last-modified":"Tue, 01 Sep 2026 10:00:00 GMT"}"#
        );
        assert_eq!(
            stamp(r#"{"last-modified": "old", "x": 1}"#, m()),
            r#"{"last-modified":"Tue, 01 Sep 2026 10:00:00 GMT","x":1}"#
        );
        assert_eq!(stamp(r#"{"x": 1}"#, None), r#"{"x": 1}"#);
        assert_eq!(
            stamp(r#"{"last-modified": "old"}"#, None),
            r#"{"last-modified":"old"}"#
        );
        assert_eq!(
            stamped(b"[1]".to_vec(), m(), "u").unwrap_err().to_string(),
            "u does not hold a JSON object"
        );
    }

    #[test]
    fn names_cache_directories_as_composer() {
        assert_eq!(cache_name(PACKAGIST), "https---repo.packagist.org");
        assert_eq!(
            cache_name("https://repo.example.com:8080/x"),
            "https---repo.example.com-8080-x"
        );
        assert_eq!(
            canonical(PACKAGIST, "/p2/%package%.json"),
            "https://repo.packagist.org/p2/%package%.json"
        );
        assert_eq!(canonical("https://a.b/c", "//cdn.b/p"), "https://cdn.b/p");
        assert_eq!(canonical(PACKAGIST, "https://x/y"), "https://x/y");
    }

    const MODIFIED: &str = "Mon, 02 Nov 2026 10:00:00 GMT";

    type Seen = std::sync::Arc<std::sync::Mutex<Vec<(String, Option<String>, Option<String>)>>>;

    fn serve(
        extra: &'static [(&'static str, &'static str)],
    ) -> (String, Seen, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        use std::io::{Read, Write};
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/composer-repo");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Seen::default();
        let down = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (log, off) = (seen.clone(), down.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut head = vec![];
                let mut byte = [0];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                let header = |name: &str| {
                    head.lines().find_map(|l| {
                        let (k, v) = l.split_once(": ")?;
                        k.eq_ignore_ascii_case(name).then(|| v.to_string())
                    })
                };
                let since = header("if-modified-since");
                log.lock()
                    .unwrap()
                    .push((path.clone(), since.clone(), header("authorization")));
                let added = extra.iter().find(|(p, _)| *p == path);
                let file = (added.map(|(_, body)| body.as_bytes().to_vec()))
                    .or_else(|| std::fs::read(root.join(path.trim_start_matches('/'))).ok());
                let modified = if added.is_some() {
                    String::new()
                } else {
                    format!("Last-Modified: {MODIFIED}\r\n")
                };
                let status = if off.load(std::sync::atomic::Ordering::Relaxed) {
                    "500 Internal Server Error"
                } else if path.starts_with("/busy/") {
                    "503 Service Unavailable"
                } else if path.starts_with("/forbidden/") {
                    "403 Forbidden"
                } else if file.is_none() {
                    "404 Not Found"
                } else if since.as_deref() == Some(MODIFIED) {
                    "304 Not Modified"
                } else {
                    "200 OK"
                };
                let body = file.filter(|_| status == "200 OK").unwrap_or_default();
                let response = [
                    format!(
                        "HTTP/1.1 {status}\r\n{modified}Content-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .into_bytes(),
                    body,
                ]
                .concat();
                stream.write_all(&response).unwrap();
            }
        });
        (base, seen, down)
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pun-repo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "a test helper called with temporaries"
    )]
    fn manifest(url: &str, require: Value) -> Map<String, Value> {
        let m = json!({
            "name": "acme/app",
            "require": require,
            "repositories": [{"type": "composer", "url": url}, {"packagist.org": false}],
            "config": {"secure-http": false, "platform": {"php": "8.5.0"}}
        });
        m.as_object().unwrap().clone()
    }

    fn update(fetcher: &Fetcher, manifest: &Map<String, Value>) -> Result<String, String> {
        use super::super::{Options, locker, repos, resolve};
        let options = Options::default();
        let no_env = |_: &str| None;
        let run = || -> Result<String> {
            let repositories =
                repos::open(std::path::Path::new("."), manifest, None, fetcher, &no_env)?;
            let php = json!({"name": "php", "version": "8.5.0"});
            let platform = vec![php.as_object().unwrap().clone()];
            let resolved = resolve(manifest, platform, repositories, None, &options, &no_env)?;
            let resolution = resolved.map_err(|_| crate::error::Error::msg("no solution"))?;
            Ok(locker::lock(&resolution, manifest, &options).to_composer_lock())
        };
        run().map_err(|e| format!("{e:#}"))
    }

    fn resolve_with(
        fetcher: &Fetcher,
        manifest: &Map<String, Value>,
        lock: Option<&Value>,
        allow: &[&str],
    ) -> Result<String, String> {
        use super::super::{Options, locker, repos, resolve};
        let options = Options {
            allow_list: allow.iter().map(|a| (*a).to_string()).collect(),
            ..Options::default()
        };
        let lock = lock.map(|l| crate::lock::Lock::from_composer_lock(&l.to_string()).unwrap());
        let no_env = |_: &str| None;
        let run = || -> Result<String> {
            let repositories =
                repos::open(std::path::Path::new("."), manifest, None, fetcher, &no_env)?;
            let php = json!({"name": "php", "version": "8.5.0"});
            let platform = vec![php.as_object().unwrap().clone()];
            let resolved = resolve(
                manifest,
                platform,
                repositories,
                lock.as_ref(),
                &options,
                &no_env,
            )?;
            let resolution = resolved.map_err(|_| crate::error::Error::msg("no solution"))?;
            Ok(locker::lock(&resolution, manifest, &options).to_composer_lock())
        };
        run().map_err(|e| format!("{e:#}"))
    }

    /// The repository's malware list reaches a package the update keeps from the lock, and one another repository
    /// supplies, as Composer's `FilterListPoolFilter` asks every repository about every package in the pool.
    #[test]
    fn lists_cover_kept_and_foreign_packages() {
        let (base, seen, _) = serve(&[]);
        let fetcher = Fetcher::new(None, crate::fetch::Auth::default(), false);
        let manifest = manifest(
            &base,
            json!({"acme/insecure": "^1.0", "acme/listed": "^1.0"}),
        );
        let lock = |listed: &str| {
            json!({"content-hash": "x", "packages-dev": [], "packages": [
                {"name": "acme/insecure", "version": "1.0.0", "type": "library"},
                {"name": "acme/listed", "version": listed, "type": "library"}
            ]})
        };
        assert_eq!(
            resolve_with(
                &fetcher,
                &manifest,
                Some(&lock("1.0.1")),
                &["acme/insecure"]
            )
            .unwrap_err(),
            "no solution"
        );
        assert!(requests(&seen).contains(&("/p2/acme/listed.json".into(), None)));
        let kept = resolve_with(
            &fetcher,
            &manifest,
            Some(&lock("1.0.0")),
            &["acme/insecure"],
        )
        .unwrap();
        assert!(kept.contains("\"version\": \"1.0.0\""), "{kept}");

        let mut foreign = manifest;
        foreign["repositories"] = json!([
            {"type": "package", "package": [{"name": "acme/listed", "version": "1.0.1"}]},
            {"type": "composer", "url": base}, {"packagist.org": false}
        ]);
        foreign["require"] = json!({"acme/listed": "1.0.1"});
        assert_eq!(
            resolve_with(&fetcher, &foreign, None, &[]).unwrap_err(),
            "no solution"
        );
        requests(&seen);
    }

    /// The files `prefetch` names go out with the next wave `load` sends, but the cache gets only the ones a load
    /// reads, when it reads them: what Composer's cache holds after an update stays the same.
    #[test]
    fn prefetched_files_wait_for_the_load_that_reads_them() {
        let (base, seen, down) = serve(&[]);
        let dir = scratch("prefetch");
        let fetcher = Fetcher::new(Some(dir.clone()), crate::fetch::Auth::default(), false);
        let cache = dir.join(format!("repo/{}", cache_name(&base)));
        let stable = Stabilities::default();
        let batch =
            |name: &str| vec![(name.to_string(), crate::constraint::parse("^1.0").unwrap())];
        let mut arena = vec![];
        let mut repo = ComposerRepository::open(&fetcher, &base);
        let names = ["acme/lib", "acme/util", "acme/minified"].map(String::from);
        repo.prefetch(&names, &stable);
        let found =
            (repo.load(1, &mut arena, &batch("acme/lib"), &stable, &Loaded::new())).unwrap();
        assert_eq!(found.names, ["acme/lib"]);
        let asked: Vec<String> = requests(&seen).into_iter().map(|r| r.0).collect();
        assert_eq!(
            asked,
            [
                "/p2/acme/lib.json",
                "/p2/acme/minified.json",
                "/p2/acme/util.json",
                "/packages.json"
            ]
        );
        assert!(cache.join("provider-acme~lib.json").exists());
        assert!(!cache.join("provider-acme~util.json").exists());
        assert!(!cache.join("provider-acme~minified.json").exists());

        // The answer was kept: util loads with the server down, and only then reaches the cache.
        down.store(true, std::sync::atomic::Ordering::Relaxed);
        let found =
            (repo.load(1, &mut arena, &batch("acme/util"), &stable, &Loaded::new())).unwrap();
        assert_eq!(found.names, ["acme/util"]);
        assert_eq!(found.packages.len(), 2);
        assert!(requests(&seen).is_empty());
        assert!(cache.join("provider-acme~util.json").exists());
        assert!(!cache.join("provider-acme~minified.json").exists());

        // Without the prefetch, the file is asked for when it is loaded.
        let mut cold = ComposerRepository::open(&fetcher, &base);
        assert!(
            cold.load(
                1,
                &mut arena,
                &batch("acme/minified"),
                &stable,
                &Loaded::new()
            )
            .is_err()
        );
        down.store(false, std::sync::atomic::Ordering::Relaxed);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A full update asks for every locked package's file at once, yet a package the update drops is never read,
    /// so its file stays out of the cache, as under Composer.
    #[test]
    fn a_full_update_caches_only_what_it_reads() {
        let (base, seen, _) = serve(&[]);
        let dir = scratch("dropped");
        let fetcher = Fetcher::new(Some(dir.clone()), crate::fetch::Auth::default(), false);
        let manifest = manifest(&base, json!({"acme/lib": "^1.0"}));
        let lock = json!({"content-hash": "x", "packages-dev": [], "packages": [
            {"name": "acme/lib", "version": "1.0.0", "type": "library"},
            {"name": "acme/minified", "version": "2.0.0", "type": "library"},
            {"name": "acme/util", "version": "1.1.0", "type": "library"}
        ]});
        let locked = resolve_with(&fetcher, &manifest, Some(&lock), &[]).unwrap();
        assert!(!locked.contains("acme/minified"), "{locked}");
        let asked: Vec<String> = requests(&seen).into_iter().map(|r| r.0).collect();
        assert!(
            asked.contains(&"/p2/acme/minified.json".to_string()),
            "{asked:?}"
        );
        let cache = dir.join(format!("repo/{}", cache_name(&base)));
        assert!(cache.join("provider-acme~util.json").exists());
        assert!(!cache.join("provider-acme~minified.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What Pun works out from a metadata file is kept in its own cache, never in Composer's, and is used only for
    /// the text it came from: a cached file changed behind Pun's back (the server still answers 304) gives the lock
    /// that file gives without the kept parse, as Composer reads the file it has.
    #[test]
    fn parsed_metadata_follows_composers_cached_file() {
        let (base, seen, _) = serve(&[]);
        let dir = scratch("parsed");
        let (composer, pun) = (dir.join("composer"), dir.join("pun"));
        let kept = |cache: &Path| {
            Fetcher::new(
                Some(cache.to_path_buf()),
                crate::fetch::Auth::default(),
                false,
            )
            .with_parsed_cache(Some(pun.clone()))
        };
        let manifest = manifest(&base, json!({"acme/lib": "^1.0", "acme/minified": "^2.0"}));
        let first = update(&kept(&composer), &manifest).unwrap();
        let repo = composer.join(format!("repo/{}", cache_name(&base)));
        let listing = |d: &Path| {
            let mut names: Vec<String> = (std::fs::read_dir(d).unwrap())
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let composer_files = listing(&repo);
        assert!(
            (composer_files.iter()).all(|f| Path::new(f).extension() == Some("json".as_ref())),
            "{composer_files:?}"
        );
        assert_eq!(
            listing(&pun).len(),
            composer_files.len() - 1,
            "one per metadata file"
        );

        // Read back from Pun's cache: the same lock, and Composer's files as they were.
        let bytes = |d: &Path| -> Vec<Vec<u8>> {
            (listing(d).iter())
                .map(|f| std::fs::read(d.join(f)).unwrap())
                .collect()
        };
        let before = bytes(&repo);
        assert_eq!(update(&kept(&composer), &manifest).unwrap(), first);
        assert_eq!(bytes(&repo), before);
        assert_eq!(listing(&pun).len(), composer_files.len() - 1);

        // Composer's copy loses acme/minified 2.1.0; the server still says it is not modified.
        let file = repo.join("provider-acme~minified.json");
        let mut edited: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let versions = edited["packages"]["acme/minified"].as_array_mut().unwrap();
        versions.retain(|v| v["version"] != "2.1.0");
        // As long as the file was, so only its contents tell the two apart.
        let padding = " ".repeat(std::fs::read(&file).unwrap().len());
        std::fs::write(&file, format!("{edited}{padding}")).unwrap();
        let plain = dir.join("plain");
        crate::fetch::link_path(composer.to_str().unwrap(), &dir, &plain, true).unwrap();
        requests(&seen);
        let without = update(
            &Fetcher::new(Some(plain), crate::fetch::Auth::default(), false),
            &manifest,
        )
        .unwrap();
        assert!(
            requests(&seen)
                .iter()
                .all(|r| r.1.is_some() || r.0 == "/packages.json")
        );
        assert_ne!(without, first);
        assert_eq!(update(&kept(&composer), &manifest).unwrap(), without);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The kept form reads back as the parse it was written from, for every fixture file and for a version whose
    /// normalization fails.
    #[test]
    fn parsed_metadata_round_trips() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/composer-repo/p2/acme");
        let broken = br#"{"packages": {"a/a": [{"version": "not a version!"}, {"version": "dev-main", "extra": {"branch-alias": {"dev-main": "2.x-dev"}}}]}, "filter": {"malware": []}}"#;
        let mut texts: Vec<Vec<u8>> = (std::fs::read_dir(root).unwrap())
            .map(|e| std::fs::read(e.unwrap().path()).unwrap())
            .collect();
        texts.push(broken.to_vec());
        for text in texts {
            let parsed = Parsed::of(&text).unwrap();
            let mut out = Writer(vec![]);
            parsed.encode(&mut out).unwrap();
            assert_eq!(Parsed::decode(&mut Reader(&out.0)), Some(parsed));
        }
        let parsed = Parsed::of(broken).unwrap();
        let versions = &parsed.packages.as_ref().unwrap()["a/a"];
        assert!(versions[0].normalized.is_err());
        assert_eq!(
            versions[1].alias,
            Ok(Some("2.9999999.9999999.9999999-dev".into()))
        );
        let dir = scratch("kept");
        let path = dir.join("provider-a~a.json");
        parsed.save(&dir, &path, broken);
        assert_eq!(Parsed::load(&dir, &path, broken), Some(parsed));
        assert_eq!(Parsed::load(&dir, &path, b"{}"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn requests(seen: &Seen) -> Vec<(String, Option<String>)> {
        let all = std::mem::take(&mut *seen.lock().unwrap());
        let mut all: Vec<_> = all.into_iter().map(|(p, s, _)| (p, s)).collect();
        all.sort();
        all
    }

    // A read-only directory refuses writes only on Unix.
    #[cfg(unix)]
    #[test]
    fn reads_a_composer_repository_as_composer() {
        let (base, seen, down) = serve(&[]);
        let dir = scratch("main");
        let fetcher = Fetcher::new(Some(dir.clone()), crate::fetch::Auth::default(), false);
        let require = json!({
            "php": ">=8.1",
            "acme/lib": "^1.0 || ^2.0",
            "acme/minified": "^2.0",
            "acme/devlib": "^1.0@dev",
            "acme/insecure": "^1.0",
            "acme/listed": "^1.0"
        });
        let manifest = manifest(&base, require);
        let want = include_str!("../../tests/fixtures/composer-repo.lock").replace("BASE", &base);
        let without_hash = |t: &str| {
            t.lines()
                .filter(|l| !l.contains("\"content-hash\""))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let got = update(&fetcher, &manifest).unwrap();
        assert_eq!(without_hash(&got), without_hash(&want));
        let p2 = |name: &str, since: Option<&str>| {
            (format!("/p2/acme/{name}.json"), since.map(String::from))
        };
        let files = [
            "devlib",
            "devlib~dev",
            "insecure",
            "lib",
            "listed",
            "minified",
            "util",
        ];
        let mut first: Vec<_> = files.iter().map(|f| p2(f, None)).collect();
        first.push(("/packages.json".into(), None));
        assert_eq!(requests(&seen), first);
        let cache = dir.join(format!("repo/{}", cache_name(&base)));
        let cached: Value =
            serde_json::from_slice(&std::fs::read(cache.join("provider-acme~lib.json")).unwrap())
                .unwrap();
        assert_eq!(cached["last-modified"], MODIFIED);

        std::fs::write(cache.join("provider-acme~util.json"), "not json").unwrap();
        assert_eq!(update(&fetcher, &manifest).unwrap(), got);
        let again: Vec<_> = (files.iter())
            .map(|f| p2(f, (!["devlib", "util"].contains(f)).then_some(MODIFIED)))
            .collect();
        assert_eq!(requests(&seen), again);

        let root = cache.join("packages.json");
        let old = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .append(true)
            .open(&root)
            .unwrap()
            .set_modified(old)
            .unwrap();
        update(&fetcher, &manifest).unwrap();
        assert!(requests(&seen).contains(&("/packages.json".into(), Some(MODIFIED.into()))));
        let touched = std::fs::metadata(&root).unwrap().modified().unwrap();
        assert!(touched.elapsed().unwrap() < Duration::from_secs(600));

        let lib_only = self::manifest(&base, json!({"acme/lib": "^1.0"}));
        let readonly = dir.join("readonly");
        let repo = readonly.join(format!("repo/{}", cache_name(&base)));
        std::fs::create_dir_all(&repo).unwrap();
        let mode = |m| std::os::unix::fs::PermissionsExt::from_mode(m);
        std::fs::set_permissions(&repo, mode(0o555)).unwrap();
        let unwritable = Fetcher::new(Some(readonly), crate::fetch::Auth::default(), false);
        let locked = update(&unwritable, &lib_only).unwrap();
        std::fs::set_permissions(&repo, mode(0o755)).unwrap();
        assert_eq!(std::fs::read_dir(&repo).unwrap().count(), 0);
        requests(&seen);

        down.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(locked.contains("\"name\": \"Acme/Lib\""), "{locked}");
        assert_eq!(update(&fetcher, &lib_only).unwrap(), locked);
        assert_eq!(
            update(&fetcher, &manifest).unwrap_err(),
            format!(
                "fetching {base}/p2/acme/devlib.json: HTTP 500 from {base}/p2/acme/devlib.json"
            )
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one test walks every case of the behaviour it checks"
    )]
    fn repository_errors() {
        const FILES: &[(&str, &str)] = &[
            ("/v1/packages.json", r#"{"packages": []}"#),
            ("/list/packages.json", "[]"),
            ("/text/packages.json", "nope"),
            (
                "/bad/packages.json",
                r#"{"metadata-url": "/bad/%package%.json"}"#,
            ),
            ("/bad/acme/text.json", "{"),
            ("/bad/acme/minified.json", r#"{"minified": 5}"#),
            (
                "/bad/acme/empty.json",
                r#"{"packages": {"acme/other": []}}"#,
            ),
            (
                "/bad/acme/wrong.json",
                r#"{"packages": {"acme/wrong": "oops"}}"#,
            ),
            (
                "/bad/acme/both.json",
                r#"{"packages": {"acme/both": [{"name": "acme/both", "version": "1.0.0"}]}}"#,
            ),
            (
                "/bad/acme/both~dev.json",
                r#"{"packages": {"acme/both": [{"name": "acme/both", "version": "dev-main"}]}}"#,
            ),
            (
                "/bad/acme/version.json",
                r#"{"packages": {"acme/version": [{"name": "acme/version", "version": "not a version"}]}}"#,
            ),
            (
                "/bad/acme/link.json",
                r#"{"packages": {"acme/link": [{"name": "acme/link", "version": "1.0.0", "require": {"x/y": "nope"}}]}}"#,
            ),
        ];
        let (base, seen, _) = serve(FILES);
        let dir = scratch("errors");
        let origin = base.trim_start_matches("http://");
        let auth = format!(r#"{{"bearer": {{"{origin}": "t0k"}}}}"#);
        std::fs::write(dir.join("auth.json"), auth).unwrap();
        let fetcher = Fetcher::new(None, crate::fetch::Auth::load(&dir, None, None), false);
        let fails = |repo: &str, name: &str| {
            let require = Map::from_iter([(name.to_string(), Value::from("*"))]);
            let m = manifest(&format!("{base}/{repo}"), Value::Object(require));
            update(&fetcher, &m).unwrap_err()
        };
        assert_eq!(
            fails("v1", "acme/a"),
            format!(
                "{base}/v1 is a Composer repository without a metadata-url (the v1 format), which Pun does not read"
            )
        );
        assert_eq!(
            fails("none/", "acme/a"),
            format!("{base}/none has no packages.json")
        );
        assert_eq!(
            fails("list", "acme/a"),
            format!("{base}/list/packages.json does not hold a JSON object")
        );
        assert!(
            fails("text", "acme/a")
                .starts_with(&format!("{base}/text/packages.json is not valid JSON: ")),
        );
        assert!(
            fails("bad", "acme/text")
                .starts_with(&format!("{base}/bad/acme/text.json is not valid JSON: ")),
        );
        assert!(fails("bad", "acme/minified").starts_with(&format!(
            "{base}/bad/acme/minified.json is not valid metadata: "
        )),);
        assert_eq!(
            fails("bad", "acme/version"),
            "Invalid version string \"not a version\""
        );
        assert!(
            fails("bad", "acme/link").starts_with(&format!(
                "Could not load packages in {base}/bad from acme/link: Link constraint in acme/link requires > x/y should be a valid version constraint, got \"nope\""
            )),
        );
        assert_eq!(
            fails("forbidden", "acme/a"),
            format!(
                "fetching {base}/forbidden/packages.json: HTTP 403 from {base}/forbidden/packages.json"
            )
        );
        let all = std::mem::take(&mut *seen.lock().unwrap());
        assert!(all.iter().all(|r| r.2.as_deref() == Some("Bearer t0k")));
        assert_eq!(
            fails("busy", "acme/a"),
            format!("fetching {base}/busy/packages.json: HTTP 503 from {base}/busy/packages.json")
        );
        assert_eq!(requests(&seen).len(), 3);
        assert_eq!(fails("bad", "acme/empty"), "no solution");
        let mut m = manifest(&format!("{base}/bad"), json!({"acme/wrong": "*"}));
        m["repositories"] = json!([{"type": "composer", "url": format!("{base}/bad")},
            {"type": "package", "package": {"name": "acme/wrong", "version": "1.0.0"}}, {"packagist.org": false}]);
        assert_eq!(update(&fetcher, &m).unwrap_err(), "no solution");
        let m = manifest(&format!("{base}/bad"), json!({"acme/both": "*@dev"}));
        let locked = update(&fetcher, &m).unwrap();
        assert!(locked.contains("\"version\": \"1.0.0\""), "{locked}");
        requests(&seen);
        let m = manifest(&format!("{base}/none"), json!({"php": ">=8"}));
        assert!(update(&fetcher, &m).unwrap().contains("\"packages\": [],"));
        let m = manifest(&format!("{base}/none"), json!({"ext-absent": "*"}));
        assert_eq!(update(&fetcher, &m).unwrap_err(), "no solution");
        assert_eq!(requests(&seen), []);
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let m = manifest(&format!("http://{closed}"), json!({"acme/a": "*"}));
        let error = update(&fetcher, &m).unwrap_err();
        assert!(
            error.starts_with(&format!("fetching http://{closed}/packages.json: ")),
            "{error}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

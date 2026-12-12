//! `pun composer config`: Composer's `ConfigCommand` for the credentials it keeps in auth.json.

use crate::Exit;
use crate::composer::Globals;
use anyhow::{Context, Result, bail};
use pun_packages::fetch::composer_dirs;
use pun_packages::manifest_edit::{auth_remove, auth_set, config_remove};
use serde_json::{Value, json};
use std::path::Path;

/// The kinds of credential `composer config <kind>.<host>` writes to auth.json.
const KINDS: [&str; 8] = [
    "bitbucket-oauth",
    "github-oauth",
    "gitlab-oauth",
    "gitlab-token",
    "http-basic",
    "custom-headers",
    "bearer",
    "forgejo-token",
];

/// What `ConfigCommand::initialize` writes to a global auth.json that doesn't exist yet.
const GLOBAL_AUTH: &str = "{\n    \"bitbucket-oauth\": {},\n    \"github-oauth\": {},\n    \"gitlab-oauth\": {},\n    \"gitlab-token\": {},\n    \"http-basic\": {},\n    \"bearer\": {},\n    \"forgejo-token\": {}\n}\n";

#[derive(clap::Args)]
pub(crate) struct ConfigArgs {
    /// The credential: `http-basic.<host>`, `github-oauth.<host>`, `gitlab-token.<host>`, `gitlab-oauth.<host>`,
    /// `bearer.<host>`, `bitbucket-oauth.<host>`, `forgejo-token.<host>` or `custom-headers.<host>`.
    setting_key: Option<String>,
    /// Its value: a token, or a username and a password or token, or the headers.
    setting_value: Vec<String>,
    /// Write the global auth.json in `COMPOSER_HOME`.
    #[arg(short = 'g', long)]
    global: bool,
    /// Remove the credential.
    #[arg(long)]
    unset: bool,
    /// Use this composer.json instead (the auth.json beside it).
    #[arg(short = 'f', long, value_name = "FILE")]
    file: Option<String>,
}

pub(crate) fn run(c: &ConfigArgs, globals: &Globals) -> Result<Exit> {
    if c.global && c.file.is_some() {
        bail!("--file and --global can not be combined");
    }
    let dir = match &globals.working_dir {
        Some(d) => d
            .canonicalize()
            .with_context(|| format!("can't open {}", d.display()))?,
        None => crate::root()?,
    };
    let (config_file, shown) = if c.global {
        let (home, _) = composer_dirs().context(
            "The HOME or COMPOSER_HOME environment variable must be set for composer to run correctly",
        )?;
        let file = home.join("config.json");
        let shown = file.display().to_string();
        (file, shown)
    } else {
        let env = |k: &str| std::env::var(k).ok();
        let file = (c.file.clone()).unwrap_or_else(|| pun_packages::paths::composer_file(&env));
        // `Factory::getComposerFile` names the default `./composer.json`.
        let shown = if c.file.is_none() && file == "composer.json" {
            "./composer.json".to_string()
        } else {
            file.clone()
        };
        (dir.join(file), shown)
    };
    let auth_file = config_file.with_file_name("auth.json");
    if c.global && !config_file.exists() {
        create_private(&config_file, "{\n    \"config\": {}\n}\n")?;
    }
    if !config_file.exists() {
        bail!("File \"{shown}\" cannot be found in the current directory");
    }
    if c.global && !auth_file.exists() {
        create_private(&auth_file, GLOBAL_AUTH)?;
    }
    let Some(key) = &c.setting_key else {
        return Ok(Exit::Success);
    };
    let values = &c.setting_value;
    if !values.is_empty() && c.unset {
        bail!("You can not combine a setting value with --unset");
    }
    if values.is_empty() && !c.unset {
        bail!(
            "`pun composer config {key}` is not built yet: Pun only writes and unsets the auth.json credentials"
        );
    }
    let Some((kind, host)) = credential(key) else {
        bail!(
            "`pun composer config {key}` is not built yet: Pun only writes and unsets the auth.json credentials ({})",
            KINDS.join(", ")
        );
    };
    if c.unset {
        edit(&auth_file, |t| auth_remove(t, kind, host))?;
        edit(&config_file, |t| config_remove(t, kind, host))?;
        return Ok(Exit::Success);
    }
    let value = value(kind, values)?;
    edit(&config_file, |t| config_remove(t, kind, host))?;
    edit(&auth_file, |t| auth_set(t, kind, host, &value))?;
    Ok(Exit::Success)
}

/// The kind and host of `key`, as `ConfigCommand` matches the auth settings; its `.+` stops at a newline.
fn credential(key: &str) -> Option<(&str, &str)> {
    let (kind, host) = key.split_once('.')?;
    let host = host.split('\n').next().unwrap_or_default();
    (KINDS.contains(&kind) && !host.is_empty()).then_some((kind, host))
}

/// The value `ConfigCommand` writes for `kind`, with its errors for the wrong number of arguments.
fn value(kind: &str, v: &[String]) -> Result<Value> {
    let pair = |a: &str, b: &str, what: &str| -> Result<Value> {
        if v.len() != 2 {
            bail!("Expected two arguments ({what}), got {}", v.len());
        }
        Ok(Value::Object(serde_json::Map::from_iter([
            (a.to_string(), v[0].clone().into()),
            (b.to_string(), v[1].clone().into()),
        ])))
    };
    Ok(match kind {
        "bitbucket-oauth" => pair(
            "consumer-key",
            "consumer-secret",
            "consumer-key, consumer-secret",
        )?,
        "gitlab-token" if v.len() == 2 => json!({"username": v[0], "token": v[1]}),
        "github-oauth" | "gitlab-oauth" | "gitlab-token" | "bearer" => {
            if v.len() != 1 {
                bail!("Too many arguments, expected only one token");
            }
            v[0].clone().into()
        }
        "http-basic" => pair("username", "password", "username, password")?,
        "custom-headers" => {
            let header = pcre2::bytes::Regex::new(r"^[^:]+:\s*.+$").expect("valid pattern");
            for h in v {
                if !header.is_match(h.as_bytes()).unwrap_or(false) {
                    bail!("Header \"{h}\" is not in \"Header-Name: Header-Value\" format");
                }
            }
            json!(v)
        }
        _ => pair("username", "token", "username, access token")?,
    })
}

/// `JsonConfigSource::manipulateJson`: edits `file`, or an empty object when it doesn't exist yet, which it then
/// creates readable by its owner only.
fn edit(
    file: &Path,
    change: impl FnOnce(&str) -> pun_packages::error::Result<String>,
) -> Result<()> {
    let exists = file.exists();
    let text = if exists {
        if std::fs::OpenOptions::new().append(true).open(file).is_err() {
            bail!("The file \"{}\" is not writable.", file.display());
        }
        std::fs::read_to_string(file)
            .with_context(|| format!("The file \"{}\" is not readable.", file.display()))?
    } else {
        "{\n}\n".to_string()
    };
    if !matches!(serde_json::from_str(&text), Ok(Value::Object(_))) {
        bail!("\"{}\" does not contain valid JSON", file.display());
    }
    let text = change(&text)?;
    if exists {
        std::fs::write(file, text)?;
    } else {
        create_private(file, &text)?;
    }
    Ok(())
}

/// Writes a file Composer creates with mode 0600, as it does auth.json and the global config.json.
fn create_private(file: &Path, text: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, text)?;
    std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

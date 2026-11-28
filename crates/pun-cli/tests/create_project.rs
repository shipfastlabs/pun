//! `pun composer create-project` against `composer create-project` 2.11.2 (the Composer the plugin host pins).
//! `fixtures/create_project.json` (written by `scripts/export-create-project-cases.py`) holds per case the packages
//! under `src/` (found through a `path` repository), the other files of the working directory, the words after
//! `composer`, and Composer's exit code and every file of the working directory afterwards (`src/` left out, Composer's
//! own files of vendor/composer by their sha256), with the executable ones. Pun must exit the same way and leave the
//! same files, byte for byte, except where Composer stops with an error of its own (exit 1): that is a run error, which
//! Pun prints in its own form with Composer's lines, in order, and exits 2. The human output is Pun's own
//! (context/plan/packages.md §3), so stdout and stderr aren't compared otherwise.

mod common;

use common::{PUN, scratch};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const FIXTURE: &str = include_str!("fixtures/create_project.json");

/// Composer's own files of vendor/composer, which the fixture holds by their sha256.
const DIGESTED: [&str; 3] = [
    "vendor/composer/ClassLoader.php",
    "vendor/composer/InstalledVersions.php",
    "vendor/composer/LICENSE",
];

/// Whether a case needs `--add-repository`, which Pun doesn't support yet (context/PLAN.md §3): it writes the
/// repository into the new composer.json with Composer's `JsonManipulator`, which `pun composer config` brings. Until
/// then a case that passes it is checked only where Composer stops before it gets there, with an error.
fn needs_add_repository(case: &Value) -> bool {
    strings(&case["args"]).any(|a| a == "--add-repository") && case.get("message").is_none()
}

/// The config.json of `COMPOSER_HOME` every case runs with: packagist.org off, so nothing goes over the network.
const HOME_CONFIG: &str = "{\n    \"repositories\": [{\"packagist.org\": false}]\n}\n";

struct Outcome {
    exit: Option<i32>,
    stdout: String,
    stderr: String,
    after: BTreeMap<String, String>,
    executable: Vec<String>,
}

fn write(base: &Path, files: &Map<String, Value>) {
    for (path, content) in files {
        let file = base.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, content.as_str().unwrap()).unwrap();
    }
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
}

fn run(case: &Value) -> Outcome {
    let name = case["name"].as_str().unwrap();
    let dir = scratch("create-project", name);
    let home = scratch("create-project-home", name);
    write(&dir, case["packages"].as_object().unwrap());
    write(&dir, case["files"].as_object().unwrap());
    for path in strings(&case["executable"]) {
        if dir.join(path).exists() {
            std::fs::set_permissions(dir.join(path), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
    }
    for d in strings(&case["dirs"]).chain(["run"]) {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::create_dir_all(home.join(".composer")).unwrap();
    std::fs::write(home.join(".composer/config.json"), HOME_CONFIG).unwrap();
    let out = common::clean_env(&mut Command::new(PUN), &["PATH"])
        .arg("composer")
        .args(strings(&case["args"]))
        .current_dir(dir.join(case["cwd"].as_str().unwrap()))
        .env("PUN_AGENT", "0")
        .env("HOME", &home)
        .env("COMPOSER_HOME", home.join(".composer"))
        .env("COMPOSER_CACHE_DIR", home.join(".cache"))
        .output()
        .unwrap();
    // The fixture writes the working directory as `{dir}`.
    let here = dir.canonicalize().unwrap().to_string_lossy().into_owned();
    let text = |bytes: &[u8]| {
        (String::from_utf8_lossy(bytes))
            .replace(&here, "{dir}")
            .replace(&*dir.to_string_lossy(), "{dir}")
    };
    let files = common::snapshot(&dir, |rel| rel == "src");
    let executable = (files.keys())
        .filter(|rel| {
            std::fs::metadata(dir.join(rel)).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        })
        .cloned()
        .collect();
    let after = (files.into_iter())
        .map(|(rel, bytes)| {
            let inside = rel.split_once('/').map_or(rel.as_str(), |(_, rest)| rest);
            let content = if DIGESTED.contains(&inside) {
                let digest = Sha256::digest(&bytes);
                digest.iter().fold(String::from("sha256:"), |mut out, b| {
                    use std::fmt::Write as _;
                    let _ = write!(out, "{b:02x}");
                    out
                })
            } else {
                text(&bytes)
            };
            (rel, content)
        })
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&home).unwrap();
    Outcome {
        exit: out.status.code(),
        stdout: text(&out.stdout),
        stderr: text(&out.stderr),
        after,
        executable,
    }
}

/// How a run differs from a Composer error: Pun must exit 2 with Composer's lines, in order, in stderr.
fn run_error_difference(lines: &[&str], got: &Outcome) -> Option<String> {
    let in_order = (lines.iter())
        .try_fold(0, |from, line| {
            got.stderr[from..]
                .find(line)
                .map(|at| from + at + line.len())
        })
        .is_some();
    (got.exit != Some(2) || !in_order).then(|| {
        format!(
            "run error, want exit 2 and these lines in stderr:\n{}\ngot exit {:?}\nstdout:\n{}\nstderr:\n{}",
            lines.join("\n"),
            got.exit,
            got.stdout,
            got.stderr
        )
    })
}

/// The files that differ between Composer's tree and Pun's: missing, extra, or with other contents.
fn files_difference(case: &Value, got: &Outcome) -> Option<String> {
    let want: BTreeMap<&str, &str> = (case["after"].as_object().unwrap().iter())
        .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
        .collect();
    let mut out = vec![];
    for (path, content) in &want {
        match got.after.get(*path) {
            None => out.push(format!("missing {path}")),
            Some(c) if c != content => {
                out.push(format!("differs {path}\n--- want\n{content}\n--- got\n{c}"));
            }
            Some(_) => {}
        }
    }
    for path in got.after.keys().filter(|p| !want.contains_key(p.as_str())) {
        out.push(format!("extra {path}"));
    }
    let want_executable: Vec<&str> = strings(&case["executable_after"]).collect();
    if got
        .executable
        .iter()
        .map(String::as_str)
        .ne(want_executable.iter().copied())
    {
        out.push(format!(
            "executable: want {want_executable:?}, got {:?}",
            got.executable
        ));
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// Every case, so one run reports every difference rather than the first.
#[test]
fn create_project_matches_composer() {
    let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    let mut failures = vec![];
    for case in cases.iter().filter(|c| !needs_add_repository(c)) {
        let got = run(case);
        let mut differences = vec![];
        if let Some(message) = case.get("message").and_then(Value::as_array) {
            let lines: Vec<&str> = message.iter().map(|l| l.as_str().unwrap()).collect();
            differences.extend(run_error_difference(&lines, &got));
        } else {
            let want = case["exit"].as_i64().and_then(|c| i32::try_from(c).ok());
            if got.exit != want {
                differences.push(format!(
                    "want exit {want:?}, got {:?}\nstdout:\n{}\nstderr:\n{}",
                    got.exit, got.stdout, got.stderr
                ));
            }
        }
        differences.extend(files_difference(case, &got));
        if !differences.is_empty() {
            failures.push(format!(
                "=== {}\n{}",
                case["name"].as_str().unwrap(),
                differences.join("\n")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ from Composer:\n\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n\n")
    );
}

/// A package from a dist archive: refused over plain HTTP under `secure-http`, and downloaded with
/// `--no-secure-http` (here from a port nothing listens on, so the download fails); and a package without a dist
/// archive, which Pun can't install from its source. The repositories are the global config's, as without
/// `--repository` Composer looks there (and in packagist.org, which is off).
#[test]
fn create_project_from_a_dist_archive() {
    let dir = scratch("create-project", "dist");
    let home = dir.join(".composer");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.json"),
        r#"{"repositories": [{"packagist.org": false}, {"type": "package", "package": [
            {"name": "acme/zipped", "version": "1.0.0", "dist": {"type": "zip", "url": "http://127.0.0.1:9/z.zip"}},
            {"name": "acme/bare", "version": "1.0.0"}
        ]}]}"#,
    )
    .unwrap();
    let pun = |args: &[&str]| {
        let out = common::clean_env(&mut Command::new(PUN), &["PATH"])
            .args(["composer", "create-project"])
            .args(args)
            .current_dir(&dir)
            .env("PUN_AGENT", "0")
            .env("HOME", &dir)
            .env("COMPOSER_HOME", &home)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (code, err) = pun(&["acme/zipped", "a"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("Your configuration does not allow connections to http://127.0.0.1:9/z.zip"),
        "{err}"
    );
    let (code, err) = pun(&["acme/zipped", "b", "--no-secure-http"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("127.0.0.1:9") && !err.contains("does not allow connections"),
        "{err}"
    );
    let (code, err) = pun(&["acme/bare", "c"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains(
            "acme/bare 1.0.0 has no dist archive, and installing from source isn't supported yet"
        ),
        "{err}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

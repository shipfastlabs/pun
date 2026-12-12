//! Orchestra Testbench's `testbench.yaml`. When a package is analysed from its own root, Larastan's
//! ApplicationResolver boots the Testbench skeleton with the `providers` and the `env` the file lists
//! (Config::loadFromYaml()).

use std::path::{Path, PathBuf};

/// The package whose Testbench skeleton (`<package>/vendor/orchestra/testbench-core/laravel`) Larastan boots.
fn package(root: &Path) -> Option<&Path> {
    if root.ends_with("vendor/orchestra/testbench-core/laravel") {
        root.ancestors().nth(4)
    } else {
        None
    }
}

/// The app's `vendor` directory. The Testbench skeleton's is the package's own: Larastan's ApplicationResolver links
/// `<skeleton>/vendor` to it before it boots (createSymlinkToVendorPath()), so the link need not exist yet.
pub(crate) fn vendor(root: &Path) -> PathBuf {
    package(root).map_or_else(|| root.join("vendor"), |package| package.join("vendor"))
}

/// A scalar of the block or flow sequence: quoted as YAML quotes it, or plain up to a comment.
fn scalar(text: &str) -> String {
    let text = text.trim();
    if let Some(inner) = text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')) {
        return inner.replace("''", "'");
    }
    if let Some(inner) = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        return inner.replace("\\\\", "\\").replace("\\\"", "\"");
    }
    text.split(" #").next().unwrap_or(text).trim().to_string()
}

/// The items of the top-level sequence `key` in the first of `testbench.yaml`, `testbench.yaml.example` and
/// `testbench.yaml.dist`, written as a block (`- item` lines) or a flow sequence (`[a, b]`).
fn sequence(package: &Path, key: &str) -> Vec<String> {
    let Some(text) = [
        "testbench.yaml",
        "testbench.yaml.example",
        "testbench.yaml.dist",
    ]
    .iter()
    .find_map(|name| std::fs::read_to_string(package.join(name)).ok()) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line
            .strip_prefix(key)
            .and_then(|r| r.trim_start().strip_prefix(':'))
        else {
            continue;
        };
        let rest = scalar(rest);
        if let Some(flow) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            items.extend(flow.split(',').map(scalar).filter(|s| !s.is_empty()));
            continue;
        }
        for line in lines.by_ref() {
            let item = line.trim_start();
            if item.is_empty() || item.starts_with('#') {
                continue;
            }
            match item.strip_prefix('-') {
                Some(value) => items.push(scalar(value)),
                None => break,
            }
        }
        break;
    }
    items
}

/// The files of the service providers `testbench.yaml` registers, found through the package's PSR-4 autoload.
pub(crate) fn providers(root: &Path) -> Vec<PathBuf> {
    let Some(package) = package(root) else {
        return Vec::new();
    };
    let Some(composer) = std::fs::read(package.join("composer.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for provider in sequence(package, "providers") {
        for autoload in ["autoload", "autoload-dev"] {
            if let Some(psr4) = composer[autoload]["psr-4"].as_object() {
                files.extend(super::macros::psr4_files(psr4, package, &provider));
            }
        }
    }
    files
}

/// The `env` lines of `testbench.yaml` (`AUTH_MODEL='App\User'`), which Testbench's LoadEnvironmentVariablesFromArray
/// sets before the skeleton's config files read them.
pub(crate) fn env(root: &Path) -> Vec<String> {
    package(root).map_or_else(Vec::new, |package| sequence(package, "env"))
}

//! The environment variables and config keys Composer reads, and how it writes composer.json and composer.lock. Each
//! expectation is what Composer 2.11.2 did on the same project (the fixture project, copied).

mod common;

use common::pty::{pun, pun_with};
use common::read;
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    let d = common::scratch("composer-env", name);
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../pun-packages/tests/fixtures/project/.");
    let copied = std::process::Command::new("cp")
        .arg("-R")
        .arg(source)
        .arg(&d)
        .status()
        .unwrap();
    assert!(copied.success());
    d
}

/// composer.json with `edit` applied to its JSON.
fn edit(d: &Path, file: &str, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut json: serde_json::Value = serde_json::from_str(&read(d, file)).unwrap();
    edit(&mut json);
    let text = serde_json::to_string_pretty(&json).unwrap();
    std::fs::write(d.join(file), format!("{text}\n")).unwrap();
}

fn ok(out: &(String, String, Option<i32>)) {
    assert_eq!(out.2, Some(0), "{}{}", out.0, out.1);
}

/// `COMPOSER` names composer.json and, after it, the lock (`other.json`, `other.lock`).
#[test]
fn composer_names_the_manifest_and_its_lock() {
    let d = fixture("composer-file");
    std::fs::rename(d.join("composer.json"), d.join("other.json")).unwrap();
    std::fs::rename(d.join("composer.lock"), d.join("other.lock")).unwrap();
    let (_, err, code) = pun(&d, &["install"]);
    assert_eq!(code, Some(2), "{err}");
    let env = [("COMPOSER", "other.json")];
    ok(&pun_with(&d, &["install"], &env));
    assert!(d.join("vendor/acme/lib").exists());
    ok(&pun_with(&d, &["require", "acme/lib:^1.0"], &env));
    assert!(read(&d, "other.json").contains("\"acme/lib\": \"^1.0\""));
    assert!(
        read(&d, "other.lock").contains("\"content-hash\": \"1e572ba844c33f42845ba4962bc2ef65\"")
    );
    assert!(!d.join("composer.json").exists() && !d.join("composer.lock").exists());
}

/// `COMPOSER_NO_DEV`, `COMPOSER_VENDOR_DIR`, `COMPOSER_BIN_DIR` and `COMPOSER_MIRROR_PATH_REPOS` on install.
#[test]
fn install_reads_composers_variables() {
    let d = fixture("install-env");
    ok(&pun_with(&d, &["install"], &[("COMPOSER_NO_DEV", "1")]));
    assert!(d.join("vendor/acme/lib").exists());
    assert!(!d.join("vendor/acme/tools").exists());
    ok(&pun_with(&d, &["install"], &[("COMPOSER_NO_DEV", "0")]));
    assert!(d.join("vendor/acme/tools").exists());
    assert!(
        d.join("vendor/acme/lib")
            .symlink_metadata()
            .unwrap()
            .is_symlink()
    );

    let d = fixture("dirs-env");
    let env = [
        ("COMPOSER_VENDOR_DIR", "lib"),
        ("COMPOSER_BIN_DIR", "tools"),
        ("COMPOSER_MIRROR_PATH_REPOS", "1"),
    ];
    ok(&pun_with(&d, &["install"], &env));
    assert!(!d.join("vendor").exists());
    assert!(d.join("lib/autoload.php").exists() && d.join("tools/lib").exists());
    let lib = d.join("lib/acme/lib").symlink_metadata().unwrap();
    assert!(lib.is_dir(), "a mirror, not a link");
}

/// The resolver options' variables: `COMPOSER_PREFER_LOWEST` writes the lock `--prefer-lowest` writes, and
/// `COMPOSER_IGNORE_PLATFORM_REQ(S)` leave a requirement out.
#[test]
fn update_reads_composers_variables() {
    let d = common::scratch("composer-env", "lowest");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/update");
    std::fs::copy(
        fixtures.join("flags.composer.json"),
        d.join("composer.json"),
    )
    .unwrap();
    ok(&pun_with(
        &d,
        &["update", "--no-install"],
        &[("COMPOSER_PREFER_LOWEST", "1")],
    ));
    let lowest = std::fs::read_to_string(fixtures.join("flags-lowest.composer.lock")).unwrap();
    assert_eq!(read(&d, "composer.lock"), lowest);
    ok(&pun_with(
        &d,
        &["update", "--no-install"],
        &[("COMPOSER_PREFER_LOWEST", "0")],
    ));
    assert_ne!(read(&d, "composer.lock"), lowest);

    let d = fixture("platform-env");
    std::fs::remove_file(d.join("composer.lock")).unwrap();
    edit(&d, "composer.json", |j| j["require"]["php"] = ">=99".into());
    let (_, err, code) = pun(&d, &["update", "--no-install"]);
    assert_eq!(code, Some(2), "{err}");
    ok(&pun_with(
        &d,
        &["update", "--no-install"],
        &[("COMPOSER_IGNORE_PLATFORM_REQ", "php")],
    ));
    std::fs::remove_file(d.join("composer.lock")).unwrap();
    ok(&pun_with(
        &d,
        &["update", "--no-install"],
        &[("COMPOSER_IGNORE_PLATFORM_REQS", "1")],
    ));
}

/// `COMPOSER_ROOT_VERSION` versions the root, so a package requiring what the root replaces at `self.version`
/// resolves and installs.
#[test]
fn root_version_from_the_environment() {
    let d = fixture("root-version");
    std::fs::remove_file(d.join("composer.lock")).unwrap();
    std::fs::create_dir_all(d.join("packages/needs")).unwrap();
    std::fs::write(
        d.join("packages/needs/composer.json"),
        r#"{"name": "acme/needs", "version": "1.0.0", "require": {"acme/part": "^13.0"}}"#,
    )
    .unwrap();
    edit(&d, "composer.json", |j| {
        j["replace"] = serde_json::json!({"acme/part": "self.version"});
        j["require"]["acme/needs"] = "*".into();
    });
    let (_, err, code) = pun(&d, &["update"]);
    assert_eq!(code, Some(2), "{err}");
    let env = [("COMPOSER_ROOT_VERSION", "13.99.0")];
    ok(&pun_with(&d, &["update"], &env));
    std::fs::remove_dir_all(d.join("vendor")).unwrap();
    ok(&pun_with(&d, &["install"], &env));
    let installed = read(&d, "vendor/composer/installed.php");
    assert!(
        installed.contains("        'acme/part' => array(\n            'dev_requirement' => false,\n            'replaced' => array(\n                0 => '13.99.0',\n            ),\n        ),\n"),
        "{installed}"
    );
    let (_, err, code) = pun(&d, &["install"]);
    assert_eq!(
        code,
        Some(2),
        "without the version the lock can't be installed: {err}"
    );
}

/// The environment scripts get: `PHP_BINARY` the resolved interpreter, `COMPOSER_BINARY` the resolved `composer`
/// on the PATH (when there is one), `SHELL_VERBOSITY` 0; `COMPOSER_SKIP_SCRIPTS` skips an event's scripts.
#[test]
fn script_environment_matches_composer() {
    let d = fixture("scripts-env");
    edit(&d, "composer.json", |j| {
        j["scripts"] = serde_json::json!({
            "post-install-cmd": "printf '%s|%s|%s' \"$PHP_BINARY\" \"$COMPOSER_BINARY\" \"$SHELL_VERBOSITY\" > env.txt",
            "post-update-cmd": "touch updated.txt",
        });
    });
    ok(&pun(&d, &["install"]));
    let resolved = |name: &str| {
        let path = std::env::var("PATH").unwrap_or_default();
        (std::env::split_paths(&path).map(|p| p.join(name)))
            .find(|p| p.is_file())
            .map_or_else(String::new, |p| {
                p.canonicalize().unwrap().display().to_string()
            })
    };
    assert_eq!(
        read(&d, "env.txt"),
        format!("{}|{}|0", resolved("php"), resolved("composer"))
    );
    std::fs::remove_file(d.join("env.txt")).unwrap();
    let skip = [("COMPOSER_SKIP_SCRIPTS", "post-update-cmd, post-install-cmd")];
    ok(&pun_with(&d, &["update"], &skip));
    assert!(!d.join("updated.txt").exists());
    ok(&pun(&d, &["update"]));
    assert!(d.join("updated.txt").exists());
}

/// `Locker::setLockData`: an update that changes nothing leaves composer.lock alone (inode and mtime); one that
/// changes it writes it.
#[test]
fn an_unchanged_lock_is_not_written() {
    let d = fixture("lock-unchanged");
    ok(&pun(&d, &["install"]));
    let stamp = |d: &Path| {
        let m = std::fs::metadata(d.join("composer.lock")).unwrap();
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(&m);
        // Windows has no inode in stable Rust; the modification time alone tells a rewrite.
        #[cfg(not(unix))]
        let inode = 0;
        (inode, m.modified().unwrap())
    };
    let before = stamp(&d);
    std::thread::sleep(std::time::Duration::from_millis(20));
    ok(&pun(&d, &["update"]));
    assert_eq!(stamp(&d), before);
    ok(&pun(&d, &["require", "acme/lib:^1.0"]));
    assert_ne!(stamp(&d), before);
}

/// `config.lock: false`: no lock is written or read (Composer's `update-without-lock` fixture).
#[test]
fn lock_false_writes_no_lock() {
    let d = fixture("lock-false");
    std::fs::remove_file(d.join("composer.lock")).unwrap();
    edit(&d, "composer.json", |j| j["config"]["lock"] = false.into());
    ok(&pun(&d, &["update"]));
    assert!(!d.join("composer.lock").exists());
    assert!(d.join("vendor/acme/lib").exists());
    // A lock left from before is ignored: install resolves again instead of installing it.
    std::fs::write(d.join("composer.lock"), "not json").unwrap();
    ok(&pun(&d, &["install"]));
    assert_eq!(read(&d, "composer.lock"), "not json");
}

/// `config.bump-after-update`: after an update that installs packages, their requirements are raised to the locked
/// versions and the lock's content-hash follows; an update that changes no package bumps nothing.
#[test]
fn bump_after_update_matches_composer() {
    let d = fixture("bump");
    let original = read(&d, "composer.json");
    ok(&pun(&d, &["update"]));
    assert_eq!(
        read(&d, "composer.json"),
        original,
        "without the key, nothing is bumped"
    );
    edit(&d, "composer.json", |j| {
        j["config"]["bump-after-update"] = true.into();
    });
    let unbumped = read(&d, "composer.json");
    ok(&pun(&d, &["update"]));
    assert_eq!(read(&d, "composer.json"), unbumped, "nothing was updated");
    std::fs::remove_file(d.join("composer.lock")).unwrap();
    ok(&pun(&d, &["update"]));
    let manifest = read(&d, "composer.json");
    assert!(
        manifest.contains("\"acme/lib\": \"^1.2\"")
            && manifest.contains("\"acme/tools\": \"^0.3.1\""),
        "{manifest}"
    );
    assert!(
        read(&d, "composer.lock")
            .contains("\"content-hash\": \"6e5ab6c6ec03402cc4f4d489ae61e354\"")
    );
}

/// `Filesystem::safeFilePutContents`: composer.json is written through a symbolic link and keeps its mode.
// Unix modes.
#[cfg(unix)]
#[test]
fn composer_json_is_written_through_a_link_with_its_mode() {
    let d = fixture("json-link");
    std::fs::create_dir(d.join("real")).unwrap();
    std::fs::rename(d.join("composer.json"), d.join("real/composer.json")).unwrap();
    common::symlink("real/composer.json", d.join("composer.json")).unwrap();
    let real = d.join("real/composer.json");
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
    ok(&pun(&d, &["remove", "acme/tools", "--dev"]));
    assert!(
        d.join("composer.json")
            .symlink_metadata()
            .unwrap()
            .is_symlink()
    );
    assert!(!read(&d, "real/composer.json").contains("acme/tools"));
    assert_eq!(std::fs::metadata(&real).unwrap().mode() & 0o777, 0o640);
}

use super::*;

const SHARED: &str = "vendor/acme/standards/pun.toml";

/// The error of loading `d`, with `d`'s path cut from it.
fn error_in(d: &Path) -> String {
    err(d, Options::default()).replace(&format!("{}/", d.display()), "")
}

#[test]
fn project_keys_win_and_tables_merge() {
    let d = dir(&[
        (
            SHARED,
            "[files]\nexclude = [\"build\"]\n[format]\npreset = \"empty\"\nexclude = [\"gen\"]\n[format.rules]\n\"strings/single-quote\" = true\n[lint.rules]\n\"style/require-final-class\" = \"error\"\n\"style/no-alias-function\" = { level = \"warn\", sets = [\"@internal\"] }\n[analyse]\npreset = \"basic\"\npaths = [\"src\"]\nbaseline = \"phpstan-baseline.toml\"\nbootstrap = [\"tests/bootstrap.php\"]\n",
        ),
        (
            "pun.toml",
            "extends = \"vendor/acme/standards/pun.toml\"\n\n[lint.rules]\n\"style/no-alias-function\" = { fix = \"off\" }\n\"types/no-loose-comparison\" = \"warn\"\n\n[analyse]\npaths = [\"app\"]\n",
        ),
    ]);
    let c = load(&d, &Options::default()).unwrap();
    assert_eq!(c.sources, vec![d.join("pun.toml"), d.join(SHARED)]);
    assert_eq!(c.pun_toml(), Some(d.join("pun.toml").as_path()));
    let v = c.show();
    assert_eq!(
        v["lint"]["rules"],
        json!({
            "style/no-alias-function": {"level": "warn", "fix": "off", "sets": ["@internal"]},
            "style/require-final-class": "error",
            "types/no-loose-comparison": "warn",
        })
    );
    assert_eq!(
        (&v["format"]["preset"], &v["format"]["rules"]),
        (&json!("empty"), &json!({"strings/single-quote": true}))
    );
    // The shared file's paths stay as written: they name files of the project, not of vendor/acme/standards.
    assert_eq!(c.finder.exclude, ["build", "gen"]);
    assert_eq!(
        (&*c.analyse.paths, c.analyse.baseline.as_deref()),
        (&["app".to_string()][..], Some("phpstan-baseline.toml"))
    );
    assert_eq!(c.analyse.bootstrap, ["tests/bootstrap.php"]);
    assert_eq!(v["analyse"]["preset"], "basic");
}

#[test]
fn arrays_are_replaced() {
    let d = dir(&[
        (
            "shared.toml",
            "[files]\nexclude = [\"build\"]\n[[lint.overrides]]\nfiles = [\"tests/**\"]\nrules = { \"style/require-final-class\" = \"off\" }\n[[analyse.ignore]]\nrule = \"undefined/method\"\n",
        ),
        (
            "pun.toml",
            "extends = \"shared.toml\"\n[files]\nexclude = [\"cache\"]\n[[lint.overrides]]\nfiles = [\"database/**\"]\nrules = { \"types/no-loose-comparison\" = \"off\" }\n",
        ),
    ]);
    let c = load(&d, &Options::default()).unwrap();
    assert_eq!(c.files.exclude, ["cache"]);
    assert_eq!(
        c.show()["lint"]["overrides"],
        json!([{"files": ["database/**"], "rules": {"types/no-loose-comparison": "off"}}])
    );
    // A key only the shared file sets is kept whole.
    assert_eq!(c.analyse.ignore.len(), 1);
}

#[test]
fn chain_is_relative_to_each_file() {
    let d = dir(&[
        (
            "standards/base.toml",
            "[format]\npreset = \"empty\"\n[lint.rules]\n\"style/require-final-class\" = \"error\"\n\"types/no-loose-comparison\" = \"error\"\n",
        ),
        (
            "standards/laravel/pun.toml",
            "extends = \"../base.toml\"\n[lint.rules]\n\"types/no-loose-comparison\" = \"warn\"\n",
        ),
        (
            "app/pun.toml",
            "extends = \"../standards/laravel/pun.toml\"\n[lint.rules]\n\"style/require-final-class\" = \"off\"\n",
        ),
    ]);
    let o = Options {
        config: Some("app/pun.toml".into()),
        ..Default::default()
    };
    let c = load(&d, &o).unwrap();
    assert_eq!(&*c.preset, "empty");
    assert_eq!(
        c.show()["lint"]["rules"],
        // `style/require-final-class` is off in the project, so it is gone; the base turned it on.
        json!({"types/no-loose-comparison": "warn"})
    );
    assert_eq!(
        c.sources,
        vec![
            d.join("app/pun.toml"),
            d.join("app/../standards/laravel/pun.toml"),
            d.join("app/../standards/laravel/../base.toml"),
        ]
    );
}

#[test]
fn errors() {
    let e = |files: &[(&str, &str)]| error_in(&dir(files));
    assert_eq!(
        e(&[("pun.toml", "extends = \"vendor/acme/standards/pun.toml\"\n")]),
        "pun.toml: extends = \"vendor/acme/standards/pun.toml\": can't read vendor/acme/standards/pun.toml: No such file or directory (os error 2)"
    );
    assert_eq!(
        e(&[("pun.toml", "extends = [\"a.toml\"]\n")]),
        "pun.toml: extends: expected the path of a shared pun.toml as a string"
    );
    assert_eq!(
        e(&[("pun.toml", "extends = \"pun.toml\"\n")]),
        "extends cycle: pun.toml -> pun.toml"
    );
    assert_eq!(
        e(&[
            ("pun.toml", "extends = \"a/a.toml\"\n"),
            ("a/a.toml", "extends = \"../b.toml\"\n"),
            ("b.toml", "extends = \"a/a.toml\"\n"),
        ]),
        "extends cycle: a/a.toml -> a/../b.toml -> a/../a/a.toml"
    );
    assert_eq!(
        e(&[
            ("pun.toml", "extends = \"shared.toml\"\n"),
            ("shared.toml", "[format\n"),
        ])
        .lines()
        .next()
        .unwrap(),
        "invalid shared.toml: TOML parse error at line 1, column 8"
    );
    assert_eq!(
        e(&[
            ("pun.toml", "extends = \"shared.toml\"\n"),
            ("shared.toml", "[require]\nphp = \"^8.4\"\n"),
        ]),
        "shared.toml: [require] belongs in composer.json: Pun reads the dependencies from composer.json and composer.lock, and pun.toml holds only Pun's own settings"
    );
    let unknown = e(&[
        ("pun.toml", "extends = \"shared.toml\"\n"),
        ("shared.toml", "[lint]\nexclud = [\"build\"]\n"),
    ]);
    assert!(
        unknown.starts_with("invalid shared.toml: ") && unknown.contains("unknown field `exclud`"),
        "{unknown}"
    );
    // `extends` is a top-level key only: in a section or an override it is unknown, as any other misplaced key.
    for toml in [
        "[lint]\nextends = \"shared.toml\"\n",
        "[[lint.overrides]]\nfiles = [\"tests/**\"]\nextends = \"shared.toml\"\n",
    ] {
        let msg = e(&[("pun.toml", toml), ("shared.toml", "")]);
        assert!(
            msg.starts_with("invalid pun.toml: ") && msg.contains("unknown field `extends`"),
            "{msg}"
        );
    }
}

#[test]
fn a_workspace_member_extends_the_root() {
    let d = dir(&[
        (
            "pun.toml",
            "[workspace]\nmembers = [\"packages/*\"]\n\n[format]\npreset = \"empty\"\n",
        ),
        (
            "packages/billing/pun.toml",
            "extends = \"../../pun.toml\"\n",
        ),
    ]);
    let c = load(&d.join("packages/billing"), &Options::default()).unwrap();
    assert_eq!(&*c.preset, "empty");
}

#[test]
fn the_project_turns_off_a_rule_the_shared_chain_names_with_another_spelling() {
    let d = dir(&[
        (
            "base.toml",
            "[lint.rules]\n\"style/require-final-class\" = \"error\"\n",
        ),
        (
            "middle.toml",
            "extends = \"base.toml\"\n[lint.rules]\n\"lint/style/require-final-class\" = \"warn\"\n",
        ),
        (
            "pun.toml",
            "extends = \"middle.toml\"\n[lint.rules]\n\"style/require-final-class\" = \"off\"\n",
        ),
    ]);
    let c = load(&d, &Options::default()).unwrap();
    assert_eq!(c.show()["lint"]["rules"], json!({}));
}

#[test]
fn pun_toml_is_the_project_file_when_config_has_another_extension() {
    let d = dir(&[
        ("shared.toml", "[format]\npreset = \"empty\"\n"),
        ("project.conf", "extends = \"shared.toml\"\n"),
    ]);
    let o = Options {
        config: Some("project.conf".into()),
        ..Default::default()
    };
    let c = load(&d, &o).unwrap();
    assert_eq!(c.pun_toml(), Some(d.join("project.conf").as_path()));
}

#[test]
fn a_lint_level_alone_merges_with_a_table_of_options() {
    let lint = |shared: &str, project: &str| {
        let d = dir(&[
            ("shared.toml", &format!("[lint.rules]\n{shared}\n")),
            (
                "pun.toml",
                &format!("extends = \"shared.toml\"\n[lint.rules]\n{project}\n"),
            ),
        ]);
        load(&d, &Options::default()).unwrap().show()["lint"]["rules"].clone()
    };
    // The project turns off only the fix: the shared level stays.
    assert_eq!(
        lint(
            "\"style/no-alias-function\" = \"warn\"",
            "\"style/no-alias-function\" = { fix = \"off\" }"
        ),
        json!({"style/no-alias-function": {"level": "warn", "fix": "off"}})
    );
    // The project changes only the level: the shared options stay.
    assert_eq!(
        lint(
            "\"style/no-alias-function\" = { level = \"warn\", fix = \"off\", sets = [\"@internal\"] }",
            "\"lint/style/no-alias-function\" = \"error\""
        ),
        json!({"style/no-alias-function": {"fix": "off", "sets": ["@internal"]}})
    );
    // A table without a level keeps the shared one, `off` included.
    assert_eq!(
        lint(
            "\"style/no-alias-function\" = \"off\"",
            "\"style/no-alias-function\" = { fix = \"off\" }"
        ),
        json!({})
    );
}

#[test]
fn analyse_prefixed_group_stays_an_error() {
    let d = dir(&[
        ("shared.toml", "[analyse.rules]\nundefined = \"off\"\n"),
        (
            "pun.toml",
            "extends = \"shared.toml\"\n[analyse.rules]\n\"analyse/undefined\" = \"on\"\n",
        ),
    ]);
    assert_eq!(
        error_in(&d),
        "pun.toml: `analyse/undefined` is not an analyse rule"
    );
}

#[test]
fn doubled_command_prefix_stays_an_error() {
    let d = dir(&[
        (
            "shared.toml",
            "[lint.rules]\n\"style/require-final-class\" = \"warn\"\n",
        ),
        (
            "pun.toml",
            "extends = \"shared.toml\"\n[lint.rules]\n\"lint/lint/style/require-final-class\" = \"off\"\n",
        ),
    ]);
    assert_eq!(
        error_in(&d),
        "pun.toml: `lint/lint/style/require-final-class` is not a lint rule"
    );
}

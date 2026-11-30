# Contributing to Pun

Thank you for helping. This guide is for contributors who work from a fork and send pull requests.
[AGENTS.md](AGENTS.md) describes the maintainer's own agent workflow (work on `main`, no pull requests); its
architecture, checks and test rules apply to you too, but its "How work runs", "Commits" author line and "Releases"
sections do not.

## Find something to work on

- Open [issues](https://github.com/shipfastlabs/pun/issues), especially bug reports with a reproduction.
- `context/PLAN.md` §0 lists the current priorities and §3 the build order. Rows marked `needs Pushpak` wait on a
  maintainer decision, so skip them.
- Before starting a feature or a large change, comment on the issue (or open one) so the maintainer can agree on
  the approach.
- Check the open pull requests first, so you don't duplicate one.

## Set up

You need:

- Rust 1.100 or later (`rust-version` in `Cargo.toml`): `rustup update stable`
- PHP 8.5 and Composer on your `PATH`. The tests compare Pun with the real tools, which run on the system PHP, with
  no Docker.
- [cargo-nextest](https://nexte.st), which CI uses: `cargo install cargo-nextest --locked`
- git and, optionally, the [GitHub CLI](https://cli.github.com)

Then:

```sh
# Fork shipfastlabs/pun on GitHub, then:
git clone git@github.com:<you>/pun.git
cd pun
git remote add upstream https://github.com/shipfastlabs/pun.git

# Install the pinned upstream tools (Pint, PHP-CS-Fixer, Rector, PHPStan, Composer) into .oracle/
scripts/oracle.sh

# Check out the acceptance corpus project
scripts/corpus.sh pinkary

# Build
cargo build -p punphp
target/debug/pun --version
```

Read `context/PLAN.md` (§0 first), then the plan for the part you touch under `context/plan/`, then the
"Architecture" section of AGENTS.md.

## Make a change

1. Sync and branch from the latest `main`:

   ```sh
   git fetch upstream
   git checkout main && git merge --ff-only upstream/main
   git checkout -b fix/<issue>-<short-name>
   ```

2. **Match the upstream tool.** Pun's machine formats, messages and exit codes must match the pinned tool (Pint,
   PHP-CS-Fixer, Rector, PHPStan or Larastan). If you are unsure what upstream does, run it:

   - Pint: `php .oracle/pint/builds/pint`
   - PHP-CS-Fixer: `.oracle/php-cs-fixer`
   - PHPStan: `.oracle/phpstan`

   Port upstream code function by function.

3. **Write tests that come from the oracle.** Take each expected value from somewhere other than the code under
   test: an upstream fixture, the real tool's output, or a value you derived by hand. Never paste Pun's own output as
   the expectation. A test must fail on a plausible wrong implementation (AGENTS.md "Tests" lists what does not
   count).

4. **Keep 100% line coverage.** `scripts/coverage.sh punphp-<crate>` reports it. Delete lines no test can reach.

5. If the change alters a flag, a rule or user-facing behavior, update the matching page under
   `docs/content/docs/`.

## Run the checks

Run them cheapest first, and build only the crates you changed. Package `punphp-<x>` lives in `crates/pun-<x>`.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p punphp-<x>
cargo test -p punphp-fixers <substring>          # one fixer
cargo nextest run -p punphp-analyse              # analyse work
cargo build -p punphp -p punphp-harness
target/debug/pun-harness format --corpus pinkary --diffs 5   # format and fixer work
scripts/cli-parity.sh "ARGS"...                  # CLI output against Pint
scripts/coverage.sh punphp-<x>
```

`punphp-analyse`'s tests are slow (several minutes to build and run). While you iterate, leave out the two slowest
groups:

```sh
cargo nextest run -p punphp-analyse -E 'not test(/^(levels|rules)::/)'
```

A new test file in `crates/pun-analyse/tests/` needs a `mod` line in `tests/main.rs`.

## Commit

Write each commit as a [Conventional Commit](https://www.conventionalcommits.org): `type(scope): subject`, with a
lowercase subject and no trailing period. The types are feat, fix, docs, chore, test, perf, refactor, ci, style and
build. The scope is usually the part you changed, for example `fix(analyse): ...` or `fix(migrate): ...`.

## Open the pull request

1. Push your branch to your fork: `git push -u origin fix/<issue>-<short-name>`
2. Open a pull request against `shipfastlabs/pun:main`.
3. In the description, link the issue (`Fixes #123`), explain the cause, and show the upstream tool's output that
   proves parity.
4. Make sure CI passes. If `main` moves on, rebase onto `upstream/main`.

## Security

Report vulnerabilities through the [security policy](https://github.com/shipfastlabs/pun/security/policy), not in
a public issue.

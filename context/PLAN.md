# Pun plan

This file records where Pun stands. It explains how this folder works and holds every decision, the build order with
each step's status, and the open questions. It does not list finished work; `git log` has that.

## 0. Resume here

One lead agent works on `main` and spawns subagents in worktrees for independent slices (AGENTS.md "How work runs").

- **Counts.** These rules are not yet `ported = true` in mapping.toml. One lint rule is pending,
  `laravel/prefer-pivot-class` (§3 Foundations). Six analyse rules are pending: `classes/invalid-new`,
  `debug/dump-native-type`, `debug/dump-scope`, `types/return-by-ref-finally`, `undefined/compact-variable` and
  `undefined/variable`. Ported rules keep their parity gaps in the test gap lists
  (`crates/pun-analyse/tests/fixtures/**/gaps*.txt` and the `GAPS` constants in the tests).
- **Red.** The Coverage workflow is red. It runs only on request (`gh workflow run coverage.yml`), and four crates are
  under 100% (reports/COVERAGE.md).
- **Priorities, in order.** (1) Release tags reach Packagist (§3 Step 5). (2) Finish analyse level 0 and levels 1-10.
  (3) Port the 17 new lint rules. (4) Run `pun check` in one pass. (5) Do the perf rounds.
- **Waiting on Pushpak.** The `needs Pushpak` rows in §3 wait for Pushpak's decision.

## 1. This folder

| Path | What it is | Edit when |
| --- | --- | --- |
| PLAN.md (this file) | It holds the decisions (§2), the build order and status (§3), and the open questions (§4). | Edit it when a decision, a step's status or the order changes. |
| [plan/](plan/) | It holds one plan per part. Each plan has the design, a Build list that gives each item's "done when", and its Decisions. The plans are [commands](plan/commands.md), [config](plan/config.md), [rules](plan/rules.md), [output](plan/output.md), [format](plan/format.md), [lint](plan/lint.md), [analyse](plan/analyse.md), [migrate](plan/migrate.md), [init](plan/init.md), [docs](plan/docs.md), [packages](plan/packages.md), [extensions](plan/extensions.md) and [foundations](plan/foundations.md). Foundations covers CI, pun-harness, the release and later work. | Edit a plan when its part changes. |
| [reference/](reference/) | [oracle.md](reference/oracle.md) lists the pinned upstream tools and the exporters. [tokens.md](reference/tokens.md) describes the pun-tokens API. [mago-extras.md](reference/mago-extras.md) lists the rules taken from Mago. [analyse-behaviour.md](reference/analyse-behaviour.md) and [lint-behaviour.md](reference/lint-behaviour.md) hold implementation notes. | Edit a file when the thing it describes changes. |
| [reports/](reports/) | `pun-harness` generates [scoreboard.md](reports/scoreboard.md), and `scripts/coverage.sh` generates [COVERAGE.md](reports/COVERAGE.md). | Regenerate a report when its input changes, and write its notes by hand. |

Rules for this folder:
- One fact lives in one place. A decision is one line in §2, and the linked plan file holds its detail and reasons.
- When a decision changes, edit its line and date it. Never add a second line that contradicts it.
- Set a §3 row to `doing` before you start it. Delete the row when the work lands, and keep no "done" list.
- Keep §0 current: the counts, what is red, and the next priorities.

## 2. Decisions

Pushpak made every decision below unless it is marked "assistant's call". A decision is dated 2026-10-17 unless it
gives another date. Code cites some decisions by their date.

### Product

- **Home and licence.** The code is at github.com/shipfastlabs/pun. It is public and MIT-licensed (LICENSE,
  licenses/THIRD_PARTY_NOTICES.md). The docs site is https://punphp.com.
- **Positioning.** Pun is to PHP what Bun is to JavaScript. It is one native binary that formats, lints and analyses
  PHP and installs Composer packages. Each command gives the same answers as the tools it replaces: Pint and
  PHP-CS-Fixer, Rector, PHPStan and Larastan, and Composer. A project can therefore switch one command at a time. Pun
  puts Laravel first and supports only PHP 8.3 and later.
- **1.0 ships everything at once.** 0.x releases come first. The site presents 1.0 only when `pun format`,
  `pun analyse`, `pun lint` and `pun migrate` all meet the 1.0 bar. Publishing needs Pushpak's go.
- **The 1.0 bar.** Every lint rule in mapping.toml is native, and every PHPStan core rule is native. Larastan is built
  in with seven improvements: typed config, routes, views, translations, env keys, Inertia pages and fresh model data.
  deprecation-rules and strict-rules are plain rules. Speed and memory come first in every command.
- **Shipping** (2026-11-14, plan/foundations.md §4). Pun ships as the Composer package `shipfastlabs/pun` and through
  `curl -fsSL https://punphp.com/install | sh`. The package is the root `composer.json` and the shim `composer/bin/pun`,
  which downloads the platform's release archive, checks its SHA-256 and runs it. The archives carry GitHub build
  attestations. Pun publishes no crate, npm package or Homebrew tap (`publish = false` in every crate).
- **Package manager** (2026-11-15, plan/packages.md). composer.json and composer.lock hold the dependencies. pun.toml
  holds only `[workspace]` and Pun's own settings. `pun migrate` leaves composer.json and composer.lock alone.
- **No published benchmarks** (Pushpak, 2026-11-23). The docs, README and homepage say Pun is fast, with no figures
  and no comparisons. `scripts/bench.py` stays internal, and so does `scripts/lint-vs-rector.py`, which reuses its
  setup. We do not record or publish their results.
- **Brand.** The brand is "Sticker Pop", the sprinting elephant in sneakers. Text uses Fredoka and code uses Martian
  Mono (docs/design/).

### Commands (plan/commands.md)

- **One job each.** `pun format` changes how the code looks. It never changes behaviour or deletes code.
  `pun lint [--fix]` finds a better way to write the code, with Rector's rules, PHP-CS-Fixer's risky fixers, Mago's
  lint rules and version upgrades. `pun analyse` (or `analyze`) reports whether the code is wrong, as PHPStan and
  Larastan do, and never edits. `pun check [--fix]` runs lint fixes, format and analyse in one pass. It is the command
  for CI and agents.
- **Placement** (plan/rules.md §1). A rule that changes only layout is format. Any other edit, or a report that one
  file can decide, is lint. A rule that needs types or other files is analyse. PHPStan core and Larastan identifiers
  stay in analyse until 1.0.
- **Analyse keeps only what lint and format cannot fix** (2026-11-02, plan/rules.md §2 O5). When a PHPStan class that
  reports an O5 identifier runs, analyse reports the finding under the lint rule's ID.
- **Risky rules are lint.** `pun format` is always safe to run on save. On a project migrated from pint.json,
  `pun check --fix` writes the same bytes as `pint`.
- **The 40 code-deleting format fixers are lint** (plan/commands.md §4 lists them). They stay token fixers in the same
  priority-ordered pass, so Pint parity holds.
- **No `pun upgrade`.** PHP, Laravel, PHPUnit and Pest upgrades are lint groups (`lint/laravel-13/...`). Pun keeps
  PHPDoc type tags such as `@phpstan-param`. `pun migrate --phpdoc` rewrites them. It is opt-in and meant for apps only.
- **`pun lint --fix` doesn't format**, because Rector doesn't. `pun check --fix` does both.
- **`pun migrate`** moves pint.json, .php-cs-fixer.php, rector.php and phpstan.neon onto pun.toml completely. It
  migrates config only. It does not upgrade code.
- **`pun init`** asks three questions, one each for the format, lint and analyse preset. It offers `pun migrate` when
  old configs exist, writes only the choices, runs one `pun check`, and offers a fix and a baseline. It does not offer
  `empty` (assistant's call).
- **No workflow wiring.** Neither migrate nor init edits composer scripts, CI, hooks or editor settings. The agent
  skills `pun-init` and `pun-migrate` will do that later.
- **`pun config`** prints the resolved config. **`pun explain <rule>`** prints a rule's docs and upstream names.
  **`pun list-files [--command format|lint|analyse] [-0]`** prints the files a command checks.
- **A result cache for format, lint and check** (2026-11-15). Pun reuses a file's result when the key matches. The
  result is either "clean" or the file's findings and diff. The key is the path and content, the command, the resolved
  config, the flags, the verbosity and agent mode, the PHP version and binary, and a project fingerprint for lint
  results that read the codebase. Pun does not keep the result of a file that a fix run wrote, a run error, or a Mago
  panic that Pun caught. Each project has one cache file under `<cache dir>/results/`. `--no-cache` or
  `PUN_NO_CACHE=1` turns the cache off. `pun analyse` has no cache yet.
- **No LSP** until after 1.0's commands.
- **No compatibility-only flags** (Pushpak, 2026-11-23). `pun format`, `lint` and `check` have none of these flags:
  `--bail`, `--cache-file`, `--ansi`/`--no-ansi` (`--color` covers them), `--format=txt|xml`, `--stdin` (`-` is the
  path), `--since` and `PHP_CS_FIXER_IGNORE_MISMATCHED_RULES_EXCEPTIONS`. clap rejects each one as an unknown argument
  and Pun exits 2. `--max-processes` takes only a positive number. `--staged` outside git is a run error, as `--dirty`
  is. A config error prints Pint's error box under `--format` or `-q`, as every run error does (plan/format.md §6).

### Config and rules (plan/config.md, plan/rules.md)

- **pun.toml only.** Commands never read pint.json, .php-cs-fixer.php, rector.php or phpstan.neon. Only `pun migrate`
  and pun-harness read them. Without a pun.toml, Pun prints "No pun.toml found. Run `pun migrate`, or `pun init` for
  a new project." Pun has no `pint` argv[0] alias.
- **Rule IDs.** A rule ID is `<command>/<group>/<name>` in kebab-case (`format/imports/ordered`). All three commands
  share one fixed list of groups: topic groups, ecosystem groups (`laravel`, `pest`, `phpunit`, `doctrine`) and one
  upgrade group per target. A rule's intent and fix safety are data, not part of its name. plan/format.md §8 lists
  format's names.
- **No aliases.** A rename is a breaking change until 1.0. An old or upstream name in pun.toml is an error that names
  the Pun ID.
- **No compatibility-only keys or options** (Pushpak, 2026-11-23). `pun analyse` has no `--memory-limit` and no
  `table` or `prettyJson` format. The 12 PHPStan parameters that Pun doesn't read (`NO_READER` in
  scripts/gen-phpstan-parameters.py) are not rule options, so migrate reports them. Pre-beta pun.toml keys and values
  fail as ordinary unknown keys or values. They are top-level `preset`, `[format] paths`, `preset = "per"`/`"symfony"`,
  `fix = "apply"`/`"safe-only"`, `severity` and `"info"`.
- **Indent, line ending and `not-name`** (Pushpak, 2026-11-24). `"whitespace/indentation-type" = "tabs"` and
  `"whitespace/line-ending" = "crlf"` set the indent and line ending for every fixer, as PHP-CS-Fixer's `setIndent()`
  and `setLineEnding()` do. The defaults are `spaces` and `lf`. Migrate maps those calls and reports a 2-space indent.
  `[format] not-name` takes Pint's and PHP-CS-Fixer's `notName`.
- **Format presets.** The presets are `laravel` (the default), `psr12` and `empty`. Migrate expands `per` and
  `symfony`.
- **Rule options are TOML-native.** Migrate translates upstream options.
- **Lint levels follow oxlint.** Each rule or group takes `"off" | "warn" | "error"`, and a table with a `level` key
  holds a rule's options. Only `error` fails, and an enabled rule defaults to `error`. Pun has `--deny-warnings`,
  `--max-warnings <n>`, `-A/-W/-D` and per-path `[[lint.overrides]]`.
- **`--fix` applies every fix of every enabled rule**, as Rector does. There is no `--unsafe`. `fix = "off"` makes a
  rule report-only. Whether a fix is safe or unsafe is a label in the output.
- **Lint gets a ladder plus exact Rector sets** (Pushpak, 2026-11-24; plan/lint.md §8). `[lint] preset` takes one of
  Pun's tiers, and each tier includes the one below it. The assistant chose the tier names and contents.
  `[lint] sets` takes `rector/<set>` sets with exactly Rector's members. `pun migrate` writes only `rector/*` sets and
  single rules, and `pun init` writes `recommended`. Set names carry over with their package as a prefix:
  `rector/dead-code`, `rector/type-declaration`, `rector/php84`, `rector-laravel/laravel-code-quality`,
  `rector-phpunit/phpunit-code-quality` and `pest/coding-style`. `withPhpSets()` becomes `rector/php-sets`, which
  follows `[php] version`. An old Pun set name is a config error that names the new one.
- **Analyse presets.** `[analyse] preset` takes these presets, from the loosest to the strictest: `basic` (PHPStan
  levels 0-1), `essential` (2-3), `recommended` (4-5, the default), `strict` (6-8) and `max` (9-10). There is no
  top-level `preset`, and lint and analyse share no tier.
- **PHPStan level presets** (Pushpak, 2026-11-24). `[analyse] preset = "phpstan/level_0"` to `"phpstan/level_10"` and
  `"phpstan/level_max"` run exactly what `phpstan analyse --level N` runs with default parameters. Each runs the core
  rules of its level and below (mapping.toml `level`) and the level's type switches. It runs no opt-in, strict-rules
  or deprecation-rules rules. It runs bleeding-edge rules only with `bleeding-edge = true`, and Larastan's default
  rules when Laravel is on. The PHPStan checks that are lint rules come on in `[lint]` too, so `pun check` matches.
- **Analyse rules are on or off.** Every finding is an error.
- **No numeric levels.** `[analyse] level` and `preset = 5` are errors that name `phpstan/level_5`. Migrate writes the
  level preset (`level: max` becomes `phpstan/level_max`) and only the settings the config changes on top of it. When
  migrate runs interactively with `--offer-preset`, it offers Pun's closest preset and counts the new problems that
  preset reports.
- **Laravel, Pest and PHPUnit turn on by themselves** when composer.lock locks them, with their version rules. A user
  can switch a group off. `[php] version` comes from composer.json's `require.php`, and a value in the config
  overrides it.
- **`[files]`** holds the paths and excludes that every command shares. Each command's `exclude` adds to it
  (assistant's call, following Mago's model).
- **Unsupported items.** These are an unported rule, a custom fixer class, Rector's Symfony, Doctrine and downgrade
  sets, a PHPStan extension that isn't built in, and a project's own PHPStan rules. `pun migrate` names each one,
  skips it, asks for a PR to shipfastlabs/pun, and exits 0 when the rest migrated. A hand-written pun.toml that names
  an unknown or unported rule is a config error (exit 2).
- **No PHP fallback.** Pun never runs PHP-CS-Fixer, Pint, Rector or PHPStan for a rule it lacks, and it embeds no PHP.
  System PHP is only the test oracle.
- **One-to-one with upstream** (2026-10-17). Every lint rule maps to exactly one non-deprecated Rector rule or risky
  PHP-CS-Fixer rule. Every analyse rule maps to one non-deprecated PHPStan, Larastan, strict-rules or
  deprecation-rules rule. Pun does not support a rule that upstream deprecates or registers wrongly.
- **All of Rector but its deprecated rules** (Pushpak, 2026-11-23). Pun ports every rule of Rector 2.8.4,
  rector-laravel, rector-phpunit and the Pest plugin. It leaves out deprecated rules and Rector's post-processors,
  which are not rules. A rule outside the eight sets joins the group that its upstream set names.
- **Symfony, Doctrine and downgrade rules stay out** (Pushpak, 2026-11-24). Pun does not port rector-symfony,
  rector-doctrine, rector-downgrade-php or Rector core's Symfony, Doctrine, JMS and Behat rules, and `pun migrate`
  names them as unsupported. `laravel/prefer-pivot-class` stays unported for the beta (§3 Foundations).
- **Lint rules are Pun's own, based on Rector 2.9.2** (Pushpak, 2026-11-28). A lint rule changes only in a Pun
  release, with a changelog entry. A Rector bump is optional. Take an upstream change one rule at a time when it fixes
  a real bug, and skip a change that hurts Laravel. For example, Rector 2.9.2 removes an anonymous class's empty
  methods, which deletes a migration's `down()` (shipfastlabs/pun#189). `rector/*` sets are frozen the same way, and
  only `pun migrate` writes them. Rector names are append-only. `rules/rector-classes.txt` lists every Rector class
  that mapping.toml has had, and `check-rule-mapping.py` fails when one loses its entry. A rector.php from any Rector
  2.x therefore migrates. A rule that Rector deprecates after Pun ported it stays, and its Rector name still maps to
  it. This covers the six rules that Rector 2.9.2 deprecates.
- **All lint rules are 1.0** (2026-10-26). The 1.0 bar includes the PHPUnit and Pest lint rules and the rules in no
  set. mapping.toml has no `later` flag.
- **Analyse without Pest or PHPUnit support for 1.0** (2026-10-18). Pun analyses test files like other PHP code, and
  analyse 7 comes after 1.0. `[analyse] exclude = ["tests/**"]` removes files from analysis and from the symbol scan,
  like PHPStan's `excludePaths.analyseAndScan`. Pun still reads vendor/ for symbols.
- **Rector rules that Pun has as format rules stay format rules** (Pushpak, 2026-11-24). They get no lint copy, and Pun
  does not combine format and lint rules.
- **Duplicate lint rules are merged** (2026-11-15, plan/rules.md §3). The `merged` and `replaces` fields of the rule
  we keep record the upstream names and old IDs. `pun migrate` maps every upstream name to the kept rule, and an old
  ID is an error that names the new one.
- **Scanned and bootstrap files carry over** (Pushpak, 2026-11-23). `[analyse] scan` holds PHPStan's `scanFiles` and
  `scanDirectories`, and `[analyse] bootstrap` holds its `bootstrapFiles`. `pun migrate` copies them, except those
  under vendor/. Pun reads a bootstrap file's symbols without running it, and Pun's Larastan support reads the file's
  macros the same way.
- **Analyse rule options are checked** (Pushpak, 2026-11-23). A rule's options are the kebab-case PHPStan parameters
  it reads (`[phpstan-parameters]`). Any other key is a config error. A value that is not a bool is a config error too,
  except that Larastan's path and method lists take a list of strings.
- **Upgrades below the floor too** (Pushpak, 2026-11-23). Pun ports Rector's php-5.3 to php-8.3 rules and the Laravel,
  PHPUnit and package upgrade rules below the current majors, so it can modernize old-style code.
- **PHP 8.3 is the floor** (Pushpak, 2026-11-23). A `require.php` below 8.3 is a config error, and without one the
  target is 8.3. Rules that write PHP 8.4 syntax or call 8.4 functions run only when the target is 8.4 or later. These
  are the `php-8.4` group, the rules with `min_php_version` 8.4, and `format/operators/new-expression-parentheses`
  unless it adds parentheses.
- **Built-in PHPStan extensions** (Pushpak, 2026-11-24/25). Each one has a switch in `[extensions]`, which `pun init`
  and `pun migrate` write when composer.lock locks the package:
  - `carbon = "on"` reads Carbon's bootstrap file, which declares `Carbon\DatePeriodBase`, and the
    `X::macro('name', ...)` macros on every `CarbonInterface` class. Pun reads both statically.
  - `mockery = "on"` covers mockery/mockery or phpstan/phpstan-mockery. Migrate also writes it when phpstan.neon
    includes phpstan-mockery. It has no rules and no options.
  - `disallowed-calls = "on"` (spaze/phpstan-disallowed-calls) turns on the `disallowed` analyse group. The package's
    neon parameters are its rule options. Migrate writes `"on"` when PHPStan loads the package, and `"off"` when
    PHPStan doesn't load it but composer.lock locks it.
  - `type-coverage = "on"` (tomasvotruba/type-coverage) turns on the `type-coverage` group. Its options and switch
    work as they do for disallowed-calls. `pun analyse` keeps an error without an identifier (measure mode) and an
    error whose identifier an extension's config names (`Project::extension_identifiers`, for disallowed-calls'
    `errorIdentifier`).

### Engines

- **Format.** Format runs PHP-CS-Fixer's token fixers on Pun's own lexer (reference/tokens.md), with one worker per
  core. Blade formatting defaults to Node and Prettier, and `[format] blade = "native"` opts into crates/pun-blade. A
  reprinting preset (`preset = "pun"`) comes after 1.0.
- **Lint.** A rule finds byte ranges through Mago's syntax tree and returns text edits on them, and format tidies the
  layout afterwards. Pun has no php-parser printer. Parity means that `format(pun lint --fix)` equals
  `format(rector process)`. Mago's rules are normal lint rules, and there is no `--mago`.
- **Analyse** (assistant's call). Analyse uses Mago's analyser for inference and has one Pun rule per PHPStan rule in
  the mapping. Its messages may differ in wording. **Mago's issues are evidence, not rules** (2026-10-18). Each rule
  reads Mago's inferred types with PHPStan's semantics, and it uses a Mago issue directly only where the issue is
  exactly the same check. Laravel is a built-in Mago plugin, and Pest gets one after 1.0. Built-in symbols come from
  PHPStan's reflection (crates/pun-phpstan/data/symbols.json). Baselines are Pun's own (`pun analyse
  --generate-baseline`, pun-baseline.toml), and migrate never copies a PHPStan baseline.
- **Extensions** (2026-11-15, plan/extensions.md). Pun implements Laravel, Pest and PHPUnit support through one
  compiled-in Rust `Extension` trait, and pun.toml's `[extensions]` turns each one on. `pun extension list` shows
  which extensions are on and why. Livewire, Filament and similar extensions come later.
- **Mago.** Pun takes the Mago crates from crates.io, pinned to `=1.66.2`, and bumps them together. mago-analyzer,
  mago-codex, mago-syntax and mago-phpdoc-syntax are vendored with patches in `third_party/`, each with its
  PATCHES.md.
- **FrankenPHP** (for the later `pun run`). Pun first links libphp through a Rust SAPI and moves to FrankenPHP later
  (assistant's call).

### Output (plan/output.md)

- **Pun's own human output**, modelled on oxfmt, Biome and Ruff. Pun prints file lines, problem blocks with code, and
  one summary line. `--concise` prints each problem on one line. Pun does not copy Pint's human screen.
- **`pun check` groups by step**, like Vite+'s `vp check`. It prints one status line per step with that step's
  problems under it, then one summary.
- **Brand colours** come from docs/design/tokens.json at truecolor, 256 and 16 colours. Pun honours `NO_COLOR` and
  `--color`, and it has ASCII fallbacks.
- **GitHub annotations** are automatic under `GITHUB_ACTIONS`, and `--format=github` forces them. Clean files print
  nothing, and `-v` adds a dim line for each.
- **Exit codes and machine formats** stay compatible with Pint and PHPStan. Exit 2 means that Pun couldn't run.
- **Agent mode.** Under a coding agent, every command prints compact `path:line:col rule message` lines, not JSON.

### Docs (plan/docs.md)

- **Rule docs** (2026-10-19). Each rule has a page at `/docs/rules/<command>/<group>/<name>`, and the page of an
  unported rule says Planned. A generator writes the pages as MDX from mapping.toml, and a sync check keeps them in
  step. A rule's why and examples are fields in mapping.toml. A rules directory searches across upstream names and
  keeps its filters in the URL. Each upstream tool has one migration page under `/docs/migrate/from/`, and an overview
  page sits beside them.

### Engineering

- **Code audit** (2026-10-18). The audit settled these items:
  - a shared `[workspace.lints]`, which the six porting crates repeat with their allows, and clippy `-D warnings` in
    CI (item 28);
  - fixers skip input that PHP rejects instead of panicking (23, 24);
  - code passes run settings explicitly, not through globals or environment reads (26, 27);
  - one `PhpVersion` type (53);
  - private `Token` fields behind getters (76).

  The assistant's calls were a typed `IgnoreEntry` (47), deleting code with no production caller (71), and the `md-5`
  crate (88).
- **Tests.** Every crate needs 100% line coverage. Expected values come from the real tools or are derived by hand,
  and tautological tests are not allowed (AGENTS.md).

## 3. Build order

Step 2 comes first, and three parallel tracks follow. The linked Build list gives each row's "done when". A row's
status is `todo`, `doing`, `blocked (on what)` or `needs Pushpak`.

### Step 2. The shared output (plan/output.md)

| Work | Status |
| --- | --- |
| Output follow-up. Add a warning text token to docs/design/tokens.json that is readable on a light background. Light terminals fall back to SGR 33 today. | todo |
| Output follow-up, a decision. Under agent mode with `--format=github`, should run errors print `::error ::<message>` instead of the agent line? | todo |

**Gate.** A test pins every human output sample in the plan files, and the machine formats and exit codes still pass
`scripts/cli-parity.sh`.

### Step 3, in three parallel tracks

**Track A.** Format, migrate and init (plan/format.md, plan/migrate.md, plan/init.md).

| Work | Status |
| --- | --- |
| Format 6. Swap `vendor/bin/pint` for Pun in Pinkary's CI. | todo |
| Audit 26. pun-cli/src/agent.rs keeps the agent mode in a global `MODE: OnceLock`, which Pun sets once before any output, like a logger. The alternative is an `OutputMode` that main passes down, and it would reach init.rs, migrate.rs and every reporter. The default is to keep the global. | needs Pushpak |
| Init 4. Run one `pun check`, then offer a fix and a baseline. | todo |

**Gate.** Pinkary's CI runs Pun instead of `vendor/bin/pint`.

**Track B.** Lint (plan/lint.md).

| Work | Status |
| --- | --- |
| Lint property-type coverage. property_type.rs is at 92.33%, with 99 lines uncovered (reports/COVERAGE.md). Cover them through behaviour that Rector shows. The parse_url precision and order probes and the constant-array PHPDoc probe still fail. | doing |
| Lint source coverage. pun-lint covers 70,512 of 71,573 lines, which leaves 1,061 uncovered after exclusions (reports/COVERAGE.md). The shared files have facts.rs (8 lines), types/mod.rs (2 lines) and type_factory.rs:357-364 uncovered. Add no exclusions. | doing |
| Lint 1-2 follow-up. Check files while pun-cli's finder is still walking, through a shared LIFO work stack, instead of discovering every file first. Take the entry type from `DirEntry::file_type` instead of running a stat per entry. | todo |
| pun-lint. Replace `syntax::same_code` with a structural node comparator that rules share. | todo |
| pun-lint. Add name resolution for rules that need resolved names, through mago-names or analyse's index. | todo |
| Lint 3-6 follow-up (platform). A token-path (PHP-CS-Fixer) lint rule reports its file once, at the first changed line, instead of one diagnostic per change. Split its diff into per-rule hunks, so that each change is a problem with its own span and the `@pun-ignore` line forms work for it. Today only `@pun-ignore-file` works. | todo |
| Lint 3-6 follow-up (platform). Pint's checkstyle, junit and gitlab reporters list a file's lint and analyse problems by rule ID only, in PHP-CS-Fixer's per-file shape. Give each problem its line and message there. | todo |
| Platform bug. A token lint rule at `warn`, such as `style/no-alias-function`, makes `pun lint`'s agent output say `fail, 1 file with fixes`, and the human summary marks the file with ✖, while the exit code is 0. Report such files as warnings (`pass, 1 warning`, and `[warn]` on the line), as Pun does for native warnings. | todo |
| Lint against Rector, the `types` residuals (`scripts/lint-vs-rector.py`). On laravel-framework, 5,427 (file, rule) pairs agree, 336 are Rector only and 146 are Pun only. Pinkary has none. The largest Rector-only counts are add-return-type-from-new 67, add-closure-never-return 54, add-array-return-type 41 and add-return-type-from-constant 26. The largest Pun-only counts are add-string-return-type 31 and add-return-type-from-cast 26. The first fix: add-return-type-from-cast types methods that override an untyped parent method (`PhpRedisLock::release()`), and it should skip them as Rector does. | todo |
| Lint batch-2 comparison on laravel-framework. Rerun it on current main to get one consistent result, because the last run mixed snapshots. | doing |
| Shared object-intersection normalization. Remove redundant proven supertypes and duplicate nested conjunctions without dropping mixed exclusions. The nine-line probe matches PHPStan's empty diagnostics. Pun's converted PHPStan object types do not keep exactness. Next, finish the combined gates and whole-crate coverage. | doing |
| Shared explicit-mixed native inference. Feed TMixed explicitness from native and PHPDoc declarations, built-in results and offset reads into lint's native facts. The conditional overwrite and array_pop(string) are left. Next, write a lint rule that uses it. | doing |
| Lint against Rector. `style/require-statement-padding` reports 60 laravel-framework files that Rector leaves alone. Rector runs every rule in one traversal, so its statement-padding rule never sees the statements that `lint/control-flow/no-else-after-return` moves out of an `else`. Pun's later fix round does see them, and a second `rector process` would too. We kept fix rounds, as Ruff has them (lint.md). The other option is to stop a rule from reporting on code that an earlier round's fix wrote. | needs Pushpak |
| Lint against Rector. `complexity/prefer-empty-array-identical` misses 34 laravel-framework files where a parameter that the code writes is still an array (`$credentials = array_filter($credentials, ...)`, then `empty($credentials)`). syntax_types.rs `parameter` gives up on any write before the code. Take the written value's type from facts.rs. | todo |
| Lint against Rector, one laravel-framework file each. These are Rector only: php-8.4/prefer-round-mode-enum, php-8.4/prefer-array-any, dead-code/no-useless-ternary, dead-code/no-unused-expression, dead-code/no-unreachable-code, dead-code/no-return-in-constructor, complexity/prefer-min-max, complexity/no-sole-value-sprintf, complexity/no-boolean-literal-compare, classes/no-protected-method-in-final, types/add-numeric-return-type-from-scalar and types/add-never-return-type. This one is Pun only: types/add-function-void-return. `scripts/lint-vs-rector.py laravel-framework` lists the files. | todo |
| Coverage. reports/COVERAGE.md has 88 exclusions. Most are in pun-lint: guards against non-target nodes, lines with no Program ancestor and lines in impossible scopes. AGENTS.md wants exclusions to be rare. Reshape each guard so that the line disappears instead of being excluded: match on the target node in the rule's visitor, or delete the guard. | todo |
| Lint Laravel attributes batch 8. Approve merging the separately produced 32-rule batch. It has been audited, and its upstream fixtures and Illuminate stubs match. Before merging, replace the tab-indentation and `new static` skips with upstream output, and check the parser outcomes for malformed arrays separately. The batch is not in §0's counts. The default is to keep strict upstream parity. | needs Pushpak |
| Lint 7 types. `add-return-type-from-ternary`, `add-nullable-return-type` and `add-union-return-type` differ from Rector on laravel-framework. Deduplicate union members as Rector does, and take PHPStan's result types for arithmetic. The corpus residuals come from Rector's cross-file effects, vendor classes, declared-only `mixed`, docblock shapes and Mago's truthy narrowing. | todo |
| Lint 7 follow-up. no-for-init-overwrite and no-loop-variable-overwrite read definedness from the syntax. In Pun, a by-reference argument (`preg_match($p, $s, $m)`) and a `try` whose body cannot throw do not define a variable. In PHPStan, its signatures and throw points do. | todo |
| Lint 7 follow-up. Rules that read the facts codebase see no doc comments, because Pun builds it `without_docblocks`. As a result, no-parent-call-without-parent removes a call that only a parent's `@method` backs, and require-strict-function-call reports a value that only a `@param true` types. prefer-spread does not follow `$this->{'name'}` to its property. | todo |
| Lint 7 follow-up. laravel/prefer-casts-method is `fix = "safe"` in mapping.toml, but the rule reports without a fix (prefer_casts_method.rs), and the Rector rule is in an unsupported Laravel set. Decide whether Pun writes the `casts()` method. | todo |
| Lint oracle follow-up. Port phpdoc-parser's format-preserving docblock printer and its Doctrine annotation parser, as Rector 2.8.4 uses them. Then re-derive the class-rename and annotation-to-attribute Oracle cases and the docblock Pun/ cases from `.oracle/rector-bin` (plan/lint.md). | todo |
| Lint 8. Expose expression types, class subtyping and resolved constant values to pun-lint rules. Context has the source, the path, the PHP version and pun-lint's own facts codebase from rules/types/facts.rs, but not analyse's index. This row blocks the type-aware rector-laravel ports and the rows that wait for analyse's index. | todo |
| Lint 7 follow-up. At PHP 7.1, `add-return-type-from-ternary` types `return $x ? get_class($x) : get_class($x);` as `: string`. Rector leaves it, because PHPStan's `get_class()` is `string\|false` there. Add the Oracle fixture and match Rector. | todo |
| Lint 7 follow-up. The whitespace after a removal differs from Rector. Removing the sole statement of a `switch` case leaves a blank line, and the empty-loop removal on a braceless loop body leaves different whitespace. Compare with .oracle/rector-bin and match it. | todo |
| Lint 7 follow-up. Some Pun/ fixtures keep Pun more conservative than Rector. They cover ArrayAccess objects and written typed params in the dead-statement and empty-array rules, file-level variables, a leading run in the foreach-to-in_array rule, the param of a private method that calls itself, `get_class()` closures typed `string\|false`, and `never` on an unknown interface. Revisit each one once lint 8 gives rules types. | todo |
| Lint 7 follow-up. On a colon-body `if (...): ... endif;`, Rector reprints the `if` with braces when one statement becomes two. Pun keeps the colon syntax. | todo |
| Lint 7 follow-up. Rewrite an emptied alternative-syntax body with braces in the shared remove() of rules/support/statements.rs, so that no-empty-block and no-useless-catch match Rector as no-useless-continue does. | todo |
| Lint 7 follow-up. Merge rules/support/statements.rs, statement_edits.rs and variable_usage.rs with the helpers in rules/support/expressions.rs. statement_edits.rs is a copy of the token helpers in statements.rs. | todo |
| Lint 7 follow-up. On laravel-framework's tests/View/Fixtures/section-exception.php, Rector reprints the whole `<?php ... ?>` file, while Pun removes only the unreachable statement and its `?>` (a Pun/ fixture). no-else-after-return and no-identical-branches match Rector only after format runs, on colon `if`s and single-statement bodies. | todo |
| Lint 7 follow-up. Rector reprints the parent when a `switch` with only a `default` is a whole function body, or when an `if` and `return null` pair is a whole `if` or loop body. Pun does so only for the function bodies of no-redundant-null-check (plan/lint.md §7). | todo |
| Lint 7. `control-flow/prefer-bool-return` and `laravel/prefer-array-validation-rules` run on the token path (pun-fixers simplified_if_return.rs and pun_prefer_array_validation_rules.rs), and no test runs their Rector fixtures (pun-lint tests/rector/SimplifyIfReturnBoolRector and ValidationRuleArrayStringValueToArrayRector). Next, run those fixtures against the two rules and fix what differs. | todo |
| Lint 7 follow-up, the known gaps against Rector. prefer-request-facade leaves float keys alone. add-param-type-sprintf treats only a `match` with two or more earlier arms as narrowing. no-unused-promoted-property counts a fetch of the name on any object as a use, where Rector counts only the class's own type. prefer-travel-to has no Oracle case, because Rector cannot reflect Laravel's TestCase without Laravel installed. prefer-class-keyword-on-object leaves a string alone when its other parts are not UTF-8, where Rector writes the bytes raw. | todo |

**Gate.** `format(pun lint --fix)` equals `format(rector process)` on Rector's fixtures and the corpus, for every rule.

**Track C.** Analyse (plan/analyse.md).

| Work | Status |
| --- | --- |
| Analyse 3. Finish level 0 and the level-2 class rules (§0 has the counts). `debug/dump-scope` and `debug/dump-native-type` are not done yet. | todo |
| Analyse disallowed-calls follow-up. mago-syntax parses a statement that starts with `Enum::Foo;`, where `Enum` is a class name, as an enum declaration. The `disallowed/*` rules, like every other rule, therefore never see the access. `crates/pun-analyse/tests/fixtures/disallowed/gaps.txt` lists 13 lines. | todo |
| Analyse type-coverage. type-coverage 2.5.1 bundles seven rector/type-perfect rules (`packages/type-perfect`, off by default, with `type_perfect.*` switches), and Pun has not ported them. Pun has ported the four coverage rules (`rules/type_coverage.rs`). | todo |
| Analyse Mago 1.61 loop memo. Re-enable `statement/loop/memo.rs`, the nested-loop speedup. We disabled it in the 1.61.0 bump because a memo hit replays only issues, expression types and assignment targets. Its key or replay needs Pun's native lane, `variable_state` and the observation artifacts (third_party/mago-analyzer/PATCHES.md "Mago 1.61.0 merge adaptations"). | todo |
| Analyse Mago 1.61 parity. On a 60-file Symfony sample at level 9 against PHPStan 2.3.5, the bump brought 37 regressions. 13 were lost true positives, such as `nullCoalesce.variable` on `??=` and `identical.alwaysFalse`. 24 were new false positives, such as `variable.undefined` and `instanceof.alwaysFalse` between mixed and Closure. That sample ran before the 1.61 fix commits up to 386b4efc2. Next, rerun it and fix what is left toward PHPStan. | todo |
| Analyse static return coercion. `rules/types/returns.rs` reads a named object returned from a `static` method as `static`, so it accepts `return $instance` of type `Foo` from `Foo::create(): static`. PHPStan reports `return.type` (GAPS in tests/coverage.rs, trait-private-members). | todo |
| Analyse `is_iterable()` on a bare `object`. Pun narrows it to `*NEVER*`, and PHPStan keeps `iterable&object`. We rejected Mago 1.61's `Traversable` answer because the closure return-type lint rule would write it as a native type (third_party/mago-analyzer/PATCHES.md, `intersect_iterable()`). | todo |
| Analyse mixin dynamic calls. strict-rules' `staticMethod.dynamicCall` reports `$factory->withHeader()` in Pun when `Factory` has `@mixin PendingRequest` and `__callStatic`. PHPStan does not report it. | todo |
| Analyse compound method signatures. Keep the combined parameter, reference, template and return metadata through the shared argument checker. The source-identity bridge is queued. These are left: the conjunction probes, which are red; the multiple-array array_map producer; the downstream lint and no-op unset adapters for main; and body-local purity, compound activation, variance and void authority. | doing |
| Analyse native list source kind. Keep constant-shape identity apart from generic lists that carry written or asserted offsets. Next, adapt the two newer unset_member sites on main, then verify the combined result. The shared converter is a separate task. Do not infer the kind from equal values, the count or the call syntax. | doing |
| Analyse open-shape template bound validation. Substitute both the known entries and the remaining value tail with the matching comparator contract. A definition_type_replacer change fixes two missing class-bound checks but wrongly rejects a closed shape. PHPStan compares extra keys only when both carriers are explicitly unsealed. Next, write a coherent fix to the traversal and the comparator. | doing |
| Analyse array_map return inference. Wire real callback invocation into the PHPStan-rule provider registry. Without it, the PHPStan matrix has 2 of 15 exact. Next, write the source-owned open-list conversion and the reflected built-in fallback for required named-argument holes, with the extension's branch for a non-array operand. Use no heuristics on callback syntax and no blanket fallback. | doing |
| Analyse generic-list literal writes. Keep list certainty only where PHPStan's list accessory keeps it on an offset write. Writing offset 2 after offset 0 needs a general array with non-negative keys and both offset constraints, not a native TList. | todo |
| Analyse open constant-array slicing. Slice a constant array as PHPStan does, not through the generic-array tail path. `array_slice(list{int, ...<string>}, 0)` must be `array{int}`, and main returns `non-empty-list<int\|string>`. | todo |
| Analyse by-reference capture feedback. Read-only captures, reference feedback and the unused-capture flow pass. The semantics of escaped invocations are left. | doing |
| Analyse native certainty observations. Keep native argument values through checking calls, native object returns and diagnostic-only dumps, then finish the PHPDoc-certainty tips. Use no replay and no fallback to the full or PHPDoc state. Next, finish the verification on combined main. The wider certainty and tip options remain. | doing |
| Analyse nonliteral initializer order. Keep insertion order through array-union and conditional class-constant initializers. These are left, each as a separate task: global order, numeric-string arithmetic, dynamic PHP_OS keys, and larger or open arrays. | doing |
| Analyse boolean-membership narrowing. The in-array narrowing keeps PHPStan's alternative constraints (tests/in_array_narrowing.rs). The missing offset diagnostic on failed reads of a reference array is left, and it needs the separate level-3 read rule. | todo |
| Analyse native-object PHPDoc shapes. Keep object-shape refinements on parameters declared `object`. Untyped parameters keep the shape today, and parameters with a native `object` type lose it. | todo |
| Analyse pure-void diagnostics. Report `void.pure` for pure functions whose bodies only unset values and dump types. The no-op source-child fix needs main's ArrayAccess read prerequisite. These are left: identity integration, references and properties, and the whole-rule boundary. | doing |
| Analyse exit match conditions. Report `match.alwaysFalse` when an exit expression ends a match condition. The yielded-condition control passes, and the exit-condition probe misses PHPStan's record. | todo |
| Analyse invalid-generator recovery. Keep mixed property values when an erroneous PHPDoc prevents a yield send type. PHPStan returns mixed, and the source predicts a never fallback. Reproduce this in Pun. | todo |
| Analyse independent argument options. Choose how Pun owns checkFunctionArgumentTypes, checkArgumentsPassedByReference and checkThisOnly without tying them to one rule level. The default is to keep the independent analyser API overrides and the preset defaults that come from the level, and to reject migration overrides that Pun cannot represent instead of changing the level or dropping settings. | needs Pushpak |
| Analyse generic class-string bounds. Keep the source template's bound in the class-string conversion. Main's bottom-bound probe is red. PHPStan keeps raw Never tags for unsupported-bound diagnostics but falls back to an explicit Mixed with template identity. The source-identity delivery passes all sixteen records without accepting `class-string<never>`. The bridge regressions and the merge are left. Main gets no gap allowance. | doing |
| Analyse bounded dynamic class strings. Keep literal-string provenance for an object's `::class` without changing PHPDoc or get_class results. One diagnostic mismatch is left. The lost provenance is in Mago's magic-constant producer and its OfType and Generic representation, not in Pun's description. Templates, generic arguments and finality need separate contracts. | todo |
| Analyse prerequisite source coverage. Coverage is one line short of 100% after exclusions. The line is the red bottom-template converter branch (see the class-string row). Next, rerun `scripts/coverage.sh punphp-analyse` after the class-string row lands. | doing |
| Analyse `analyse/arrays/read-without-offset` (`offsetAccess.noDim`, marked ported). The whole-rule probe matches 32 of 32. The conditional-callable probe is left. It loses two level-5 purity records, because the shared Signature drops purity and staticness and merges two raw acceptors. Make no mapping change and do not filter diagnostics. | doing |
| Analyse `analyse/undefined/variable` (`variable.undefined`). The rule is at parity except for DefinedVariableRuleTest::testBug10228, which levels/1/Variables/DefinedVariableRuleTest.json leaves out. After `$bool = A && ($var = ...)`, or an in_array, strlen or comparison over an assignment, Mago does not make `$var` defined when `$bool` is truthy. Fix the handling of assignments in boolean logic in the vendored mago-analyzer with a defined-variable clause, then restore the case and mark the rule ported. | todo |
| Analyse shared class names. Carry the imported-name and internal-class case options through the shared class-name case check, and keep explicit aliases and the distinctions between written names. Parser validation of qualified special names and source-only class_alias provenance are separate tasks. | doing |
| Analyse compact rule selection. `variable.undefined` has one canonical Pun rule, so analyse/undefined/compact-variable cannot enable, disable or ignore compact findings on their own. The default is to keep the canonical identifier decision and leave compact unported. | needs Pushpak |
| Analyse initializer dependency cycles. Extend canonical resolution beyond global, ordinary-class and trait dependencies. | todo |
| Analyse dynamic initializer selectors. Keep PHPStan's mixed fallback for expression constant names such as `A::{'V'}`, apart from ordinary expression flow. | todo |
| Analyse `analyse/classes/incompatible-property-override`. `reportMaybesInPropertyPhpDocTypes` is fixed at its default, which is off. | todo |
| Analyse native types. Exact native types need the full and native state on the same control-flow walk. Upstream Mago has one lane and no setting that disables PHPDoc. The vendored copy adds a partial passive native lane (third_party/mago-analyzer/src/native.rs). Choose between a maintained patch to Mago's source and a Pun-native scope engine. The default is to keep PHPStan's paired-state contract and leave the debug rules that depend on native types unported, rather than run a second pass with comments disabled. | needs Pushpak |
| Analyse callback follow-up. Coalesce return values defined in a foreach lose their raw signature: Pun gives `list<mixed>` where PHPStan has `list<1\|23>`. Constant conditions refined by a callback also lack the native/PHPDoc tip. | todo |
| Analyse 3 follow-up. Extend inline `@param-closure-this` bindings to dynamic callables, closure variables, constructor and unpacked callbacks, and template, conditional and union bindings. | todo |
| Analyse 3 follow-up. Outside the declaring class's scope, the declaring-class display of a method call omits template arguments. Use the default bounds and the resolved ancestor template maps, not only the templates in scope. | todo |
| Analyse 3 follow-up. Refine receivers beyond literal method_exists guards: inferred singleton-string method names, property_exists accessories and compound receiver types. | todo |
| Analyse 3 follow-up. Run the internal and deprecated class-name checks at PHPDoc-tag locations (@var, @param, @return, @throws, @mixin, @method, @property, @extends, @implements, @use, @template bounds and type aliases), on property-hook parameter and return types, and on `@method static` calls. In calls.rs, a static call to a missing method gets no member. | todo |
| Analyse 3 follow-up (deprecation-rules). The deprecated-scope check covers only the enclosing class, trait and function or method. It has no project `deprecatedScopeResolvers`, and it does not check `#[\Deprecated]`. `analyse/deprecated/ini-option` reads only a string-literal first argument. Only `analyse/deprecated/constant` skips a branch that a `PHP_VERSION_ID` guard rules out. After an assignment narrows `$var->prop`, Mago no longer types `$var`, so the member rules (`narrowed_object()` in internal.rs) reuse its latest typed occurrence. symbols.json lacks the `@deprecated` description of a built-in from phpstorm-stubs, so the message lacks it too. | todo |
| Analyse 3 follow-up (strict-rules). `analyse/classes/dynamic-static-call` lacks the exemption for PHPStan's test-case prototypes. | todo |
| Analyse strict-rules parity with every extra on: dev-null with strict-rules, deprecation-rules, checked exceptions, checkUninitializedProperties and every Larastan opt-in. The last measurement, on Mago 1.57.0, gave PHPStan 2,089 errors, 2,018 exact matches and 27 Pun-only errors. The gaps are `cast.useless` 76/83, `varTag.type` 36/42, `missingType.checkedException` 723/725 (Carbon throw types), and a false `method.notFound` when a trait's `@method static` tag shadows its own method. Next, after a rerun on Mago 1.61: `function.alreadyNarrowedType` (7), `nullCoalesce.*` (4), `*NotBoolean` (about 10 each way) and `larastan.unusedViews` (2 extra, with `line` null where PHPStan gives 0). | doing |
| Analyse do-while condition types. infer.rs `after_expression` unions every loop evaluation of a wanted expression, and Mago's re-passes also apply a do-while condition at the top of a pass against the merged loop context. So for `do { $o = null; } while ($o);`, Pun types the condition `stdClass\|null` where PHPStan has `null`. This breaks the message of `doWhile.condNotBoolean` and hides `doWhile.alwaysFalse`. Keep only the after-body application for the condition span, without losing the do-while exit that the union protects (property initialization). | todo |
| Analyse `analyse/types/return-by-ref-finally` (`return.byRefFinally`). The rule needs the type of the returned expression after the `finally` block runs. Mago's try.rs computes those scopes, but Pun records types only at the expression. It also needs nested `finally` and the wording for property hooks, closures and methods. | todo |
| Analyse pure rules. purity_points.rs marks the impure-point list incomplete, so Pun gives no `pure.*` "does not have any side effects" report, for these cases: hooked property reads, intersection receivers with several matching methods, ArrayAccess containers, clone, goto, multi-level break, `new self/static/parent`, anonymous classes and unpacked spreads. | todo |
| Analyse offsets. `reportNonIntStringArrayKey` and `reportPossiblyNonexistent{General,Constant}ArrayOffset` are fixed at their defaults, which are off, as in types/invalid-offset. Pun skips Larastan's forwarded `find`/`findOrFail` conditional returns instead of resolving them against the arguments. | todo |
| Analyse constant-array unions. Mago joins `$c ? [$v] : []` into `array{0?: int}`, where PHPStan keeps `array{}\|array{int}`. `offsetAccess.notFound` and other messages then describe the holder differently (gap in tests/compound_assignment_reads.rs). | todo |
| Analyse `analyse/classes/invalid-new`, which is not ported. InstantiationRuleTest::testBug4548 needs PHPStan 2.3's type for class-constant access: `@param static::*` in a non-final class stays unresolved until `static` is known. Its other level-5 gaps belong to other rules (`new.resultUnused` and `return.type`). | todo |
| Analyse dead-code. These are left: statement-level `/** @throws */` overriding (the coverage fixtures leave out the unused-variable and unused-parameter cases), how `$a[\\null]` prints in `assign.redundant`, and Mago widening an array after `$a[true] = 1`. | todo |
| Analyse 3 follow-up. `analyse/undefined/constant` keeps `defined()` and `define()` guards per branch instead of merging them through scopes. `analyse/classes/uninitialized-property` has no `additionalConstructors` and no read-write property extensions, and only functions and `$this` methods declared `never` end a flow. | todo |
| Analyse 3 follow-up (named arguments). In `Missing parameter`, Pun reads a user parameter's type from Mago's type id as PHPDoc. Combined variants union their type descriptions as text. | todo |
| Analyse 3 follow-up (property hooks, level 3). `analyse/classes/set-hook-without-assign` follows a set hook's flow statement by statement and differs from PHPStan in these ways. A loop runs zero or more times, and Pun does not evaluate constant conditions. Only a `throw` or `exit` statement ends a path, not a call to a `never` function. `try` and `switch` count an assignment anywhere inside as certain. A method call on `$this` does not forget the assignment, though in PHPStan it does. A statement that ends the hook counts with the scope before it. | todo |
| Analyse 3 follow-up. `analyse/classes/read-write-only-property` and `analyse/classes/internal-constant-access` check only `$this` (checkThisOnly, levels 0-1). From level 2 they need the type of any expression. | todo |
| Analyse 3 follow-up. The readonly property assign rules record virtual-assign writes only for function calls in the class's own file. These writes are by-reference arguments and array arguments such as those of sort and array_pop. The rules miss method or static calls with a by-reference parameter, calls inside a used trait's file, and `$this->p[...]` arguments. | todo |
| Analyse 3 follow-up. The level-0 corpus residuals, last measured on Mago 1.57.0, are pinkary 0, larastan 6, pest 5 and laravel-framework 0 (378 matching). All of them are `ignore.unmatchedLine` where Pun has not ported the ignored error's rule. Next, rerun `scripts/analyse-corpus.py diff`. | todo |
| Analyse dead-code. These are left: the `treatPhpDocTypesAsCertain` tip on constant conditions beyond the native expressions Pun supports, which needs native types; and the null, bool, 0, '' and empty-array narrowings of `analyse/dead-code/switch-always-constant`, which stop the later cases. | doing |
| Analyse dead-code gaps (gaps.txt). These are left: transitive purity of user bodies for the unused-result rules; built-in throw types; the impure points of a call to a closure-typed variable (`$f()`); unreachable code after an assert-remembered method call; `mixed~'x'` subtraction types; anonymous-class paths; constant-condition tips that need native types, and Mago type differences; the impossible-check cases that gaps.txt lists; and type removal in `analyse/control-flow/unhandled-match` for arrays, class strings and templates, int ranges and `$this` in traits. | todo |
| Analyse laravel. Packages register view paths and hints at boot (resources/views/livewire, resources/views/components and `vendor::` namespaces). Pun reads only resources/views. On pinkary with checkUnusedViews and checkMissingTranslations, Pun therefore gives 225 of PHPStan's 320 larastan.* errors. Every missing one is a `larastan.unusedViews` of a components/* or livewire/* view, named as those paths give it, such as `feed` for livewire/feed.blade.php. Pun gives no extra errors. | todo |
| Analyse laravel. Read config and view files in readdir order: Pun sorts them, while Larastan follows the directory iterator. Type config values by the scope beyond literals, casts, `::class`, `env()` and declared function returns (larastan/config.rs). | todo |
| Analyse laravel (models and macros). Pun lacks `enableMigrationCache` and the optional phpMyAdmin SQL parser; schema dumps use laravel/sql.rs. Macros come only from static `X::macro()` and `X::mixin(new Y)` calls with literal names, or a `foreach` over a literal array. They do not come from computed names or from vendor files outside the providers. A `self` parameter type in a trait resolves to the trait, not the using class. A macro closure's `self` or `static` return resolves against the declaring class, not the bound class. A static closure's `/** @var X $this */` misses `variable.undefined`. | todo |
| Analyse phpdoc. `analyse/phpdoc/var-tag-type-mismatch` checks a changed expression type only for `$this`, and it skips the foreach and static `@var` paths. Mago's native lane has no native type for an object-typed property fetch, after a loop or after a function-call condition (`varTag.nativeType` GAPS in tests/coverage.rs). `analyse/types/invalid-property-type` does not read a promoted property's type from the constructor's `@param`. | todo |
| Analyse phpdoc (pun-phpstan resolve.rs). Pun keeps `value-of` or `key-of` of a template, which it resolves late, as a class that phpdoc_types.rs skips (`late()`). Pun does not resolve an offset-access type of a template or an object (ArrayAccess), or one with a non-constant offset of a constant array (`resolve_late()`), and it does not check it against the template's bound. Pure and static callables keep no purity or staticness. A constructor's own `@readonly` tag does not make its promoted properties covariant for `analyse/types/property-variance`. Pun does not apply a call-site variance to the template's position. | todo |
| Analyse phpdoc (pun-phpstan types.rs). Narrow a conditional type's branches by its condition, and take `@phpstan-template` tags over `@psalm-template` ones (gaps.txt: IncompatiblePhpDocTypeRuleTest testBug10622/10622B and Methods ReturnTypeRuleTest testBug4605). | todo |
| Analyse phpdoc. phpdoc_tags.rs and var_tags.rs check the doc before every statement, including statements that PHPStan finds unreachable. Pun reads a trailing doc comment only before the end of a block, a class-like or the file, not before the end of a `case` list or a colon-syntax block. | todo |
| Analyse phpdoc. IncompatiblePhpDocTypeRuleTest testBug13652 gives extra `generics.*` errors in Pun (gaps.txt). | todo |
| Analyse phpdoc. Move the approximate tag reader of `Doc::parse` (`tags()` in pun-analyse rules/doc.rs) onto pun-phpstan's `phpdoc::tags`. | todo |
| Analyse phpdoc. var_names.rs decides from the syntax whether a variable is defined. A write before the statement or in an enclosing loop defines it, also on a path that always terminates or after `unset()`, and the arguments of an untyped method call are not by-reference. var_names.rs also checks statements that PHPStan finds unreachable. | todo |
| Analyse 3 follow-up. Replace the approximation of PHPStan's native/PHPDoc type decision (pun-phpstan is_super_type_of, and Mago is_instance_of on Maybe) once analyse 4 maps Mago types to PHPStan's. | todo |
| Analyse 3 follow-up. `#[NoDiscard]` reads a PHPDoc return type only when there is no native one. Use the PHPDoc type when it is a subtype of the native one, as PHPStan does. | todo |
| Analyse 3 follow-up. In PHPStan, `assign.this` on a foreach target inside a list or dim fetch repeats once per loop pass, which gives 3 identical errors. Pun reports `catch (E $this)` only when the try block can throw. Both need PHPStan's loop and throw-point analysis, so revisit them with analyse 4. | todo |
| Analyse 3 follow-up. For `analyse/arrays/read-without-offset`, resolve by-reference callees beyond named functions, closure and arrow literals, method calls on `$this` or on a single named object, static calls and `new`. For multi-variant built-ins, pick the matching variant instead of the first. | todo |
| Analyse parser semantic checks. Finish php-parser's semantic validation before name resolution and callbacks. General recovered grammar is left, and it needs provenance. | doing |
| Analyse pure declarations. `analyse/functions/invalid-pure` misses six `void.pure` records of the coverage fixtures (GAPS in tests/coverage.rs): a body with labels, `$s2++`, a returned first-class callable, a list literal and a nested function declaration. | doing |
| Analyse 3 follow-up. In a debug build, examples/analyse overflows the default thread stack on laravel-framework; it ran with RUST_MIN_STACK=268435456. Find the deep recursion or raise the stack in the corpus script. | todo |
| Analyse 3 follow-up. Re-export the `analyse/types/invalid-void-cast` fixtures with a PHP 8.5 oracle to confirm `cast.void` against a live run. The 8.4 oracle cannot parse `(void)`. | todo |
| Analyse 3 follow-up. Messages for nested abstract-trait prototypes can name the source trait rather than the trait that imports it. Competing overriding prototypes use lexical order rather than source order. | todo |
| Analyse 3 follow-up. Apply a trait alias's visibility (`foo as protected`) to the trait method that Pun walks. | todo |
| Analyse 4-5. Reach type inference and parity at levels 1-10. The five presets, strict-rules and the deprecation rules are in. `generics.unresolvable`, `generics.interfaceConflict` and the gap `2 Generics/ClassAncestorsRuleTest::testRuleExtends` are not done yet. On the corpus, last measured on Mago 1.57.0, pinkary, pest and larastan are exact for `generics.*` and `missingType.*`, and laravel-framework differs only in anonymous-class names. | todo |
| Analyse types (levels 1-9, `analyse/types/*`). These are left: accepts-reason tips; built-in template variance, which symbols.json lacks; constant-array keys in accepts; `@param` and `@return` PHPDoc on closures and arrow functions; property writes through offsets and list destructuring; set-hook parameter types; the level-3 param-out rules; built-in and dynamic throw types; `catch.neverThrown`, which needs implicit throw points; the too-wide param-out rules and the skipped too-wide property writes; `?->` isset messages; and the rest of level 4 and levels 5-9. The level gaps list the differences in Mago's inference. | todo |
| Analyse bug. Anonymous class names carry the scratch path (`Foo@anonymous/scratch/laravel-framework/src/...`), where PHPStan writes `Foo@anonymous/Illuminate/...`. This causes 68 `missingType` differences on laravel-framework. | todo |
| Analyse. crates/pun-phpstan/data/symbols.json is the Linux export, and constants such as MSG_* differ on macOS. The method `doc` and `propertyDocs` data came from a macOS run, though. Re-run `scripts/export-phpstan-symbols.php` on Linux to refresh that data and its php85 entries. | todo |
| Analyse 4-5. Make every analyse rule native. Six are left (§0; plan/rules.md §7). | todo |
| Analyse types2 (levels 2-9 on typed receivers). These are left, in the level gaps' "an-types2" block: closure parameters narrowed by the callable they are passed to, which needs Mago to intersect them with the expected callable's; constant-array key order; final `new` object types, because Mago's named objects carry no exactness; `Foo::class` of an unknown class; unresolved `@mixin T`; dynamic member names; asymmetric visibility on writes; and other differences in Mago's inference. | todo |
| Analyse (mapping). Re-link `fixed_by` from analyse/types/missing-param-type, missing-property-type and missing-return-type to the split lint type rules where one fits. | todo |
| Analyse (mapping). Consider dedicated home rules for identifiers that many classes emit (`class.notFound`, `missingType.iterableValue`), so that migrated ignores read naturally. | todo |
| Analyse (mapping). Revisit the Symfony and phpstanApi exclusions if the scope widens. | todo |
| Analyse 6. Build Larastan in with the seven improvements. | todo |
| Analyse 6 follow-up. Support aliases from dynamic config, provider and bootstrap code, programmatic AliasLoader changes, custom application paths and real-time facades. Keep the cold case-sensitive lookup order and the collisions with unloaded real classes, instead of activating aliases across the whole graph and giving real declarations precedence. | todo |
| Lint (from config). `pun migrate` writes Rector configurations as rule options, and the lint rules should read them. Analyse already reads its `[phpstan-parameters]` options through `Analyse::parameters`. | todo |
| Analyse (config). For a stub of an analysed class, Mago leaves a user-defined class unpatched (`apply_patches_pass`), while in PHPStan the stub wins. Stubs of vendor classes apply the same way in both. | todo |
| Analyse (config). `pun check` (run.rs) drops `Analysed.general`, which holds unmatched `[[analyse.ignore]]` entries without a file path, and doesn't stop on "No rules detected". `pun analyse` reports both. | todo |
| Analyse (config). bleedingEdge's behaviour toggles (`internalTag`, `checkGenericIterableClasses` and others) stay off. Rule-gating toggles follow the rule. Inference toggles (`unresolvedTemplateArguments`, `closureSignaturesFromUsages`) follow `[analyse] bleeding-edge`, which migrate writes for a bleedingEdge.neon include. Next, rerun Pinkary at `level: max` with Larastan and bleedingEdge against PHPStan. | todo |
| Analyse with PHPStan level 1 and `checkUninitializedProperties` against the `basic` preset, on laravel-framework. PHPStan reports `unset.possiblyHookedProperty` (Route.php:1568), which Pun misses, and Pun reports an extra `method.nameCase` (MySqlGrammar::compileFullText). | todo |

**Gate.** Pun reports the same errors as PHPStan and Larastan (file, line, identifier) on the corpus, at every preset.

### Step 4. `pun check` in one pass (plan/commands.md Build)

| Work | Status |
| --- | --- |
| Check 3 and 5. Parse each file once, with Mago's tree shared by lint and analyse and an index pass before checking. After `--fix` writes, re-index only the changed files. Today analyse re-reads every path. | todo |
| Check. Read each file once and share the source between format, lint and analyse, because `open` is on the critical path of lint's reader threads. pun-analyse needs a `run` that takes the sources of the analysed files. | todo |

**Gate.** `pun check --fix` on a pint.json project gives the same result as `pint`. On every corpus project it gives
the same result as running the three commands one after the other.

### Step 5. 1.0 (plan/foundations.md)

These are left for 1.0: the rule docs content (below), the name checks, signing and publishing. Pushpak decided that
they come after Step 4.

| Work | Status |
| --- | --- |
| Release. Submit https://github.com/shipfastlabs/pun on Packagist as shipfastlabs/pun, turn on its GitHub hook, mark punphp/pun abandoned with shipfastlabs/pun as the replacement, and confirm that new tags publish. | needs Pushpak |
| Release. On macOS, check the archive's attestation, `curl -fsSL https://punphp.com/install \| sh` and `pun --version`. On Linux and macOS, check `composer require --dev shipfastlabs/pun` once Packagist has the latest tag. Linux x86_64 is already checked. | needs Pushpak |
| Docs content. 361 of the 370 analyse rules have no summary. Only format/casts/no-short-bool has a why, and no rule has examples. Add prose and oracle-backed examples in mapping.toml in batches. | todo |
| Release notices. licenses/THIRD_PARTY_NOTICES.md carries the Zend Engine acknowledgment that the Zend sorting port requires. Advertising materials that mention its features or use need it too (Zend Engine License clauses 5 and 6). Check those materials before publication. | todo |

### Foundations, alongside every step (plan/foundations.md)

| Work | Status |
| --- | --- |
| Tests. On macOS, `php_helpers` in crates/pun-phpstan/tests/php.rs fails on two error offsets: `/a)/` gives 2 where PHP gives 1, and `/(?<1a>x)/` gives 4 where PHP gives 3. The linked pcre2 probably differs from PHP's PCRE2. | todo |
| CI. CLI polish item 7: a `script` check in CI and the skip message in tests/migrate.rs. | todo (stopped by Pushpak) |
| Harness. Add lint and analyse modes (plan/foundations.md §2 Build 2-3). pun-harness has only `format`. | todo |
| Oracle. A local PHP with pcre.jit=Off reports preg limit errors as 'Recursion limit exhausted', where PHP's default and Pun give 'JIT stack limit exhausted'. Run preg oracles with `-d pcre.jit=1`. | todo |
| Fixers. When `operators` holds an array, upstream binary_operator_spaces prints PHP's 'Warning: Array to string conversion' before the configure error. Pun prints only the error. | todo |
| Audit fixers-messages follow-up. Run scripts/cli-parity.sh on a bad fixer config to confirm the reworded configure errors end to end. | todo |
| Analyse (dev-null.sh, level max, Larastan 3.14). With `[analyse] bleeding-edge = true`, Pun and PHPStan 2.3.5 both report 0 errors. Without bleeding edge, these are left: OnboardingController misses `return.unusedType` (line 50) and prints `non-empty-array<mixed>` for `non-empty-array` (line 66). Also left are bleeding edge's sealed and unsealed array shapes (tests/fixtures/bleeding-edge a.php) and per-call closure return inference (`$g(1); $g(2)`). On pinkary, Pun reports an unused `$a` from `[$a, $b] = explode()` and an extra `function.alreadyNarrowedType` on `flatMap(fn (): array => $disk->allFiles())`. | todo |
| Perf. Analyse is slower than a warm PHPStan result cache and than Mago's analyser on larastan, laravel-framework and laravel-pint. These are the targets for the perf rounds. | todo |
| Perf analyse 1 (Pushpak). Find the slow mago-analyzer patch. WordPress's `wp-includes/ID3/module.audio-video.matroska.php`, which has 35 switches, is much slower in Pun's analyser than in Mago at every level. Bisect the PATCHES.md patches on that file, probably those for switch or loop handling. Fix the slow one or send it upstream, and keep the file as a speed regression fixture. | todo |
| Perf analyse 2. The rule walk (`walk` in `rules/driver.rs`) costs more CPU than the analyser's main pass. Profile the per-file setup that Pun rebuilds every time (`typed_expressions` and its collectors, the registry and the comments) and the rules that re-walk the AST. Fold the extra `infer::analyse` runs (`include_file.rs`, `arrays.rs`, `dead_code/conditions.rs`) into the main pass where possible. | todo |
| Perf release. Try fat LTO with `codegen-units = 1`, which is Mago's release profile, for `dist`. Measure the run time and the release build time. | todo |
| Perf direction. The lasting speedup is to run on upstream Mago with the hooks that Mago's maintainer offered, instead of on a patched fork. Perf analyse 1 and 2 are interim work. | todo |
| Perf lint. If the pun-lint tree walk grows with more rules, skip the leaf node kinds that no rule targets (DirectVariable, Keyword, LocalIdentifier, Terminator, LiteralString). A larger gain needs a cheaper tree walk in Mago, or rules that do not need a full ancestor stack. | todo |
| Perf lint. When we bump the Mago crates, rerun crates/pun-lint/tests/walk.rs. If Mago adds a node type, add a hook line in the walker macro and a fixture snippet. The test counts 221 node types, so it flags a missing one. | todo |
| Perf lint. If pun-cli gives pun-lint a mago_database File per source, call parse_file_borrowed_with_settings on it directly and drop the unsafe lifetime extension in `Linter::check`. | todo |
| Perf lint (macOS). `open` is slow per file and does not scale past 4 threads. openat through a held directory handle did not help. Check whether the com.apple.provenance xattr causes it; `xattr -d` cannot remove that attribute. If it is the cause, end users would not pay the cost. | todo |
| Perf (upstream Mago). Mago's parser takes most of lint's CPU time, its arena is many times the size of the source, and its populate step is a large share of analyse. Raise these upstream rather than in Pun. | todo |
| Perf lint. Ask upstream Mago to make mago-database's `notify` dependency optional, or to use the kqueue backend. Its FSEvents backend links CoreFoundation and CoreServices into every process. pun-cli's `--watch` would then need a notify backend that does not link CF, or it would load the backend lazily. | todo |
| Perf analyse. Scan PHPStan's API stub (phpstan-api.php) off the critical path. Running it with `rayon::join` beside the scan rounds stalled some runs for many minutes, so find the cause, in Mago's interner or in rayon, before retrying. | todo |
| Perf analyse. Walk psr-4 and psr-0 directories lazily, and read only the directories that a class lookup needs. | todo |
| Perf analyse. Load fewer files. Use a lexer-aware name scan that reads only code names and docblocks, and skip vendor method bodies. Skipping bodies needs a parity plan, because Mago infers assertions from single-return bodies. | todo |
| Coverage. The php_block_formatting.rs:221 exclusion in reports/COVERAGE.md is keyed by line number, so it moves with any edit above it. Key it by something stable. | todo |
| Coverage. Measure punphp (pun-cli) on Linux. Only the Linux-only pty tests reach the decline branch of migrate::announce. | todo |
| Audit item 46 follow-up. `pest/prefer-specific-expectations`, like its sibling Pest rules, skips `namespace\expect(..)`, which Mago fixes in the global namespace. Decide whether all Pest rules should accept it. | todo |
| Fixers. switch_continue_to_break decodes `continue 0X1F;` as octal, because it checks only the lowercase `0x` and `0b` prefixes. Upstream does the same, so keep it unless upstream changes. | todo |
| Audit item 55 follow-up. Switch the `{at}: ` prefix of to_fixer and the 'invalid constraint' prefix of constraint::lowest to `.with_context` once pun-cli/src/watch.rs prints `{e:#}`. | todo |
| Tests. crates/pun-cli/tests/cli.rs and output.rs fake read errors with mode 000. Assert the error only when std::fs::read really fails. | todo |
| Tests. crates/pun-tokens/tests/api.rs swaps the process panic hook. Use catch_unwind alone. | todo |
| Audit php-compat follow-up. An invalid PHP regex in a pint.json notPath or notName, such as an unknown modifier or a missing end delimiter, is a run error with PHP's message, as Pint fails too. Mention it on the docs config page. | todo |
| pun-phpstan. With the `n` modifier, `php_compat::preg_compile` prepends `(?n)`, so the error offset of `/(a)\1/n` is 5 where PHP says 4. Set PCRE2_NO_AUTO_CAPTURE, as the fixers' raw compile does. | todo |
| Tests. On macOS, PHP rejects a non-ASCII regex delimiter such as `§` as alphanumeric (locale isalnum), while php_compat::preg_parse reports an unknown modifier. Check glibc PHP, and add a case if they agree. | todo |
| Audit item 82 follow-up. `type_expression_parse_invalid` in docblock/tests.rs checks the message with `contains`. Assert the full message with oracle values. | todo |
| Audit item 39 follow-up. The types_content and types caches of docblock Annotation are RefCell clones per read. A OnceCell needs set_types and remove to take &mut self, which DocBlock's OnceCell<Vec<Annotation>> does not allow. | todo |
| Audit item 41 follow-up. Other patterns built from file content still go through Preg's cache, which never evicts: the comment pattern of no_unused_imports and method_chaining_indentation. Move them to the `_uncached` entry points. | todo |
| Oracle 2.3.1 follow-up. PHPStan 2.3 checks unused closure uses and constructor parameters by dataflow (`closure.unusedUseFlow`, `constructor.unusedParameterFlow`). A use or parameter that the code overwrites before any read is unused. Pun keeps the name check (levels/gaps.txt). | todo |
| Oracle 2.3.1 follow-up. Port PHPStan 2.3's scope and impure points. A `for` loop whose body always exits checks its condition once (tests/dead_code.rs GAPS). An expression that can throw an Error (`/`, `%`, sprintf(), strpos(), array_combine()) is not a noop. Port the PHPDoc-certain tips and the nullsafe short-circuits that terminate. Port class-constant access types: `T::CONFIG_*` is deferred and gives no unresolvable type. Port the inferred types in `return.type` messages (levels/gaps.txt). | todo |
| Oracle 2.3.1 follow-up. Port 2.3's template-type descriptions (CallMethodsRuleTest::testArrayShapeTemplateKey and testGenericsEmptyArray, OverridingMethodRuleTest::testBug9615). | todo |
| Oracle 2.3.1 follow-up. Close pun-phpstan's 2.3 type gaps (SIGNATURE_GAPS, PROBE_GAPS and SUPER_GAPS in tests/types.rs). corpus/larastan's config registers a service class that the oracle's Larastan v3.10.0 lacks, so tests/config.rs skips it. | todo |
| Oracle 2.3.1 follow-up. Add 2.3.1's dynamic throw types for built-in functions (get_class, printf, array_chunk, min/max, round, str_split, trigger_error, unserialize and the filter functions) as explicit throw points in dead_code/noop.rs. Port 2.3.1's new regression tests for the typed receiver, argument, property, offset and impossible-check rules, and var_names' `while (true)` loop scope (the last three blocks of levels/gaps.txt, and GAPS in tests/coverage.rs). | todo |
| Oracle rector 2.8.4 follow-up. Port `laravel/prefer-pivot-class`, which is rector-laravel's RelationTableStringToPivotClassRector. It resolves a model's table and joining table by running Laravel (`Model::getTable()`, `joiningTable()`, and `Str::plural`/`singular` through doctrine/inflector). `.oracle/rector-ecosystem` lacks `illuminate/support`, so the oracle cannot run the rule. The port needs the inflector ported and the oracle to install illuminate/support. The rule stays unported for the beta (Pushpak, 2026-11-24). | todo |
| Oracle 2.3.5 follow-up. Larastan 3.14's new rules are unported and missing from rules/upstream/phpstan-extensions.json and mapping.toml. Two are always on, and their parameters gate the rest. Regenerate the PHPStan and Larastan inventories and decide each rule. | todo |
| Oracle 2.3.5 follow-up. Port Larastan 3.14's changes to ported rules (tests/fixtures/larastan/gaps.txt, larastan-types/gaps.txt and GAPS in tests/laravel.rs). They cover relation-existence paths, the arrow-function bindings and forbidden services of `analyse/laravel/octane-compatibility`, the console kernel's registered and loaded commands, write types for custom casts, and the rewrite of schema aggregation: literal SQL statements, name resolution and arrow-function blueprints. | todo |
| Oracle 2.3.5 follow-up. `scripts/gen-phpstan-parameters.py` on 2.3.5 changes mapping.toml's `[phpstan-parameters]`. checkMaybeUndefinedVariables becomes `level = true`, phpVersion and the `fixer.*` parameters appear as rule options, and more `exceptions.*` and `reportMaybes*` rows appear. Decide which rows Pun takes before regenerating. | needs Pushpak |
| Oracle 2.3.5 follow-up. Pun finds an ignore entry's location only for NEON config files. An unmatched entry without a path in a `.php` config file or in pun.toml's `[[analyse.ignore]]` is still a general error. | todo |
| Oracle 2.3.5 follow-up. Port the type extensions of Larastan 3.11-3.14 (tests/fixtures/larastan-types/gaps.txt groups them by reason). They cover closure parameters typed `relation-of<TModel, TRelation>` or `builder-of<TModel, TRelation>` once TRelation is inferred, the return types of `Arr::get` and model serialization, `#[UseEloquentBuilder]` and `#[CollectedBy]` on traits and parents, config file resolution, the collection key changes, Redis and Auth driver types, and the rest that the file lists. | todo |
| Packages. Reach resolver parity (plan/packages.md §2.3, gaps 1 and 3). Compare `pun update` with `composer update` on every corpus project and on 20 recorded partial updates. Support `vcs`, `git` and `artifact` repositories and the root `filter.summary-url`. | todo |
| Packages. On pinkary, the resolver uses more memory than Composer. The arena keeps all 19,799 versions of the pool after the optimizer leaves the solver 1,789. | todo |
| Packages. The `time` field of `validate`. Composer parses it with PHP's `new \DateTime()` (timelib) and prints PHP's error for a value it can't read. Pun reads the forms that Composer documents and the ISO 8601 forms. It reports no error for any other value, and none for an impossible date in those forms such as `2020-13-01` (the `time` case in tests/validate.rs, and `time_outside_the_read_forms_is_no_error` in validate/loader.rs). We kept this and did not port timelib, because Packagist sets `time`, and it is not in composer.json. The other option is to port timelib's formats and messages. | needs Pushpak |
| Packages. `pun composer config` follow-up. Composer checks the file it wrote against its schema and, when the file doesn't pass, puts the old one back and prints the schema's errors. It also follows a JSON error with jsonlint's description. Once `pun composer validate` lands with its schema and jsonlint ports, use them for the `NEEDS_THE_SCHEMA` and `FIRST_LINE_ONLY` cases in crates/pun-cli/tests/config.rs. | todo |
| Packages. `php::float` writes a number of 1e17 or more in full (`100000000000000000000`), where PHP's `json_encode` writes `1.0e+20`. A composer.json with such a number in `extra` therefore gets a different content hash from Composer's (`content_hash` in crates/pun-packages/src/lock.rs). The same writer produces installed.json and the lock file. Port PHP's float output (`serialize_precision` -1) and check each writer against Composer. | todo |
| Packages. Workspace follow-ups (plan/packages.md §7.1). Make the stale-lock check count the members' requirements, add `--workspace` to run-script, check, format, lint and analyse, and add the validate checks for diverging constraints. | todo |
| Packages. Plugin parity (plan/packages.md §2.3, gap 2). Send the package, installer, pool and download events through the plugin host. Support custom installer paths (composer/installers), plugin commands and the allow-plugins prompt, and port the extension-installer and phpcodesniffer-composer-installer. | todo |
| Packages. Cold install speed (plan/packages.md §3.4). Stream downloads into extraction, write each file once, make fewer link syscalls, and use HTTP/2. | todo |
| Packages. Read Composer repositories in the v1 format (packages or `includes` inline, no `metadata-url`), which Composer reads and Pun refuses in `pun install`, `update` and `create-project`. `create-project --repository=<file>.json` with such a file is one case. | todo |
| Packages. Check the root composer.json on load as Composer's `ValidatingArrayLoader` does: Composer exits 1 on, for example, `replace.Acme/Part is invalid, it should not contain uppercase characters`, where `pun install`, `update` and `create-project` accept the root. | todo |
| Extensions (plan/extensions.md Migration). Step 5.4, node callbacks and `finish` in `AnalyseExtension`, is next. Then come step 6, the mapping fragments, together with step 7, the `crates/pun-ext-*` crates. | doing |
| Later. LSP, `pun run` and `pun test`, and native Blade as the default. | after 1.0 |
| Later. Analyse 7, the typing of Pest and PHPUnit (analyse.md §9). | after 1.0 |
| Audit item 17 follow-up. Take identifiers as &'static str, with no format! in names.rs, and assert in tests/rules.rs that IDENTIFIERS lists every identifier a rule reports. | todo |
| Oracle. The Composer project in .oracle/phpstan has symfony/polyfill-php85, so PHPStan run from it knows array_first() and similar functions at phpVersion 80400. Take the expectations for built-in symbols from the standalone phar, run outside a Composer project. | todo |

## 4. Open questions

1. **After 1.0.** Are `pun run` and `pun test` part of 1.0 or after it?
2. **`--remove-tools` in migrate.** Should migrate offer to remove Pint, PHPStan and Rector from composer.json? The
   default is no, because the future `pun-migrate` agent skill makes workflow changes.

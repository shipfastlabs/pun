# Plan: the package manager (`pun install`, `pun update`, `pun require`, `pun remove`, `pun composer`)

Pun installs a PHP project's dependencies with the same result as Composer, in much less time. Two goals rule every
change here. Composer parity (§2) never drops, and speed (§3) only rises. §4 holds the decided behaviour, §5 the
crates, §6 the decisions, §7 the features beyond Composer, and §8 the open questions.

## 1. The commands

| Command | Composer | What it does |
| --- | --- | --- |
| `pun install` | `composer install` | Installs from composer.lock. When there is no lock, it resolves and writes one first |
| `pun update [packages]` | `composer update` | Resolves again, writes composer.lock and installs |
| `pun require <pkg[:constraint]>` | `composer require` | Adds the package to composer.json, then runs a partial update |
| `pun remove <pkg>` | `composer remove` | Removes the package from composer.json, then runs a partial update |
| `pun composer <command>` | `composer <command>` | Runs every other Composer command (§2.3) |

`pun composer install` and `pun install` are the same command. A `pun composer` command that Pun has not built is a
run error (exit 2) that names the command. Pun never shells out to the Composer CLI.

## 2. Composer parity

### 2.1 The bar

Composer 2.11.2 is the oracle, and `scripts/oracle.sh` installs it into `.oracle/composer`. Parity means the same
**result**, not the same screen:

- Files are byte-identical. This covers composer.lock, the edits to composer.json, and the whole `vendor/` tree with
  its contents, modes, symlinks, `vendor/composer/*` and the `vendor/bin` proxies.
- Pun makes the same decisions: the versions the resolver picks, conflicts included, which plugins load, and which
  scripts run in which order.
- Pun gives the same data and exit codes. It accepts every option Composer takes, `--format=json` keeps Composer's
  field names, and the exit codes match. The one exception is a run error, which exits 2 where Composer exits 1
  (output.md).
- The human output is Pun's own (Pushpak). It is shorter and shows phases and timings. Agent mode is compact.

### 2.2 How parity is proven

Every expectation comes from Composer's own output, never from Pun's:

- Recorded cases per command. `scripts/export-<command>-cases.py` runs Composer 2.11.2 in scratch projects and writes
  `crates/pun-cli/tests/fixtures/<command>.json`. The tests replay the cases on Pun and compare data and exit codes.
- Composer's own fixtures. Pun exports the 231 installer fixtures (`tests/Composer/Test/Fixtures/installer/*.test`),
  the autoload fixtures and composer/semver's tests to JSON.
- Whole projects. `pun install` and `composer install` run from the same lock on scratch copies and give identical
  `vendor/` trees, and `pun update` writes the same lock from the same composer.json.
- Not built yet. A CI job would run `scripts/install-parity.sh <project>` over every corpus project, so CI fails on
  the day a parity loss lands.

### 2.3 Where parity stands

| Area | Status |
| --- | --- |
| Plugins | Script events through the plugin host; native `pestphp/pest-plugin` and `php-http/discovery` |
| The resolver | 158 of the 231 installer fixtures pass (102 compared on the whole lock) |
| `pun update`, `require`, `remove` | Pinkary's lock matches; the other corpus projects not yet checked |
| Read commands | `validate`, `config`, `licenses`, `check-platform-reqs`, `suggests`, `fund`, `show`/`info`, `outdated`, `depends`/`why`, `prohibits`/`why-not`, `audit`, `status` |
| Write commands | `run-script`, `exec`, `reinstall`, `bump`, `create-project` |

These are the gaps, cheapest and most used first:

1. Resolver. The 73 installer fixtures that fail still need fixing. `pun update` still needs checking on every corpus
   project and on 20 recorded partial updates (`--with-dependencies`, `--with-all-dependencies`, `--prefer-lowest`,
   `--minimal-changes`).
2. Plugins. The plugin host does not yet pass the package, installer, pool and download events. Also missing are
   custom install paths (composer/installers), plugin commands (`pest:dump-plugins`), the interactive allow-plugins
   prompt, and native ports of `phpstan/extension-installer` and `dealerdirect/phpcodesniffer-composer-installer`.
3. Repositories. Pun lacks `vcs`, `git` and `artifact` repositories, Composer repositories in the v1 format
   (packages inline, no `metadata-url`) and the root `filter.summary-url`. `svn`, `hg`,
   `fossil` and `perforce` are not planned.
4. `--locked` and `--offline` are not built (§7.3).
5. Pun has not built these commands: `init`, `global`, `search`, `clear-cache`, `diagnose`,
   `browse`/`home`, `archive`, `about`, `completion`, `policy`, `repository`.
6. Some commands are partial. Still missing are `show --all` and `--available`, the cooldown in `show --latest` and
   `outdated`, `status` for hg, fossil and svn checkouts, `reinstall` from source, and `"lock": false` in every
   command.
7. Source installs. Pun cannot yet install a package that has no dist archive from git, as Composer's
   `--prefer-source` does.

### 2.4 Staying current

- Pun follows Composer's minor releases, as it follows PHPStan's. For each one we bump the oracle, record every case
  file again, and fix each difference before the release (Pushpak).
- A new command lands only with its recorded cases. A fix lands with a case that fails without it.
- The plugin host runs the same pinned phar as the oracle, so a plugin sees the same Composer that Pun matches.

## 3. Speed

### 3.1 The goal

Every install path is faster than Composer's, on the same machine and the same lock, with no loss of parity. We
measure speed only to compare two versions of Pun, and we publish no figures (PLAN.md §2).

| Path | What it does |
| --- | --- |
| Cold install | Starts with empty caches, then downloads, checks, extracts, links and writes the autoloader |
| Warm install | Starts with the archives cached and no `vendor/` |
| No-op install | Nothing changed since the last install |
| Resolve | There is no lock, so Pun loads metadata, builds the pool and runs the solver |
| Dump autoload | Runs `dump-autoload --optimize` |

### 3.2 How it is measured

`BENCH=install scripts/bench.py` times every path on a Laravel skeleton and the corpus, using the `profiling` build.
Wall time on a shared machine is noisy, so each change also reports CPU time (user and sys) and syscall counts from
`strace -c`, which are stable. Each change shows that the `vendor/` tree is unchanged byte for byte.

### 3.4 Next, by expected gain on a cold install

Each step lands with its CPU time and syscall counts before and after, and with an unchanged `vendor/` tree.

1. Stream each download into extraction, instead of holding the whole archive before Pun writes the first file. Hash
   the archive on the way. Pun still checks the lock's `shasum` before it moves the package into place.
2. Write each file once on a cold install. Extract straight into the store and link once, without the temporary tree,
   and write Composer's cache copy of the archive in the background.
3. Make fewer syscalls when linking. Reuse directory handles (`linkat`, `mkdirat` relative to an open directory) and
   skip the `stat` of a file just written.
4. Use HTTP/2 for Packagist and dist hosts, so 109 packages share a few connections instead of 48 handshakes.
5. For resolve, load only the metadata the pool needs, in parallel, and skip unchanged files by their cached
   `last-modified`.
6. For autoload, write the `vendor/composer/` files in parallel and skip the ones whose content is unchanged.

## 4. The decided behaviour

- composer.json and composer.lock hold the dependencies. `require` and `remove` edit composer.json in place and keep
  its formatting. pun.toml holds only Pun's own settings (`[workspace]` and the tooling sections), and a composer.json
  section in pun.toml is a config error (exit 2). `pun migrate` does not touch composer.json or composer.lock.
- `vendor/` has Composer's layout and is byte-identical to what Composer 2 writes. `ClassLoader.php` and
  `InstalledVersions.php` are Composer's own files, and Pun embeds them with Composer's MIT notice.
- Pun resolves as Composer does. The solver follows Composer's SAT solver and policy. Pun's conflict message is its
  own human output over the same problem set.
- Pun reads Composer's environment: `COMPOSER_HOME`, `COMPOSER_CACHE_DIR` (one cache shared with Composer),
  `auth.json` in the project and in the home directory, `COMPOSER_AUTH`, `config.platform`, `minimum-stability`,
  `prefer-stable`, `preferred-install`, `vendor-dir`, `bin-dir`, `optimize-autoloader`, `classmap-authoritative`,
  `apcu-autoloader`, `sort-packages`, `allow-plugins`, `process-timeout`, `allow-missing-requirements`, `audit` and
  `policy`.
- Pun supports these repositories: Packagist (v2), any Composer repository (Private Packagist, Satis), `path`,
  `package`, `vcs`/`git`/`github`/`gitlab` and `artifact`.
- The platform is the system PHP's. Pun asks it once for its version and extensions, unless `config.platform` says
  otherwise. Scripts run on that PHP.
- Plugins work as they do under Composer, through a plugin host. The host is a PHP process that runs the pinned
  `composer.phar`, which Pun downloads once with its checksum and does not bundle. The host builds a real `Composer`
  object from the files Pun wrote, activates the allowed plugins, and dispatches every event Composer fires, in
  Composer's order. When a plugin changes Pun's work, for example with a pool filter, an install path, a gated
  operation or a rewritten URL, the host sends the change back. The host starts only when an allowed plugin with no
  native port subscribes to an event the command fires, and it starts once per command. Pun has native ports only for
  plugins that every Laravel project has, and uses each one only when its parity test against that plugin version
  passes.

## 5. Crates

- `pun-packages` holds versions and constraints, the lock, the resolver (`resolver/`), downloads through Composer's
  cache and auth (`fetch.rs`), the autoload dump, bin proxies, scripts, the native plugin ports (`plugins.rs`), the
  store (`store.rs`), the plugin host (`plugin_host.rs`, `assets/plugin-host.php`), the read commands (`query.rs`) and
  the manifest edits (`manifest_edit.rs`). Resolver and installer tests run on recorded metadata (`tests/fixtures`).
- `pun-config` reads composer.json (`manifest.rs`) and runs detection on it and on composer.lock (`composer.rs`).
- `pun-cli` holds the commands (`install.rs`, `update.rs`, `composer*.rs`, `x.rs`, `workspace.rs`, `self_update.rs`),
  their output, and the recorded Composer cases (`tests/fixtures/*.json`).

## 6. Decisions

- The top-level verbs are `install`, `update`, `require` and `remove`, and `pun composer <command>` covers the rest
  (Pushpak).
- `composer.json` and `composer.lock` are the source of truth, and Pun supports every Composer feature they carry
  (Pushpak). There is no pun.lock. Pun-only install settings go in pun.toml when they are built (§7).
- Pun gives the same result, not the same output. It matches Composer's files, decisions, data, options and exit
  codes, and its human output is its own (Pushpak).
- Pun follows Composer's solver, not PubGrub, so the lock matches Composer's (AGENTS.md "Match the upstream tool").
- The solver runs on the pool after Composer's pool optimisation. When that pool has no solution, the solver runs
  again on the whole pool, so the problems name every version that Pun loaded (assistant's call).
- Pun revalidates metadata files on every resolve, as Composer does, although Packagist sends `max-age=900`. A release
  tagged a minute ago must be resolvable (assistant's call).
- Composer plugins must work (Pushpak). Every allowed plugin runs through the plugin host on Composer's own classes,
  and native ports only speed up the common ones.
- No phast code is copied (Pushpak). phast (github.com/phast-sh/phast) is a speed benchmark and a reference for ideas
  only; its own manifest, lock and autoloader are not what Pun ships. Composer's own files that `vendor/` must contain
  (`ClassLoader.php`, `InstalledVersions.php`) and the phar the host runs keep Composer's MIT notice.
- `@composer` in a script runs the `composer` on the PATH until `pun composer` has the command (assistant's call).
- `pun self-update` replaces a standalone install with the latest release. Composer updates a copy that Composer
  installed (Pushpak).
- Composer 2.11.2 is the pinned oracle, and the plugin host runs that same phar. Pun follows Composer's minor releases
  as it follows PHPStan's (Pushpak).
- A fresh clone needs no Composer. The standalone installer (`curl -fsSL https://punphp.com/install | sh`) gives a
  global `pun` that runs `pun install` (Pushpak).
- A speed change never trades away parity. It lands only with an unchanged `vendor/` tree and lock (Pushpak).

## 7. Beyond Composer

Every feature here keeps `vendor/` as Composer writes it, and a feature that is not used changes nothing Pun writes.
Settings that Composer has no key for live in pun.toml.

1. Workspaces, for monorepos.
   - The root `pun.toml` opts in with `[workspace] members`, a list of globs. Each member is a directory with its own
     composer.json and a `name`. Pun adds a `path` repository per glob and requires each member at `*@dev` in memory.
     It writes nothing to the root composer.json.
   - There is one composer.lock and one `vendor/` at the root. Members install as path packages through symlinks, and
     every member's `require` joins one resolution.
   - Every command finds the workspace root by walking up the directory tree, so `pun install` works in any member.
   - `-p <member>` picks members by name or glob. Inside a member, that member is the default.
   - These parts are not built: `pun workspace init`; `require` reusing the constraint other members already have;
     `run-script --workspace` in dependency order; `--workspace` for `check`, `format`, `lint` and `analyse`;
     `validate --workspace` for diverging constraints.
2. A shared file store. Pun extracts each dist archive once into `$PUN_CACHE_DIR/store/v1/`, keyed by its type, URL,
   reference, checksum and the umask, and gives `vendor/` hardlinks to it. The second project that needs a package
   version installs it without a download, an extraction or more disk space.
   - When a hardlinked file in `vendor/` is edited in place, Pun notices from its modification time, and the store
     extracts the package again. `--link-mode=clone` (copy-on-write where the filesystem supports it) and `copy`
     avoid sharing. The flag or `PUN_LINK_MODE` sets the mode. A pun.toml key for it is not built.
3. `--locked` and `--offline`. These are not built. `pun install --locked` fails when there is no composer.lock or its
   `content-hash` does not match composer.json, where Composer only warns. It is the default when `CI` is set.
   `--offline` resolves and installs from the cache only, and names the first package it cannot find.
4. `pun x`, also as `punx`. It runs a package's binary from a cached scratch project without touching the current
   project.
5. A minimum release age. This is not built. It makes the resolver ignore versions published more recently than that
   age, to guard against compromised releases. It is off by default, because with it `pun update` can pick older
   versions than Composer does.
6. Patches. These are not built. `pun patch <package>` and `pun patch --commit <dir>` write a diff to `patches/` and
   list it under `extra.patches` in the format that `cweagans/composer-patches` reads, so the same patch applies
   under Composer.

## 8. Open questions (needs Pushpak)

1. Which §7 features land before 1.0. The proposal is `--locked` and `--offline` now, and the rest after 1.0.
2. Which §2.3 commands land before 1.0. The proposal is `init`, `create-project`, `clear-cache` and `search`, and the
   rest after 1.0.

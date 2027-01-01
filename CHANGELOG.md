# Changelog

## 0.5.4 (2027-01-01)

**Before you upgrade:** `pun analyse` is closer to PHPStan and Larastan again, so it drops many false errors and can also report errors it missed before.

### Features

- **serve:** keep a Laravel or Symfony app in memory between requests with `pun serve --worker`
- **php:** run a script with PHP's JIT using `pun --jit`, for long calculations
- **packages:** add `composer search` (#395)
- **packages:** give Composer plugins the installer, `pre-operations-exec` and script events, so `composer create-project symfony/skeleton` works
- **analyse:** resolve `static::FOO` and `T::FOO` in PHPDoc types from the class a method is called on (#601)

### Fixes

- **packages:** keep a package's terminal control codes out of every Composer command, so its metadata can't change what you see
- **packages:** run a project's `pre-operations-exec` script, and send the events of `composer reinstall` as Composer does
- **composer:** download Pun through a proxy that needs a login (#582)
- **analyse:** fix dozens of differences from PHPStan and Larastan, in conditional return types, generics, class-strings, `isset()` and `empty()`, loops, inherited PHPDoc and Eloquent builders
- **analyse:** load the test case that `tests/Pest.php` binds when you analyse a single test file (#581)
- **lint:** leave by-reference variables alone in five rules (#579)
- **lint:** keep an `if` after an `instanceof` of two unknown classes (#578)
- **format:** format faster

## 0.5.3 (2026-12-29)

**Before you upgrade:** `pun analyse` is closer to PHPStan and Larastan, so it drops many false errors and can also report errors it missed before, such as a misspelled relation in `load()` or `withCount()`.

### Features

- **analyse:** print the last result again when nothing changed since the last run; `--no-cache` analyses anyway
- **analyse:** check relation names in every query, `load` and aggregate method, including dotted paths, as Larastan does (#408)
- **analyse:** type `Arr::get()` and `Arr::pull()` from the array's shape, and report a key that can't exist (#425)
- **analyse:** support `PHPStan\dumpNativeType()` (#484)
- **analyse:** take `undefined/variable` in `[analyse.rules]` (#486)
- **packages:** add `composer browse` (`home`), `composer policy` and `composer about` (#392, #393)
- **packages:** show a package from the repositories with `composer show --all` and `--available` (#398)
- **release:** show a changelog on the GitHub release (#389)

### Fixes

- **analyse:** fix dozens of differences from PHPStan and Larastan, in Eloquent models and builders, collections, generics, closures, array shapes, `@phpstan-assert`, throw types, `SimpleXMLElement` and class-strings
- **analyse:** report a static call that only `__callStatic` backs, as Larastan does (#406)
- **analyse:** turn the `laravel` extension on for a project with `larastan/larastan` but without `laravel/framework`
- **format:** add only the imports Pint keeps (#390)
- **lint:** skip the `_ide_helper` files Pint skips (#407)
- **serve:** use PHP's own server when FrankenPHP's download isn't the build Pun checked, instead of stopping
- **packages:** turn on the options that Composer's environment variables turn on, such as `COMPOSER_NO_DEV`
- **packages:** lay out `--format=json` as Composer does
- **packages:** refuse unknown options and wrong arguments with Composer's messages
- **packages:** show an older `--latest` version when the installed one needs another PHP version
- **packages:** stop `composer create-project` without a package where there is no `composer.json` (#394)

## 0.5.2 (2026-12-25)

**Before you upgrade:** `pun install`, `update`, `require` and `remove` now stop on a `composer.json` that composer refuses, such as one with an invalid package name or constraint.

### Features

- **packages:** report the packages still in the cooldown in `composer audit`
- **packages:** apply the cooldown to the latest versions in `composer show --latest` and `composer outdated`
- **packages:** read composer repositories and dist archives from `file://` urls and paths
- **packages:** add `composer clear-cache`
- **packages:** add `composer global`
- **packages:** check `composer.json` as composer does before a command runs, and accept shortened command names
- **packages:** open `composer.json` or `auth.json` in an editor with `composer config --editor`
- **packages:** say when the plugin host downloads composer

### Fixes

- **packages:** give up on a server that stops answering, instead of waiting forever
- **packages:** ask a repository only about the packages it lists
- **packages:** check what `composer config` writes against composer's schema, and put the file back when it is refused
- **packages:** take `--no-plugins` and `--no-scripts` before the composer command
- **packages:** run a script's own command under `--no-scripts` as composer does
- **packages:** read and write package dates as composer does
- **packages:** match composer's json in `show` and `outdated` for release ages, licenses and empty maps
- **packages:** describe the platform packages as composer does in `composer show --platform`
- **packages:** leave composer's cache alone when it is read-only
- **self-update:** end a `self-update` or FrankenPHP download when its server goes silent
- **analyse:** read array shape and `class-string` offsets as phpstan does
- **migrate:** keep `class_keyword`, which a native lint rule runs

## 0.5.1 (2026-12-24)

### Features

- **packages:** read vcs, git, github and gitlab repositories
- **analyse:** support generic type aliases
- **analyse:** resolve templates declared by array keys
- **analyse:** type Pest's higher-order expectations
- **analyse:** resolve facade calls through getFacadeAccessor()

### Fixes

- **packages:** list alias versions in installed.php
- **analyse:** keep the benevolent key of a merged collection
- **analyse:** keep the array shapes of a union apart
- **analyse:** keep benevolent values of an array without constant keys
- **analyse:** skip type checks on an already narrowed call

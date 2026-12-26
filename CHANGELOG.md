# Changelog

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

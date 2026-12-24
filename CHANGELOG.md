# Changelog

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

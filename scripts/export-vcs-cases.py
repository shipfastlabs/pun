#!/usr/bin/env python3
"""Records Composer on version control repositories, offline.

- crates/pun-cli/tests/fixtures/vcs.json: commands on projects whose repositories are local git repositories (by path,
  `file://`, http with a login, or as GitHub's with the API off) and a GitLab project served over http. The fixture
  keeps the steps that build each git repository (its commits have fixed dates, so fixed hashes), and after each
  command the exit code, composer.lock and what is in vendor/.
- crates/pun-packages/tests/fixtures/vcs-github.json: `composer update` on repositories of GitHub's API, whose pages a
  proxy answers in api.github.com's place, with the lock it writes.

`{dir}` stands for the case's directory and `{port}` for the server's port. Composer 2.11.2 is .oracle/composer.

Run: scripts/export-vcs-cases.py
"""

import base64
import http.server
import json
import os
import re
import shutil
import socketserver
import ssl
import subprocess
import tempfile
import threading
import urllib.parse

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
COMPOSER = os.path.join(ROOT, ".oracle/composer/composer.phar")
CLI_OUT = os.path.join(ROOT, "crates/pun-cli/tests/fixtures/vcs.json")
GITHUB_OUT = os.path.join(ROOT, "crates/pun-packages/tests/fixtures/vcs-github.json")

GIT_ENV = {"GIT_AUTHOR_NAME": "A", "GIT_AUTHOR_EMAIL": "a@example.com", "GIT_COMMITTER_NAME": "A",
           "GIT_COMMITTER_EMAIL": "a@example.com", "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1",
           "GIT_SSH_COMMAND": "false"}


def write(path, value):
    return {"write": path, "content": value if isinstance(value, str) else json.dumps(value)}


def commit(n, *writes):
    """The writes, then a commit on day `n`."""
    day = f"2024-01-{n:02}T10:00:00+0200"
    return [*writes, {"git": ["add", "-A"]}, {"git": ["commit", "-q", "--allow-empty", "-m", f"c{n}"], "date": day}]


def git(*args):
    return {"git": list(args), "date": "2024-02-01T00:00:00+0000"}


LIB = {"name": "acme/lib", "description": "A lib", "autoload": {"psr-4": {"Acme\\": "src/"}}}
NEXT = {**LIB, "extra": {"empty": {}, "list": [], "branch-alias": {"dev-main": "2.x-dev"}}, "require": {"php": ">=7.2"},
        "support": {"docs": "https://example.com/é"}, "suggest": {"b/b": "self.version", "a/a": "x"}}

# The git repositories, by the steps that build them.
REPOSITORIES = {
    "lib": [
        git("init", "-q", "-b", "main"),
        *commit(1, write("composer.json", LIB), write("src/A.php", "<?php\nnamespace Acme;\nclass A {}\n")),
        git("tag", "v1.0.0"), git("tag", "-a", "-m", "x", "release-1.1.0"), git("tag", "nightly"),
        *commit(2, write("src/B.php", "<?php\nnamespace Acme;\nclass B {}\n")),
        git("tag", "1.2.0-beta1"), git("branch", "1.x"), git("branch", "v3"),
        # A version in composer.json: the tag must agree with it, and `v1.3` is 1.3.0 again.
        *commit(3, write("composer.json", {**LIB, "version": "1.3.0", "time": "2020-02-03 04:05:06"})),
        git("tag", "v1.3.0"), git("tag", "v1.3"), git("tag", "v1.3.1"),
        *commit(4, write("composer.json", "{")), git("tag", "v1.4.0"), git("branch", "broken"),
        *commit(5, write("composer.json", {**LIB, "require": {"php": "nonsense!"}})), git("tag", "v1.4.1"),
        *commit(6, {"delete": "composer.json"}), git("tag", "v1.5.0"),
        *commit(7, write("composer.json", NEXT)), git("tag", "v1.6.0-dev"), git("branch", "feature/x#1"),
        *commit(8, write("README.md", "# lib\n")),
    ],
    # The default branch is not `main`, and the package had another name.
    "dep": [
        # The file is no program on disk, and is one in the repository.
        git("init", "-q", "-b", "develop"), git("config", "core.fileMode", "false"),
        *commit(1, write("composer.json", {"name": "acme/old", "require": {"acme/lib": "^1.0"}})), git("tag", "0.1.0"),
        *commit(2, write("composer.json", {"name": "acme/dep", "require": {"acme/lib": "^1.1"}, "bin": ["bin/dep"]}),
                write("bin/dep", "#!/bin/sh\necho dep\n"), git("add", "-A"), git("update-index", "--chmod=+x", "bin/dep")),
        git("tag", "0.2.0"), git("branch", "0.2"),
        *commit(3, write("CHANGES", "3\n")),
    ],
    "fork.git": [
        git("init", "-q", "-b", "master"),
        *commit(1, write("composer.json", {"name": "acme/fork", "type": "library"})), git("tag", "v2.0.0"),
        *commit(2, write("a.txt", "a\n")),
    ],
    "empty": [git("init", "-q", "-b", "main"), *commit(1, write("README", "no package\n")), git("tag", "v1.0.0")],
    "new": [git("init", "-q", "-b", "main")],
    # The default branch's composer.json has no name, so each version has its own.
    "odd": [
        git("init", "-q", "-b", "main"),
        *commit(1, write("composer.json", {"name": "acme/odd", "dist": {"type": "zip", "url": "https://example.com/odd.zip"}})),
        git("tag", "v1.0.0"), *commit(2, write("composer.json", "{}")), git("tag", "v1.1.0"),
        *commit(3, write("composer.json", "0")), git("tag", "v1.2.0"),
        *commit(4, write("composer.json", {"name": "acme/odd", "version": 13})), git("tag", "v1.3.0"),
        *commit(5, write("composer.json", {"description": "no name"})),
    ],
    # `lib` as a server has it: ../pub.git and ../pub.
    "served": [git("clone", "-q", "--bare", "../lib", "../pub.git"), git("-C", "../pub.git", "update-server-info"),
               git("clone", "-q", "--bare", "../lib", "../pub"), git("-C", "../pub", "update-server-info")],
}

NEW_TAG = {"in": "lib", "steps": [*commit(9, write("src/C.php", "<?php\nnamespace Acme;\nclass C {}\n")), git("tag", "v1.7.0")]}


def vcs(url, **extra):
    return {"type": "vcs", "url": url, **extra}


LOCAL, DEP = vcs("../git/lib"), vcs("../git/dep")
OTHER = {"type": "package", "package": [{"name": "acme/lib", "version": "1.9.0", "type": "metapackage"},
                                        {"name": "acme/other", "version": "1.0.0", "type": "metapackage"},
                                        {"name": "acme/other", "version": "1.1.0", "type": "metapackage"}]}
NO_INSTALL = ["update", "--no-install"]


def case(repositories, require, *commands, files=None, **manifest):
    return {
        "composer.json": {"repositories": [*repositories, {"packagist.org": False}], "require": require, **manifest},
        "files": files or {},
        "commands": [c if isinstance(c, dict) else {"args": c} for c in commands or [NO_INSTALL]],
    }


GITLAB_CONFIG = {"secure-http": False, "gitlab-domains": ["127.0.0.1:{port}"]}
HTTP = {"secure-http": False}
LOGIN = {"auth.json": {"http-basic": {"127.0.0.1:{port}": {"username": "alice", "password": "s3cr3t/p@ss"}}}}
OFFLINE = {"COMPOSER_DISABLE_NETWORK": "1"}
TOKEN = {"auth.json": {"gitlab-token": {"127.0.0.1:{port}": "gl-s3cr3t"}}}

SERVED = {"type": "git", "url": "http://127.0.0.1:{port}/git/lib/.git"}
FORK = "https://github.com/acme/fork"


def lock(version, **source):
    """A lock of acme/lib from `source`, as an older Composer or a person may have written it."""
    package = {"name": "acme/lib", "version": version, "source": {"type": "git", **source}, "type": "library"}
    return {"composer.lock": {"content-hash": "0" * 32, "packages": [package], "packages-dev": [], "aliases": [],
                              "minimum-stability": "stable", "stability-flags": {"acme/lib": 20}, "prefer-stable": False,
                              "prefer-lowest": False, "platform": {}, "platform-dev": {}, "plugin-api-version": "2.9.0"}}


CASES = {
    "tag": case([LOCAL], {"acme/lib": "^1.0"}),
    "lowest": case([LOCAL], {"acme/lib": "^1.0"}, [*NO_INSTALL, "--prefer-lowest"]),
    "beta": case([LOCAL], {"acme/lib": "1.2.*@beta"}),
    "default-branch": case([LOCAL], {"acme/lib": "dev-main"}),
    "branch-alias": case([LOCAL], {"acme/lib": "2.x-dev"}),
    "numeric-branch": case([LOCAL], {"acme/lib": "1.x-dev"}),
    "prefixed-branch": case([LOCAL], {"acme/lib": "v3.x-dev"}),
    "hash-branch": case([LOCAL], {"acme/lib": "dev-feature/x+1"}),
    "inline-alias": case([LOCAL, DEP], {"acme/lib": "dev-feature/x+1 as 1.2.5", "acme/dep": "^0.2"}),
    "reference": case([LOCAL], {"acme/lib": "dev-main#0123456789012345678901234567890123456789"}),
    "minimum-stability": case([LOCAL], {"acme/lib": "*"}, **{"minimum-stability": "dev"}),
    "prefer-stable": case([LOCAL], {"acme/lib": "*"}, **{"minimum-stability": "dev", "prefer-stable": True}),
    "skipped-tags": case([LOCAL], {"acme/lib": "1.3.1 || 1.4.0 || 1.4.1 || 1.5.0 || 1.6.0"}),
    "several": case([LOCAL, DEP, vcs("../git/fork.git")], {"acme/dep": "^0.1@dev", "acme/fork": "*"}),
    "renamed": case([LOCAL, DEP], {"acme/dep": "0.1.0"}),
    "develop": case([LOCAL, DEP], {"acme/dep": "dev-develop"}),
    "canonical": case([LOCAL, OTHER], {"acme/lib": "^1.0"}),
    "not-canonical": case([vcs("../git/lib", canonical=False), OTHER], {"acme/lib": "^1.0"}),
    "later": case([OTHER, LOCAL], {"acme/lib": "^1.0"}),
    "only": case([vcs("../git/lib", only=["acme/dep"]), OTHER], {"acme/lib": "^1.0"}),
    "exclude": case([vcs("../git/lib", exclude=["acme/li*"]), OTHER], {"acme/lib": "^1.0"}),
    "exclude-unread": case([vcs("../git/missing", exclude=["acme/*"]), OTHER], {"acme/lib": "^1.0"}),
    "only-branches": case([vcs("../git/lib", **{"only-branches": ["1.*"]})], {"acme/lib": "v3.x-dev || 1.x-dev"}),
    "only-branches-out": case([vcs("../git/lib", **{"only-branches": ["1.*"]})], {"acme/lib": "v3.x-dev"}),
    "exclude-branches": case([vcs("../git/lib", **{"exclude-branches": ["feature/*"]})], {"acme/lib": "dev-feature/x+1"}),
    "file-url": case([vcs("file://{dir}/git/lib")], {"acme/lib": "^1.0"}),
    "dot-git": case([{"type": "git", "url": "{dir}/git/lib/.git"}], {"acme/lib": "^1.0"}),
    "missing-path": case([vcs("../git/missing.git")], {"acme/lib": "^1.0"}),
    "not-a-repository": case([vcs("../git")], {"acme/lib": "^1.0"}),
    "no-package": case([vcs("../git/empty")], {"acme/lib": "^1.0"}),
    "option-url": case([{"type": "git", "url": "--upload-pack=touch {dir}/pwned"}], {"acme/lib": "^1.0"}),
    "ext-url": case([{"type": "git", "url": "ext::sh -c touch% {dir}/pwned"}], {"acme/lib": "^1.0"}),
    "insecure": case([{"type": "git", "url": "http://127.0.0.1:{port}/git/lib/.git"}], {"acme/lib": "^1.0"}, files=LOGIN),
    # GitHub's repositories with git alone: an `insteadOf` in git's config leads github.com/acme/ to the local ones.
    "github-no-api": case([vcs("https://github.com/acme/fork", **{"no-api": True})], {"acme/fork": "dev-master"}),
    "github-config": case([{"type": "github", "url": "https://github.com/acme/fork.git"}], {"acme/fork": "^2.0"},
                          config={"use-github-api": False}),
    "github-type-git": case([{"type": "git", "url": "https://github.com/acme/fork"}], {"acme/fork": "^2.0"}, ["update"]),
    # The first update changes the repository; the partial one leaves the package it doesn't name.
    "partial": case([LOCAL, OTHER], {"acme/lib": "^1.0", "acme/other": "1.0.0"}, NO_INSTALL,
                    {"args": [*NO_INSTALL, "acme/other"], "before": [NEW_TAG]}, [*NO_INSTALL, "acme/lib"]),
    "require-remove": case([LOCAL, DEP, OTHER], {"acme/other": "1.0.0"}, NO_INSTALL,
                           ["require", "acme/dep:^0.2", "--no-install"], ["require", "acme/lib", "--no-install"],
                           ["remove", "acme/dep", "--no-install"]),
    "install": case([LOCAL, DEP], {"acme/dep": "dev-develop", "acme/lib": "^1.0"}, ["update"],
                    {"args": ["update"], "before": [NEW_TAG, {"in": "project/vendor/acme/lib", "steps": [write("mine.txt", "x")]}]},
                    {"args": ["install"], "before": [{"remove": "project/vendor"}]},
                    ["remove", "acme/dep"]),
    "install-branch": case([LOCAL], {"acme/lib": "dev-main"}, ["update"],
                           {"args": ["update"], "before": [NEW_TAG]}, ["require", "acme/lib:1.x-dev"]),
    "install-changed": case([LOCAL], {"acme/lib": "dev-main"}, ["update"],
                            {"args": ["update"], "before": [NEW_TAG, {"in": "project/vendor/acme/lib", "steps": [write("README.md", "x")]}]}),
    "install-unpushed": case([LOCAL], {"acme/lib": "dev-main"}, ["update"],
                             {"args": ["update"], "before": [NEW_TAG, {"in": "project/vendor/acme/lib", "steps": commit(20, write("README.md", "x"))}]}),
    "install-discard": case([LOCAL], {"acme/lib": "dev-main"}, ["update"],
                            {"args": ["update"], "before": [NEW_TAG, {"in": "project/vendor/acme/lib",
                                                                      "steps": [write("README.md", "x"), write("mine.txt", "x")]}]},
                            # An untracked file alone is no change, so it stays.
                            {"args": ["update"], "before": [{"in": "lib", "steps": commit(10, write("CHANGES", "10\n"))},
                                                            {"in": "project/vendor/acme/lib", "steps": [write("mine.txt", "x")]}]},
                            config={"discard-changes": True}),
    "offline": case([LOCAL], {"acme/lib": "^1.0"}, ["update"],
                    {"args": ["install"], "before": [{"remove": "project/vendor"}], "env": OFFLINE}),
    "offline-cached": case([{"type": "git", "url": "http://127.0.0.1:{port}/git/lib/.git"}], {"acme/lib": "^1.0"}, ["update"],
                           {"args": ["install"], "before": [{"remove": "project/vendor"}], "env": OFFLINE},
                           {"args": ["update"], "before": [NEW_TAG], "env": OFFLINE}, files=LOGIN, config=HTTP),
    "http-login": case([{"type": "git", "url": "http://127.0.0.1:{port}/git/lib/.git"}], {"acme/lib": "^1.0"}, ["update"],
                       {"args": ["update"], "before": [NEW_TAG]}, files=LOGIN, config=HTTP),
    "http-embedded": case([{"type": "git", "url": "http://alice:s3cr3t%2Fp%40ss@127.0.0.1:{port}/git/lib/.git"}],
                          {"acme/lib": "^1.0"}, ["update"], config=HTTP),
    "http-no-login": case([{"type": "git", "url": "http://127.0.0.1:{port}/git/lib/.git"}], {"acme/lib": "^1.0"}, config=HTTP),
    "http-user": case([{"type": "git", "url": "http://alice@127.0.0.1:{port}/git/lib/.git"}], {"acme/lib": "^1.0"}, files=LOGIN,
                      config=HTTP),
    "http-asked": case([vcs("http://127.0.0.1:{port}/git/pub")], {"acme/lib": "^1.0"}, files=LOGIN, config=HTTP),
    # Without the login the mirror can't be brought up to date, and is read as it is.
    "http-stale": case([SERVED], {"acme/lib": "^1.0"}, NO_INSTALL,
                       {"args": NO_INSTALL, "before": [NEW_TAG, {"in": "project/.", "steps": [{"delete": "auth.json"}]}]},
                       files=LOGIN, config=HTTP),
    "http-no-mirror": case([SERVED], {"acme/lib": "^1.0"}, ["update"],
                           {"args": ["install"], "before": [{"remove": "project/vendor"}, {"remove": "cache/vcs"}]},
                           files=LOGIN, config=HTTP),
    "http-offline": case([SERVED], {"acme/lib": "^1.0"}, {"args": NO_INSTALL, "env": OFFLINE}, files=LOGIN, config=HTTP),
    "download-only": case([SERVED], {"acme/lib": "^1.0"}, NO_INSTALL, ["install", "--download-only"], files=LOGIN, config=HTTP),
    "prefer-source": case([LOCAL], {"acme/lib": "^1.0"}, ["update", "--prefer-source"]),
    "fund": case([LOCAL], {"acme/lib": "^1.0"}, ["update"], ["fund"]),
    "install-file-url": case([vcs("file://{dir}/git/lib")], {"acme/lib": "^1.0"}, ["update"]),
    "install-moved": case([vcs("{dir}/git/lib")], {"acme/lib": "^1.0"}, ["update"],
                          {"args": ["update"], "before": [NEW_TAG, {"in": "project/.", "steps": [write("composer.json", {
                              "repositories": [LOCAL, {"packagist.org": False}], "require": {"acme/lib": "^1.0"}})]}]}),
    "install-gone-commit": case([LOCAL], {"acme/lib": "dev-main#0123456789012345678901234567890123456789"}, ["update"]),
    "install-gone-repository": case([LOCAL, DEP], {"acme/dep": "^0.2"}, ["update"],
                                    {"args": ["install"], "before": [{"remove": "project/vendor"}, {"remove": "git/dep"}]}),
    "lock-branch-reference": case([LOCAL], {"acme/lib": "dev-main"}, ["install"],
                                  files=lock("dev-main", url="../git/lib", reference="main")),
    "lock-unprefixed-branch": case([LOCAL], {"acme/lib": "3.x-dev"}, ["install"],
                                   files=lock("3.x-dev", url="../git/lib", reference="a174436f94511b5516ff7842a6c293b2eceb51cd")),
    "lock-no-url": case([LOCAL], {"acme/lib": "dev-main"}, ["install"], files=lock("dev-main", reference="main")),
    "odd": case([vcs("../git/odd")], {"acme/odd": "^1.0"}),
    "no-commits": case([vcs("../git/new")], {"acme/lib": "^1.0"}),
    "other-owner": case([LOCAL], {"acme/lib": "^1.0"}, {"args": NO_INSTALL, "env": {"GIT_TEST_ASSUME_DIFFERENT_OWNER": "1"}}),
    "only-branches-text": case([vcs("../git/lib", **{"only-branches": "main"})], {"acme/lib": "^1.0"}),
    "exclude-branches-none": case([vcs("../git/lib", **{"exclude-branches": []})], {"acme/lib": "1.x-dev"}),
    "github-invalid": case([{"type": "github", "url": "https://github.com/acme"}], {"acme/fork": "*"}),
    "github-no-fallback": case([vcs(FORK, **{"no-api": True, "allow-git-fallback": False})], {"acme/fork": "*"}),
    "github-missing": case([vcs("https://github.com/acme/missing", **{"no-api": True})], {"acme/fork": "*"}),
    "github-https-only": case([{"type": "git", "url": FORK}], {"acme/fork": "^2.0"}, ["update"],
                              config={"github-protocols": ["https"]}),
    "gitlab-invalid": case([{"type": "gitlab", "url": "https://example.com/x"}], {"acme/gl": "*"}),
    # The API shows no default branch, so git reads the repository, with the login the host has.
    "gitlab-clone-token": case([vcs("http://127.0.0.1:{port}/git/pub")], {"acme/lib": "^1.0"}, files=TOKEN, config=GITLAB_CONFIG),
    "gitlab-clone-login": case([vcs("http://127.0.0.1:{port}/git/pub")], {"acme/lib": "^1.0"}, files=LOGIN, config=GITLAB_CONFIG),
    "gitlab-guest": case([vcs("http://127.0.0.1:{port}/git/guest", **{"allow-git-fallback": False})], {"acme/lib": "^1.0"},
                         files=TOKEN, config=GITLAB_CONFIG),
    "gitlab-disabled": case([vcs("http://127.0.0.1:{port}/git/off")], {"acme/lib": "^1.0"}, files=TOKEN, config=GITLAB_CONFIG),
    "gitlab-ssh": case([vcs("http://127.0.0.1:{port}/group/sub/lib")], {"acme/gl": "^1.0"},
                       config={**GITLAB_CONFIG, "gitlab-protocol": "git"}),
    "gitlab-unknown-protocol": case([vcs("http://127.0.0.1:{port}/group/sub/lib")], {"acme/gl": "^1.0"},
                                    config={**GITLAB_CONFIG, "gitlab-protocol": "ftp"}),
    "gitlab-below-a-path": case([vcs("http://127.0.0.1:{port}/lab/group/sub/lib")], {"acme/gl": "^1.0"},
                                config={"secure-http": False, "gitlab-domains": ["127.0.0.1:{port}/lab"]}),
    "gitlab": case([vcs("http://127.0.0.1:{port}/group/sub/lib.git")], {"acme/gl": "^1.0"}, config=GITLAB_CONFIG),
    "gitlab-branch": case([{"type": "gitlab", "url": "http://127.0.0.1:{port}/group/sub/lib"}], {"acme/gl": "dev-main"},
                          config=GITLAB_CONFIG),
    "gitlab-private": case([vcs("http://127.0.0.1:{port}/group/private")], {"acme/gl": "dev-main"}, files=TOKEN,
                           config=GITLAB_CONFIG),
    "gitlab-protocol": case([vcs("http://127.0.0.1:{port}/group/private")], {"acme/gl": "dev-main"}, files=TOKEN,
                            config={**GITLAB_CONFIG, "gitlab-protocol": "http"}),
    "gitlab-refused": case([vcs("http://127.0.0.1:{port}/group/private")], {"acme/gl": "dev-main"}, config=GITLAB_CONFIG),
}

HASH = {n: f"{n:x}" * 40 for n in range(1, 10)}


def gitlab_pages():
    """The API of two GitLab projects, a public and a private one, by path and query."""
    base = "http://127.0.0.1:{port}"
    pages = {}

    def project(path, data, auth=None):
        api = "/api/v4/projects/" + path.replace("/", "%2F")
        web = f"{base}/{path}"

        def page(url, body, **extra):
            pages[api + url] = {"body": body, **({"auth": auth} if auth else {}), **extra}

        page("", {"id": 1, "web_url": web, "default_branch": "main", "ssh_url_to_repo": f"ssh://git@127.0.0.1/{path}.git",
                  "http_url_to_repo": f"{web}.git", **data})
        ref = lambda name, n, date: {"name": name, "commit": {"id": HASH[n], "committed_date": date}}
        page("/repository/tags?per_page=100", [ref("v1.1.0", 2, "2024-03-02T10:00:00.000+02:00"),
                                               ref("v1.0.0", 1, "2024-03-01T10:00:00.000Z")])
        page("/repository/branches?per_page=100", [ref("main", 3, "2024-03-03T10:00:00.000-05:00"),
                                                   ref("empty", 4, "2024-03-03T10:00:00.000-05:00")])
        for n, extra in [(1, {}), (2, {"support": {"issues": "https://example.com/issues"}}), (3, {})]:
            page(f"/repository/files/composer%2Ejson/raw?ref={HASH[n]}", {"name": "acme/gl", **extra})

    project("group/sub/lib", {"visibility": "public", "issues_enabled": True})
    pages.update({"/lab" + path: page for path, page in pages.items()})
    project("group/private", {"visibility": "private", "archived": True}, "PRIVATE-TOKEN: gl-s3cr3t")
    api = "/api/v4/projects/git%2F"
    pages[api + "pub"] = {"body": {"id": 2}}
    pages[api + "guest"] = {"body": {"id": 3, "visibility": "public", "permissions": {"project_access": {"access_level": 10}}}}
    pages[api + "off"] = {"body": {"id": 4, "repository_access_level": "disabled"}}
    return pages


def b64(text):
    # GitHub breaks its base64 into lines.
    return base64.encodebytes(text.encode()).decode()


def github_pages():
    """GitHub's API for a few repositories, by host and path."""
    pages = {}

    def repository(owner, name, versions, host="api.github.com", prefix="", auth=None, refused=404, funding=None, **data):
        at = f"{host}{prefix}/repos/{owner}/{name}"

        def page(url, body, **extra):
            pages[at + url] = {"body": body, **({"auth": auth, "refused": refused} if auth else {}), **extra}

        page("", {"name": name, "owner": {"login": owner}, "private": False, "default_branch": "main", "has_issues": True,
                  "archived": False, **data})
        tags = [(n, i) for kind, n, i, _ in versions if kind == "tag"]
        heads = [(n, i) for kind, n, i, _ in versions if kind == "branch"]
        tag = lambda t: {"name": t[0], "commit": {"sha": HASH[t[1]]}}
        # The first tag alone on the first page.
        more = f"<https://{at}/tags?per_page=100&page=2>; rel=\"next\", <https://{at}/tags?per_page=100&page=2>; rel=\"last\""
        page("/tags?per_page=100", [tag(t) for t in tags[:1]], headers={"Link": more})
        page("/tags?per_page=100&page=2", [tag(t) for t in tags[1:]])
        page("/git/refs/heads?per_page=100", [{"ref": f"refs/heads/{n}", "object": {"sha": HASH[i]}} for n, i in heads])
        for kind, ref, n, composer in versions:
            for key in [HASH[n]] + ([urllib.parse.quote_plus(ref)] if kind == "branch" else []):
                if composer is None:
                    continue
                text = composer if isinstance(composer, str) else json.dumps(composer)
                body = {"encoding": "base64", "content": b64(text)} if text != "submodule" else {"type": "submodule"}
                if composer and "large" in composer:
                    pages[f"{at}/git/blobs/{HASH[n]}"] = {"body": body}
                    body = {"encoding": "none", "content": "", "git_url": f"https://{at}/git/blobs/{HASH[n]}"}
                page(f"/contents/composer.json?ref={key}", body)
                page(f"/commits/{key}", {"commit": {"committer": {"date": f"2024-04-{n:02}T10:00:00Z"}}})
        if funding:
            page("/contents/.github/FUNDING.yml", {"encoding": "base64", "content": b64(funding)})

    gh = {"name": "acme/gh"}
    repository("Acme", "Gh", [
        ("tag", "v1.1.0", 2, {**gh, "support": {"issues": "https://example.com/i"}, "time": "2021-01-01"}),
        ("tag", "v1.0.0", 1, gh), ("tag", "v1.2.0", 4, None), ("tag", "v0.9.0", 7, {**gh, "support": "x", "large": 1}),
        ("branch", "main", 3, {**gh, "extra": {"branch-alias": {"dev-main": "2.0.x-dev"}}}), ("branch", "gh-pages", 5, gh),
        ("branch", "feature/é", 6, gh), ("branch", "same", 1, gh)],
        funding="# who\ngithub: [taylor, \"nuno\"]\npatreon: acme # x\nko_fi: # Replace\ncustom: [\"acme.dev\", 'https://a.test/x']\nopen_collective:\n  - pun\n")
    # Another spelling of the same repository, which GitHub answers with a redirect.
    pages["api.github.com/repos/acme/renamed"] = {"status": 301, "headers": {"Location": "https://api.github.com/repositories/7"}, "body": {}}
    pages["api.github.com/repositories/7"] = pages["api.github.com/repos/Acme/Gh"]
    repository("acme", "private", [("tag", "v1.0.0", 1, {"name": "acme/private"}), ("branch", "main", 3, {"name": "acme/private"})],
               auth="Authorization: token gh-s3cr3t", private=True, has_issues=False, archived=True)
    repository("acme", "ghe", [("tag", "v1.0.0", 1, {"name": "acme/ghe"}), ("branch", "main", 3, {"name": "acme/ghe"})],
               host="ghe.example.com", prefix="/api/v3")
    pages["api.github.com/repos/acme/.github/contents/FUNDING.yml"] = {"body": {"encoding": "base64", "content": b64(
        "custom:\n  - not a url\n  - https://b.test\ntidelift: npm/x\ncommunity_bridge: p\nissuehunt: a/b\nliberapay: l\npolar: p\n"
        "buy_me_a_coffee: c\nthanks_dev: u/gh/x\notechie: o\nunknown: z\n")}}
    repository("acme", "odd", [
        ("tag", "v1.0.0", 1, {"name": "acme/odd", "support": None}), ("tag", "v1.1.0", 2, "{}"), ("tag", "v1.2.0", 4, "submodule"),
        ("branch", "é/main", 3, '{"name": "acme/odd", "description": "~~~???>>>ÿÿ", "support": {"source": "https://a.test"}}')],
        default_branch="é/main", funding="github: taylor\ncustom: # some\n- https://no-list.test\ncustom: [\n- https://a.test\nnot a url,\n- http:///bad\nhttps://b.test,\n]\n"
        "open_collective: [\noc,\n]\nko_fi: kofi\nstray\n")
    repository("acme", "unfunded", [("branch", "main", 1, {"name": "acme/unfunded"})], funding="custom: nope\n")
    repository("acme", "vault", [("tag", "v1.0.0", 1, {"name": "acme/vault"}), ("branch", "main", 3, {"name": "acme/vault"})],
               host="ghe.example.com", prefix="/api/v3", private=True)
    repository("acme", "forbidden", [("branch", "main", 3, {"name": "acme/forbidden"})],
               auth="Authorization: token gh-s3cr3t", refused=403, private=True)
    repository("acme", "unlisted", [("branch", "main", 3, {"name": "acme/unlisted"})], host="ghe.example.com", prefix="/api/v3",
               auth="Authorization: Basic " + base64.b64encode(b"gh-s3cr3t:x-oauth-basic").decode())
    pages["api.github.com/repos/acme/unauthorized"] = {"status": 401, "body": {"message": "Bad credentials"}}
    for name, auth in [("oauth", "Authorization: Bearer gl-s3cr3t"), ("forbidden", "Authorization: Bearer gl-s3cr3t"),
                       ("deploy", "Authorization: Basic " + base64.b64encode(b"me:gl-s3cr3t").decode())]:
        api = f"gitlab.test/api/v4/projects/acme%2F{name}"
        ref = {"name": "main", "commit": {"id": HASH[1], "committed_date": "2024-03-01T10:00:00.000Z"}}
        for path, body in [("", {"id": 1, "web_url": f"https://gitlab.test/acme/{name}", "default_branch": "main",
                                 "visibility": "private", "ssh_url_to_repo": f"git@gitlab.test:acme/{name}.git"}),
                           ("/repository/tags?per_page=100", []), ("/repository/branches?per_page=100", [ref]),
                           (f"/repository/files/composer%2Ejson/raw?ref={HASH[1]}", {"name": f"acme/{name}"})]:
            pages[api + path] = {"body": body, "auth": auth, "refused": 403 if name == "forbidden" else 404}
    limited = {"X-RateLimit-Remaining": "0", "X-RateLimit-Limit": "60", "X-RateLimit-Reset": "1700000000"}
    repository("acme", "limited", [("tag", "v1.0.0", 1, {"name": "acme/limited"}), ("branch", "main", 3, {"name": "acme/limited"})])
    pages[f"api.github.com/repos/acme/limited/contents/composer.json?ref={HASH[1]}"] = {
        "status": 403, "headers": limited, "body": {"message": "API rate limit exceeded"}}
    pages["api.github.com/repos/acme/fork"] = pages["api.github.com/repos/acme/exhausted"] = {"status": 403, "headers": limited, "body": {"message": "API rate limit exceeded"}}
    return pages


def github_case(url, require, auth=None, **extra):
    repositories = [{"type": "vcs", "url": u} for u in ([url] if isinstance(url, str) else url)]
    return {"composer.json": {"repositories": [*repositories, {"packagist.org": False}], "require": require, **extra},
            "auth": auth or {}}


GITLAB_TEST = {"gitlab-domains": ["gitlab.test"]}
GH_TOKEN = {"github-oauth": {"github.com": "gh-s3cr3t"}}
GITHUB_CASES = {
    "tag": github_case("https://github.com/acme/gh", {"acme/gh": "^1.0"}),
    "lowest-tag": github_case("https://github.com/Acme/Gh.git", {"acme/gh": "1.0.0"}),
    "large-file": github_case("git@github.com:Acme/Gh.git", {"acme/gh": "0.9.0"}),
    "branch": github_case("https://www.github.com/Acme/Gh/", {"acme/gh": "dev-main"}),
    "utf8-branch": github_case("https://github.com/Acme/Gh", {"acme/gh": "dev-feature/é"}),
    "gh-pages": github_case("https://github.com/Acme/Gh", {"acme/gh": "dev-gh-pages"}),
    "no-file": github_case("https://github.com/Acme/Gh", {"acme/gh": "1.2.0"}),
    "redirect": github_case("https://github.com/acme/renamed", {"acme/gh": "^1.0"}, GH_TOKEN),
    "private": github_case("https://github.com/acme/private", {"acme/private": "^1.0"}, GH_TOKEN),
    "private-refused": github_case("https://github.com/acme/private", {"acme/private": "^1.0"}),
    "enterprise": github_case("https://ghe.example.com/acme/ghe", {"acme/ghe": "dev-main"}, GH_TOKEN,
                              config={"github-domains": ["ghe.example.com"]}),
    "rate-limited-tag": github_case("https://github.com/acme/limited", {"acme/limited": "*"}),
    "rate-limited": github_case("https://github.com/acme/exhausted", {"acme/exhausted": "*"}),
    "missing": github_case("https://github.com/acme/missing", {"acme/missing": "*"}),
    "odd": github_case("https://github.com/acme/odd", {"acme/odd": "*"}),
    "odd-branch": github_case("https://github.com/acme/odd", {"acme/odd": "dev-é/main"}),
    "unfunded": github_case("https://github.com/acme/unfunded", {"acme/unfunded": "dev-main"}),
    "enterprise-port": github_case("https://ghe.example.com:8443/acme/vault", {"acme/vault": "*"},
                                   config={"github-domains": ["ghe.example.com:8443"]}),
    "unauthorized": github_case("https://github.com/acme/unauthorized", {"acme/fork": "*"}, GH_TOKEN),
    "no-fallback": {"composer.json": {"repositories": [
        {"type": "vcs", "url": "https://github.com/acme/fork", "allow-git-fallback": False}, {"packagist.org": False}],
        "require": {"acme/fork": "*"}}, "auth": {}},
    # Tokens from git's config, asked for once the host has refused.
    "git-config": {**github_case("https://github.com/acme/private", {"acme/private": "^1.0"}),
                   "git-config": {"github.accesstoken": "gh-s3cr3t"}},
    "gitlab-git-config": {**github_case("https://gitlab.test/acme/oauth", {"acme/oauth": "dev-main"}, config=GITLAB_TEST),
                          "git-config": {"gitlab.accesstoken": "gl-s3cr3t"}},
    "gitlab-deploy-token": {**github_case("https://gitlab.test/acme/deploy", {"acme/deploy": "dev-main"}, config=GITLAB_TEST),
                            "git-config": {"gitlab.deploytoken.user": "me", "gitlab.deploytoken.token": "gl-s3cr3t"}},
    "git-config-forbidden": {**github_case("https://github.com/acme/forbidden", {"acme/forbidden": "dev-main"}),
                             "git-config": {"github.accesstoken": "gh-s3cr3t"}},
    # Git's token is GitHub's: a host that isn't among `github-domains` doesn't get it.
    "git-config-unlisted": {"composer.json": {"repositories": [
        {"type": "github", "url": "https://ghe.example.com/acme/unlisted"}, {"packagist.org": False}],
        "require": {"acme/unlisted": "dev-main"}}, "auth": {}, "git-config": {"github.accesstoken": "gh-s3cr3t"}},
    # A GitLab token that is refused stays, whatever git's config has.
    "gitlab-forbidden": {**github_case("https://gitlab.test/acme/forbidden", {"acme/fork": "*@dev"},
                                       {"gitlab-token": {"gitlab.test": "old-s3cr3t"}}, config=GITLAB_TEST),
                         "git-config": {"gitlab.accesstoken": "gl-s3cr3t"},
                         "git": {"forbidden.git": REPOSITORIES["fork.git"]}},
    "gitlab-clone": {**github_case("https://gitlab.test/acme/fork", {"acme/fork": "*@dev"}, config=GITLAB_TEST),
                     "git": {"fork.git": REPOSITORIES["fork.git"]}},
    # The API refuses, and a clone over ssh works: `git` holds the repositories an `insteadOf` leads git@github.com to.
    "rate-limited-clone": {**github_case("https://github.com/acme/fork", {"acme/fork": "*@dev"}),
                           "git": {"fork.git": REPOSITORIES["fork.git"]}},
}
# The first spelling answers only as GitHub does, whatever the case of the name.
ALIASES = {"api.github.com/repos/acme/gh": "api.github.com/repos/Acme/Gh"}


def run(steps, cwd, env):
    for step in steps:
        path = os.path.join(cwd, step.get("write") or step.get("delete") or "")
        if "write" in step:
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write(step["content"])
        elif "delete" in step:
            os.remove(path)
        else:
            date = step.get("date", "2024-02-01T00:00:00+0000")
            subprocess.run(["git", *step["git"]], cwd=cwd, check=True, capture_output=True,
                           env={**env, "GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date})


def composer(project, env, args):
    out = subprocess.run(["php", COMPOSER, "--no-interaction", "--no-ansi", "--no-plugins", "-d", project, *args], env=env,
                         capture_output=True, text=True)
    # Without the command's usage, which follows an error.
    return out.returncode, re.sub(r"\n\S+ \[--.*", "", out.stdout + out.stderr, flags=re.S)


def answer(pages, key, headers):
    """The page at `key`: its status, headers and body, or the refusal that a request without its credential gets."""
    page = pages.get(key)
    if page and "auth" in page:
        name, value = page["auth"].split(": ", 1)
        if headers.get(name) != value:
            return page.get("refused", 404), {}, "{}"
    if not page:
        return 404, {}, "{}"
    body = page["body"]
    return page.get("status", 200), page.get("headers", {}), body if isinstance(body, str) else json.dumps(body)


class Handler(http.server.SimpleHTTPRequestHandler):
    """The GitLab project's API, and the git repositories to the login the cases have."""

    protocol_version = "HTTP/1.1"

    def do_GET(self):
        if self.path.startswith("/git/"):
            logins = [b"alice:s3cr3t/p@ss", b"private-token:gl-s3cr3t"]
            root = os.path.join(self.server.dir, "git", "")
            path = os.path.realpath(os.path.join(self.server.dir, self.path[1:].split("?")[0]))
            if self.headers.get("Authorization") not in ["Basic " + base64.b64encode(l).decode() for l in logins]:
                return self.reply(401, {"WWW-Authenticate": 'Basic realm="git"'}, b"")
            if not path.startswith(root) or not os.path.isfile(path):
                return self.reply(404, {}, b"")
            with open(path, "rb") as f:
                return self.reply(200, {}, f.read())
        status, headers, body = answer(self.server.pages, self.path, self.headers)
        self.reply(status, headers, body.replace("{port}", str(self.server.server_address[1])).encode())

    def reply(self, status, headers, body):
        self.send_response(status)
        for k, v in {"Content-Length": str(len(body)), "Connection": "close", **headers}.items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True

    def log_message(self, *args):
        pass


class Proxy(socketserver.BaseRequestHandler):
    """An https proxy that answers for GitHub itself, with a certificate the recorded Composer trusts."""

    def handle(self):
        file = self.request.makefile("rb")
        host = file.readline().split()[1].decode().split(":")[0]
        while file.readline().strip():
            pass
        self.request.sendall(b"HTTP/1.1 200 OK\r\n\r\n")
        try:
            tls = self.server.context.wrap_socket(self.request, server_side=True)
        except (ssl.SSLError, OSError):
            return
        file = tls.makefile("rb")
        while line := file.readline().split():
            headers = {}
            while header := file.readline().decode().strip():
                name, value = header.split(": ", 1)
                headers[name.title()] = value
            path = host + line[1].decode()
            for alias, to in ALIASES.items():
                if path.startswith(alias):
                    path = to + path[len(alias):]
            status, extra, body = answer(self.server.pages, path, headers)
            extra = "".join(f"{k}: {v}\r\n" for k, v in extra.items())
            data = body.encode()
            tls.sendall(f"HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {len(data)}\r\n{extra}\r\n".encode() + data)


def serve(handler, **attributes):
    class Server(socketserver.ThreadingMixIn, socketserver.TCPServer):
        allow_reuse_address = daemon_threads = True

    server = Server(("127.0.0.1", 0), handler)
    for k, v in attributes.items():
        setattr(server, k, v)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def certificate(d):
    """A certificate authority, and a certificate of its for the hosts the proxy answers for."""
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=d, check=True, capture_output=True)

    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-subj", "/CN=test")
    openssl("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "host.key", "-out", "host.csr", "-subj", "/CN=api.github.com")
    with open(os.path.join(d, "san"), "w") as f:
        f.write("subjectAltName=DNS:api.github.com,DNS:github.com,DNS:ghe.example.com,DNS:gitlab.test\n")
    openssl("x509", "-req", "-in", "host.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "host.pem",
            "-days", "2", "-extfile", "san")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(os.path.join(d, "host.pem"), os.path.join(d, "host.key"))
    return context


def environment(d):
    env = {**os.environ, **GIT_ENV, "COMPOSER_HOME": os.path.join(d, "home"), "COMPOSER_CACHE_DIR": os.path.join(d, "cache"),
           "COMPOSER_ALLOW_SUPERUSER": "1", "GIT_CONFIG_COUNT": "1",
           "GIT_CONFIG_KEY_0": f"url.{d}/git/.insteadOf", "GIT_CONFIG_VALUE_0": "https://github.com/acme/"}
    for key in ["COMPOSER_AUTH", "GITHUB_TOKEN", "GH_TOKEN"]:
        env.pop(key, None)
    os.makedirs(env["COMPOSER_HOME"], exist_ok=True)
    return env


def fill(value, d, port):
    # Compact, as the tests write it.
    text = value if isinstance(value, str) else json.dumps(value, separators=(",", ":"))
    return text.replace("{dir}", d).replace("{port}", str(port))


def tree(project, env):
    """vendor/: installed.json, the files of each package, and each checkout's branch, commit and remotes; none while
    no install has finished."""
    vendor = os.path.join(project, "vendor")
    if not os.path.exists(os.path.join(vendor, "composer/installed.json")):
        return None
    out = {"files": [], "checkouts": {}}
    # The remotes as they are written, without the `insteadOf` of `environment`.
    env = {**env, "GIT_CONFIG_COUNT": "0"}
    for at, dirs, files in os.walk(vendor):
        rel = os.path.relpath(at, vendor)
        if ".git" in dirs:
            dirs.remove(".git")
            read = lambda *a: subprocess.run(["git", *a], cwd=at, env=env, capture_output=True, text=True).stdout.strip()
            out["checkouts"][rel] = [read("rev-parse", "--abbrev-ref", "HEAD"), read("rev-parse", "HEAD"), read("remote", "-v"),
                                     read("status", "--porcelain")]
        out["files"] += [os.path.normpath(os.path.join(rel, f)) for f in files]
    out["files"].sort()
    with open(os.path.join(vendor, "composer/installed.json")) as f:
        out["installed"] = f.read()
    return out


def serve_info(d):
    """The files git's plain http transport reads, which a changed repository needs again."""
    subprocess.run(["git", "update-server-info"], cwd=os.path.join(d, "git/lib"), check=True)


def record_cli():
    pages = gitlab_pages()
    cases = {}
    for name, spec in CASES.items():
        with tempfile.TemporaryDirectory() as d:
            d = os.path.realpath(d)
            env = environment(d)
            for repo, steps in REPOSITORIES.items():
                os.makedirs(os.path.join(d, "git", repo))
                run(steps, os.path.join(d, "git", repo), env)
            serve_info(d)
            server = serve(Handler, pages=pages, dir=d)
            port = server.server_address[1]
            project = os.path.join(d, "project")
            os.makedirs(project)
            for file, content in {"composer.json": spec["composer.json"], **spec["files"]}.items():
                with open(os.path.join(project, file), "w") as f:
                    f.write(fill(content, d, port))
            commands = []
            for command in spec["commands"]:
                for change in command.get("before", []):
                    if "remove" in change:
                        shutil.rmtree(os.path.join(d, change["remove"]))
                    else:
                        at = change["in"] if "/" in change["in"] else "git/" + change["in"]
                        run(change["steps"], os.path.join(d, at), env)
                serve_info(d)
                code, output = composer(project, {**env, **command.get("env", {})}, command["args"])
                lock = os.path.join(project, "composer.lock")
                text = open(lock).read() if os.path.exists(lock) else None
                result = json.dumps([text, open(os.path.join(project, "composer.json")).read(), tree(project, env)])
                result = json.loads(result.replace(d, "{dir}").replace(f"127.0.0.1:{port}", "127.0.0.1:{port}"))
                commands.append({**command, "exit": code, "lock": result[0], "composer.json": result[1], "vendor": result[2]})
                assert not os.path.exists(os.path.join(d, "pwned"))
                print(f"{name}: {' '.join(command['args'])}: {code}" + ("" if code == 0 else "\n    " + output.strip().replace("\n", "\n    ")[-400:]))
            cases[name] = {**spec, "commands": commands}
            server.shutdown()
    save(CLI_OUT, {"repositories": REPOSITORIES, "pages": pages, "cases": cases})


def record_github():
    pages = github_pages()
    cases = {}
    with tempfile.TemporaryDirectory() as keys:
        context = certificate(keys)
        for name, spec in GITHUB_CASES.items():
            with tempfile.TemporaryDirectory() as d:
                d = os.path.realpath(d)
                env = environment(d)
                own = f"url.{d}/git/.insteadOf"
                config = [(own, "git@github.com:acme/"), (own, "git@gitlab.test:acme/"), *spec.get("git-config", {}).items()]
                env["GIT_CONFIG_COUNT"] = str(len(config))
                for i, (key, value) in enumerate(config):
                    env[f"GIT_CONFIG_KEY_{i}"], env[f"GIT_CONFIG_VALUE_{i}"] = key, value
                for repo, steps in spec.get("git", {}).items():
                    os.makedirs(os.path.join(d, "git", repo))
                    run(steps, os.path.join(d, "git", repo), env)
                proxy = serve(Proxy, pages=pages, context=context)
                env["https_proxy"] = f"http://127.0.0.1:{proxy.server_address[1]}"
                with open(os.path.join(d, "home/config.json"), "w") as f:
                    json.dump({"config": {"cafile": os.path.join(keys, "ca.pem")}}, f)
                project = os.path.join(d, "project")
                os.makedirs(project)
                for file, content in {"composer.json": spec["composer.json"], "auth.json": spec["auth"]}.items():
                    with open(os.path.join(project, file), "w") as f:
                        json.dump(content, f)
                code, output = composer(project, env, NO_INSTALL)
                lock = os.path.join(project, "composer.lock")
                cases[name] = {**spec, "exit": code, "lock": open(lock).read() if os.path.exists(lock) else None}
                print(f"github {name}: {code}" + ("" if code == 0 else "\n    " + output.strip().replace("\n", "\n    ")[-400:]))
                proxy.shutdown()
    save(GITHUB_OUT, {"pages": pages, "aliases": ALIASES, "cases": cases})


def save(path, data):
    text = json.dumps(data, indent=1, ensure_ascii=False)
    assert not re.search(r"/tmp/", text), re.search(r".*/tmp/.*", text)
    with open(path, "w") as f:
        f.write(text + "\n")


if __name__ == "__main__":
    record_cli()
    record_github()

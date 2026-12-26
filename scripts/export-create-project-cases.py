#!/usr/bin/env python3
"""Write crates/pun-cli/tests/fixtures/create_project.json, the manifest of crates/pun-cli/tests/create_project.rs:
what `composer create-project` 2.11.2 (.oracle/composer, the Composer the plugin host pins) makes of small packages.

Each case is a set of packages under `src/` (one directory each, found through a `path` repository with
`symlink: false`, so Composer copies them), other files of the working directory (`files`, and `dirs` for empty
directories), the words after `composer`, and the directory to run in (`cwd`). Composer runs in a fresh temporary
directory with a fresh HOME and a COMPOSER_HOME whose config.json turns packagist.org off, so nothing goes over the
network, and without a terminal on stdin (so without interaction).

Most cases run in `run/` and create `../app` from the repository `../src/*`: the same relative path reaches `src/`
from `run/`, where Composer looks the package up, and from `app/`, where it installs the dependencies once
`--add-repository` has written the repository into app/composer.json. A relative path keeps composer.json, and so the
lock's content-hash and the autoloader's suffix, the same in every directory the cases run in.

A case records `exit` and `after`: every file of the working directory afterwards but `src/` (which nothing may
change), with its text, or `sha256:<digest>` for Composer's own files in vendor/composer (ClassLoader.php,
InstalledVersions.php, LICENSE: the same bytes in every project, which the dump-autoload tests check), and
`executable`, the files of `after` with an executable bit. The human output is Pun's own (context/plan/packages.md §3),
so stdout and stderr aren't recorded; a script's run shows in the file it writes. When Composer stops with an
exception (exit 1), `message` holds the lines of its exception block, which Pun prints as its own run error (exit 2).

usage: scripts/export-create-project-cases.py   (needs php 8.5 and .oracle/composer from scripts/oracle.sh)
"""
import hashlib, json, os, re, shutil, subprocess, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PHAR = os.path.join(ROOT, '.oracle/composer/composer.phar')
OUT = os.path.join(ROOT, 'crates/pun-cli/tests/fixtures/create_project.json')

# Composer's own files of vendor/composer, the same in every project: recorded by digest.
DIGESTED = {'vendor/composer/ClassLoader.php', 'vendor/composer/InstalledVersions.php', 'vendor/composer/LICENSE'}
HOME_CONFIG = {'config.json': '{\n    "repositories": [{"packagist.org": false}]\n}\n'}


def j(value):
    return json.dumps(value, indent=4) + '\n'


def package(name, version, directory=None, files=None, **fields):
    """A package in src/<directory> (by default its name's last part and version): its composer.json and `files`."""
    directory = directory or f'{name.split("/")[1]}-{version}'
    out = {f'src/{directory}/composer.json': j({'name': name, 'version': version, **fields})}
    for path, content in (files or {}).items():
        out[f'src/{directory}/{path}'] = content
    return out


def write_file(script_name, text):
    """A script command that writes `text` to `script_name` in the directory it runs in."""
    return f'php -r "file_put_contents(\'{script_name}\', \'{text}\');"'


# The library the skeletons require, in two versions, and a dev tool.
LIB_11 = package('acme/lib', '1.1.0', autoload={'psr-4': {'Acme\\Lib\\': 'src/'}},
                 files={'src/A.php': '<?php\n\nnamespace Acme\\Lib;\n\nclass A\n{\n}\n'})
LIB_12 = package('acme/lib', '1.2.0', autoload={'psr-4': {'Acme\\Lib\\': 'src/'}},
                 files={'src/A.php': '<?php\n\nnamespace Acme\\Lib;\n\nclass A\n{\n    public const VERSION = 2;\n}\n'})
DEV_TOOL = package('acme/dev-tool', '1.0.0', files={'README.md': 'dev tool\n'})
SCRIPTS = {
    'post-root-package-install': write_file('root-installed.txt', 'yes'),
    'post-create-project-cmd': write_file('created.txt', 'yes'),
}
# The project skeleton in four versions: two of 1.x, a 2.0.0 and a beta of 3.0.0, each saying which it is.
SKELETONS = {
    **package('acme/skeleton', '1.0.0', type='project', require={'acme/lib': '^1.0'}, scripts=SCRIPTS,
              files={'VERSION': '1.0.0\n'}),
    **package('acme/skeleton', '1.1.0', type='project', require={'acme/lib': '^1.0'}, scripts=SCRIPTS,
              files={'VERSION': '1.1.0\n', 'bin/tool': '#!/bin/sh\necho tool\n'}),
    **package('acme/skeleton', '2.0.0', type='project', require={'acme/lib': '^1.0'},
              **{'require-dev': {'acme/dev-tool': '^1.0'}}, scripts=SCRIPTS,
              autoload={'psr-4': {'App\\': 'app/'}},
              files={'VERSION': '2.0.0\n', 'app/Kernel.php': '<?php\n\nnamespace App;\n\nclass Kernel\n{\n}\n'}),
    **package('acme/skeleton', '3.0.0-beta1', type='project', require={'acme/lib': '^1.0'}, scripts=SCRIPTS,
              files={'VERSION': '3.0.0-beta1\n'}),
}
ALL = {**LIB_11, **LIB_12, **DEV_TOOL, **SKELETONS}
EXECUTABLE = ['src/skeleton-1.1.0/bin/tool']

REPO = '--repository={"type":"path","url":"../src/*","options":{"symlink":false}}'


def create(name, *words, add=True):
    """`create-project name ../app words...` from the src/ repository, which `add` writes into app/composer.json."""
    return ['create-project', name, '../app', *words, REPO, *(['--add-repository'] if add else [])]


def case(name, args, packages=None, files=None, dirs=(), cwd='run', executable=(), home=None, env=None):
    """A case; `home` is the config.json of COMPOSER_HOME, when it isn't HOME_CONFIG's; `env`, the variables it sets."""
    out = {'name': name, 'packages': ALL if packages is None else packages, 'files': files or {}, 'dirs': list(dirs),
           'executable': [*EXECUTABLE, *executable], 'args': args, 'cwd': cwd}
    if home is not None:
        out['home'] = home
    if env is not None:
        out['env'] = env
    return out


STANDALONE = package('acme/standalone', '1.0.0', 'standalone', type='project', scripts=SCRIPTS,
                     files={'README.md': 'standalone\n'})
NEEDS_EXT = package('acme/needs-ext', '1.0.0', type='project', require={'ext-pun-missing': '*', 'acme/lib': '^1.0'})
NIGHTLY = package('acme/nightly', '1.0.0-alpha1', type='project')
FAILING = package('acme/failing', '1.0.0', type='project', require={'acme/lib': '^1.0'},
                  scripts={'post-create-project-cmd': ['@php -r "echo 1;"', 'exit 3']})
# A skeleton that ships its own repository and a composer.lock pinning acme/lib to 1.1.0 (`main` adds the lock
# `locked_lock()` makes); `--add-repository` makes Composer drop the lock and update instead.
LOCKED_JSON = {'name': 'acme/locked', 'version': '1.0.0', 'type': 'project', 'require': {'acme/lib': '^1.0'},
               'repositories': [{'type': 'path', 'url': '../src/*', 'options': {'symlink': False}}]}
LOCKED = {'src/locked-1.0.0/composer.json': j(LOCKED_JSON)}

# A skeleton whose links say `self.version`, which Composer sets to the version it
# installed once the install is done.
# The same without a version of its own: the path repository's `versions` option gives it 1.2.0, so the new
# project's version (and its self.version constraints) come from COMPOSER_ROOT_VERSION instead.
SELF_VERSION_BARE = {'src/self-version-bare/composer.json': j({
    'name': 'acme/self-version-bare', 'type': 'project', 'require': {'acme/lib': '^1.0'},
    'replace': {'acme/part': 'self.version'}, 'conflict': {'acme/other': 'self.version'}})}
BARE_REPO = ('--repository={"type":"path","url":"../src/*","options":{"symlink":false,'
             '"versions":{"acme/self-version-bare":"1.2.0"}}}')

SELF_VERSION = package('acme/self-version', '1.0.0', type='project', require={'acme/lib': '^1.0'},
                       replace={'acme/part': 'self.version'}, conflict={'acme/other': 'self.version'},
                       **{'require-dev': {'acme/dev-tool': 'self.version'}})

# A package released in 2000 and one "released" in 2999, which a cooldown policy always withholds.
COOL = {**package('acme/cool', '1.0.0', type='project', time='2000-01-01T00:00:00+00:00'),
        **package('acme/cool', '2.0.0', type='project', time='2999-01-01T00:00:00+00:00')}
COOLDOWN_HOME = j({'config': {'policy': {'cooldown': {'period': '7 days'}}}, 'repositories': [{'packagist.org': False}]})
# A repository in a .json file, as FilesystemRepository reads it (a list of packages), at a path that reaches src/
# from run/ and from app/ alike.
REPO_JSON = {'src/repo.json': j([{'name': 'acme/skeleton', 'version': '2.0.0', 'type': 'project',
                                  'require': {'acme/lib': '^1.0'},
                                  'dist': {'type': 'path', 'url': '../src/skeleton-2.0.0'},
                                  'transport-options': {'symlink': False}}])}
# A project in run/ itself, for create-project without a package; its version is Composer's default.
HERE = {'run/composer.json': j({'name': 'acme/here', 'require': {'acme/lib': '^1.0'},
                                'replace': {'acme/part': 'self.version'},
                                'repositories': [{'type': 'path', 'url': '../src/*', 'options': {'symlink': False}}]})}

CASES = [
    # The highest stable version, its dependencies from the repository --add-repository writes, both events.
    case('default', create('acme/skeleton')),
    # Choosing the version: a constraint as the third word or after the name, and the stability.
    case('version-argument', create('acme/skeleton', '^1.0')),
    case('version-after-colon', create('acme/skeleton:1.0.0')),
    case('version-after-equals', create('acme/skeleton=1.0.0')),
    case('version-exact', create('acme/skeleton', '1.1.0')),
    # A version PHP reads as false: "0" is no version (the newest stable), and the one after the name wins over it.
    case('version-zero', create('acme/skeleton', '0')),
    case('version-zero-after-colon', create('acme/skeleton:1.0.0', '0')),
    case('stability-option', create('acme/skeleton', '--stability=beta')),
    case('stability-short-option', create('acme/skeleton', '-s', 'beta')),
    case('stability-in-constraint', create('acme/skeleton:^3.0@beta')),
    case('stability-invalid', create('acme/skeleton', '--stability=foo')),
    case('version-invalid', create('acme/skeleton', 'not-a-version')),
    case('version-not-found', create('acme/skeleton', '^9.0')),
    case('package-not-found', create('acme/nope')),
    case('package-uppercase', create('Acme/Skeleton')),
    case('only-unstable', create('acme/nightly'), {**ALL, **NIGHTLY}),
    case('only-unstable-with-stability', create('acme/nightly', '--stability=alpha'), {**ALL, **NIGHTLY}),
    # Without --add-repository, app/composer.json names no repository, so its dependencies aren't found (exit 2).
    case('dependencies-without-repository', create('acme/skeleton', add=False)),
    # What runs after the files are in place.
    case('no-install', create('acme/skeleton', '--no-install')),
    case('no-scripts', create('acme/skeleton', '--no-scripts')),
    case('no-dev', create('acme/skeleton', '--no-dev')),
    # Checked only as the install is set up: after the package is in place, and not at all with --no-install.
    case('audit-format-invalid', create('acme/skeleton', '--audit-format=foo')),
    case('audit-format-invalid-no-install', create('acme/skeleton', '--audit-format=foo', '--no-install')),
    # A bad COMPOSER_AUDIT_ABANDONED stops Composer before it looks the package up.
    case('audit-abandoned-invalid', create('acme/skeleton'), env={'COMPOSER_AUDIT_ABANDONED': 'bad'}),
    # The deprecated --dev (dev packages are installed anyway) and --no-custom-installers (--no-plugins), with
    # Composer's warnings.
    case('deprecated-options', create('acme/skeleton', '--dev', '--no-custom-installers')),
    case('no-plugins-progress-audit', create('acme/skeleton', '--no-plugins', '--no-progress', '--no-audit',
                                             '--prefer-dist')),
    case('failing-script', create('acme/failing'), {**ALL, **FAILING}),
    # Platform requirements of the package itself.
    case('platform-missing', create('acme/needs-ext'), {**ALL, **NEEDS_EXT}),
    case('platform-ignored', create('acme/needs-ext', '--ignore-platform-reqs'), {**ALL, **NEEDS_EXT}),
    case('platform-one-ignored', create('acme/needs-ext', '--ignore-platform-req=ext-pun-missing'),
         {**ALL, **NEEDS_EXT}),
    # A skeleton with its own lock: installed from it, unless --add-repository drops it.
    case('lock-installed', create('acme/locked', add=False), {**ALL, **LOCKED}),
    case('lock-dropped', create('acme/locked'), {**ALL, **LOCKED}),
    # --require adds to the new composer.json's require (`*` without a constraint) and, like --add-repository,
    # drops the lock.
    case('require', create('acme/skeleton', '--require=acme/dev-tool:^1.0', '--require=acme/lib')),
    case('require-drops-lock', create('acme/locked', '--require=acme/dev-tool', add=False), {**ALL, **LOCKED}),
    # self.version constraints set to the version installed, after the install or without one.
    case('self-version', create('acme/self-version'), {**ALL, **SELF_VERSION}),
    case('self-version-no-install', create('acme/self-version', '--no-install'), {**ALL, **SELF_VERSION}),
    case('self-version-from-the-installed-version', ['create-project', 'acme/self-version-bare', '../app', BARE_REPO,
                                                      '--add-repository'], {**ALL, **SELF_VERSION_BARE}),
    # The deprecated --repository-url: ignored next to --repository, else the repository.
    case('repository-url-ignored', [*create('acme/skeleton'), '--repository-url=nope']),
    case('repository-url', ['create-project', 'acme/skeleton', '../app', '--add-repository',
                            '--repository-url=' + REPO.split('=', 1)[1]]),
    # The cooldown policy of the global config: a version within it passed over, the error when nothing else is
    # left, and --no-cooldown.
    case('cooldown-latest-withheld', create('acme/cool'), {**ALL, **COOL}, home=COOLDOWN_HOME),
    case('cooldown-all-withheld', create('acme/cool', '^2.0'), {**ALL, **COOL}, home=COOLDOWN_HOME),
    case('cooldown-off', create('acme/cool', '--no-cooldown'), {**ALL, **COOL}, home=COOLDOWN_HOME),
    # A repository in a .json file: found; refused by composer.json's schema once added; and a missing one.
    case('repository-json-file', ['create-project', 'acme/skeleton', '../app', '--repository=../src/repo.json',
                                  '--no-install'], {**ALL, **REPO_JSON}),
    case('repository-json-file-added', ['create-project', 'acme/skeleton', '../app',
                                        '--repository=../src/repo.json', '--add-repository'], {**ALL, **REPO_JSON}),
    case('repository-json-missing', ['create-project', 'acme/skeleton', '../app', '--repository=nope.json']),
    # Without a package: the project in the current directory installed, its self.version set to its version.
    case('without-package', ['create-project'], files=HERE),
    # Without a package and without that project, Composer stops before it writes anything, also with --no-install;
    # the same where COMPOSER names a file that isn't there, or composer.json is a directory. A COMPOSER that names
    # a directory stops it with a message of its own.
    case('without-package-no-composer-json', ['create-project']),
    case('without-package-no-composer-json-no-install', ['create-project', '--no-install']),
    case('without-package-composer-env-missing', ['create-project'], files=HERE, env={'COMPOSER': 'other.json'}),
    case('without-package-composer-json-directory', ['create-project'], dirs=['run/composer.json']),
    case('without-package-composer-env-directory', ['create-project'], files=HERE, dirs=['run/sub'],
         env={'COMPOSER': 'sub'}),
    # --ask without a terminal asks nothing.
    case('ask-without-terminal', create('acme/skeleton', '--ask')),
    # Two repositories: the path one under its URL, and packagist.org turned off.
    case('add-two-repositories', [*create('acme/skeleton'), '--repository={"packagist.org":false}']),
    # The target directory.
    case('target-not-empty', create('acme/skeleton'), files={'app/keep.txt': 'keep\n'}),
    case('target-empty', create('acme/skeleton'), dirs=['app']),
    case('target-is-file', create('acme/skeleton'), files={'app': 'a file\n'}),
    # Without a directory, the package's name: run where src/ is, with a skeleton that needs nothing.
    case('default-directory', ['create-project', 'acme/standalone',
                               '--repository={"type":"path","url":"src/standalone","options":{"symlink":false}}'],
         {**STANDALONE}, cwd=''),
    # -d, before the command's name or after it.
    case('working-dir-before', ['-d', 'run', *create('acme/skeleton')], cwd=''),
    case('working-dir-after', [*create('acme/skeleton'), '--working-dir=run'], cwd=''),
]


def composer(cwd, args, home, extra=None, timeout=120):
    env = {'PATH': os.environ['PATH'], 'HOME': home, 'COMPOSER_HOME': os.path.join(home, '.composer'),
           'COMPOSER_CACHE_DIR': os.path.join(home, '.cache'), 'COLUMNS': '500', **(extra or {})}
    return subprocess.run(['php', PHAR, *args], cwd=cwd, env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL,
                          timeout=timeout)


def exception_message(stderr):
    """The lines of Composer's exception block (`In X line N:` and the message), without the command's usage."""
    lines = stderr.splitlines()
    start = next((i for i, l in enumerate(lines) if re.match(r'^In \S+ line \d+:$', l)), None)
    if start is None:
        return None
    message = []
    for line in lines[start + 1:]:
        if line.startswith('create-project [') or line.startswith('Exception trace:'):
            break
        text = line[2:].rstrip() if line.startswith('  ') else line.rstrip()
        if re.match(r'^In \S+ line \d+:$', text):
            continue
        if text and not re.fullmatch(r'\[[\w\\]+\]', text):
            message.append(text)
    return message


def write(base, files, executable=()):
    for path, content in files.items():
        file = os.path.join(base, path)
        os.makedirs(os.path.dirname(file), exist_ok=True)
        with open(file, 'w') as f:
            f.write(content)
    for path in executable:
        if os.path.exists(os.path.join(base, path)):
            os.chmod(os.path.join(base, path), 0o755)


def tree(base, placeholders):
    """Every file under `base` but src/, by its path: its text (or digest), and the executable ones."""
    after, executable = {}, []
    for dirpath, dirnames, filenames in os.walk(base):
        rel_dir = os.path.relpath(dirpath, base)
        dirnames[:] = sorted(d for d in dirnames if not (rel_dir == '.' and d == 'src'))
        for name in sorted(filenames):
            path = os.path.join(dirpath, name)
            rel = os.path.relpath(path, base)
            inside = rel.split('/', 1)[1] if '/' in rel else rel
            data = open(path, 'rb').read()
            if inside in DIGESTED:
                after[rel] = 'sha256:' + hashlib.sha256(data).hexdigest()
            else:
                after[rel] = placeholders(data.decode('utf-8'))
            if os.stat(path).st_mode & 0o111:
                executable.append(rel)
    return after, executable


def locked_lock():
    """acme/locked's composer.lock, as `composer update` writes it when only acme/lib 1.1.0 is there: made in the
    layout the cases use (the project next to src/), so its paths are the ones a created project has."""
    work = tempfile.mkdtemp(prefix='pun-create-project-lock-')
    home = tempfile.mkdtemp(prefix='pun-create-project-home-')
    try:
        write(work, {**LIB_11, 'app/composer.json': j(LOCKED_JSON)})
        write(os.path.join(home, '.composer'), HOME_CONFIG)
        r = composer(os.path.join(work, 'app'), ['update', '--no-install', '--no-audit'], home)
        assert r.returncode == 0, r.stderr
        return open(os.path.join(work, 'app/composer.lock')).read()
    finally:
        shutil.rmtree(work)
        shutil.rmtree(home)


def record(c):
    home = tempfile.mkdtemp(prefix='pun-create-project-home-')
    work = tempfile.mkdtemp(prefix='pun-create-project-')
    try:
        write(work, {**c['packages'], **c['files']}, c['executable'])
        for d in c['dirs'] + ['run']:
            os.makedirs(os.path.join(work, d), exist_ok=True)
        write(os.path.join(home, '.composer'), {'config.json': c['home']} if 'home' in c else HOME_CONFIG)
        before = {p: open(os.path.join(work, p), 'rb').read() for p in c['packages']}
        r = composer(os.path.join(work, c['cwd']), c['args'], home, c.get('env'))
        here = os.path.realpath(work)

        def placeholders(text):
            return text.replace(here, '{dir}').replace(work, '{dir}')

        after, executable = tree(work, placeholders)
        for path, content in before.items():
            assert open(os.path.join(work, path), 'rb').read() == content, (c['name'], 'changed', path)
        out = {**c, 'exit': r.returncode, 'after': after, 'executable_after': executable}
        message = exception_message(placeholders(r.stderr))
        if message is not None and r.returncode == 1:
            # The test reads only these lines of a run error.
            out['message'] = message
        # Composer's warnings for its deprecated options, which Pun prints too.
        warnings = [l.strip() for l in r.stderr.splitlines() if l.strip().startswith('You are using the deprecated option')]
        if warnings:
            out['warnings'] = warnings
        dumped = json.dumps(out)
        assert '/var/folders' not in dumped and home not in dumped and '/tmp/' not in dumped, (c['name'], dumped[:2000])
        return out
    finally:
        shutil.rmtree(home)
        shutil.rmtree(work)


def main():
    version = subprocess.run(['php', PHAR, '--version'], capture_output=True, text=True).stdout
    assert 'Composer version 2.11.2 ' in version, version
    lock = locked_lock()
    for c in CASES:
        if 'src/locked-1.0.0/composer.json' in c['packages']:
            c['packages'] = {**c['packages'], 'src/locked-1.0.0/composer.lock': lock}
    cases = [record(c) for c in CASES]
    with open(OUT, 'w') as f:
        json.dump({'cases': cases}, f, indent=1, ensure_ascii=False)
        f.write('\n')
    print(f'{OUT}: {len(cases)} cases')


if __name__ == '__main__':
    main()

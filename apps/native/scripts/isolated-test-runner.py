#!/usr/bin/env python3
"""Run Cargo executables with disposable data paths before any test executes.

Also usable for synthetic CLI checks and headless snapshots. No real turns.
"""
import ntpath
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import time

try:
    import fcntl
except ImportError:  # Windows
    fcntl = None

# Held locked by the runner for as long as it lives. Only a folder with this file is ever swept.
MARK = '.locust-test-run'
LEFT_BEHIND_AFTER = 6 * 3600


def base_for(windows, command, env, windows_temp):
    # LOCUST_TEST_TMP puts the folders on another drive (30 Nov: a killed or
    # failing run leaves its folder behind, and thousands filled the Mac SSD).
    # hdiutil refuses images on another drive; core's Unix tests must keep /tmp.
    if not windows and command and os.path.basename(command[0]).startswith('locust_core-'):
        return '/tmp'
    return env.get('LOCUST_TEST_TMP') or (windows_temp if windows else '/tmp')


def child_environment(root, inherited, windows):
    env = dict(inherited)
    # A real-agent test (LOCUST_REAL_*, run only when asked with --ignored) needs
    # its own login. Locust's own data still goes to the disposable folder.
    real = any((name.upper() if windows else name).startswith('LOCUST_REAL_') for name in env)
    paths = [('LOCUST_NATIVE_DATA', 'native'), ('APPDATA', 'appdata'), ('TMPDIR', 'tmp')]
    if windows:
        paths += [('TEMP', 'tmp'), ('TMP', 'tmp')]
    if not real:
        paths += [('HOME', 'home'), ('XDG_CONFIG_HOME', 'config'), ('CODEX_HOME', 'codex')]
        if windows:
            paths += [('USERPROFILE', 'home'), ('LOCALAPPDATA', 'localappdata'),
                      ('XDG_CACHE_HOME', 'cache'), ('XDG_DATA_HOME', 'data'), ('XDG_STATE_HOME', 'state'),
                      ('CLAUDE_CONFIG_DIR', 'claude'), ('GH_CONFIG_DIR', 'gh'),
                      ('CLOUDSDK_CONFIG', 'gcloud'), ('AZURE_CONFIG_DIR', 'azure')]
            # Do not give synthetic children inherited provider credentials
            # or alternate credential/config files. Windows names are
            # case-insensitive; test switches, PATH and system/toolchain
            # variables remain available.
            for name in list(env):
                upper = name.upper()
                if (upper.endswith(('_API_KEY', '_TOKEN', '_SECRET', '_PASSWORD', '_ACCESS_KEY', '_ACCESS_KEY_ID',
                                    '_API_KEY_FILE', '_TOKEN_FILE', '_SECRET_FILE', '_PASSWORD_FILE', '_CREDENTIALS_FILE'))
                        or upper in ('API_KEY', 'TOKEN', 'PASSWORD', 'OPENAI_KEY', 'ANTHROPIC_KEY', 'GITHUB_PAT',
                                     'AWS_SECRET_ACCESS_KEY', 'AWS_CONFIG_FILE', 'AWS_SHARED_CREDENTIALS_FILE',
                                     'GOOGLE_APPLICATION_CREDENTIALS', 'AZURE_CLIENT_SECRET', 'SSH_AUTH_SOCK',
                                     'GIT_ASKPASS', 'SSH_ASKPASS', 'GIT_CONFIG_GLOBAL', 'GIT_CONFIG_SYSTEM',
                                     'GIT_CONFIG_COUNT', 'GIT_SSH_COMMAND')
                        or upper.startswith(('GIT_CONFIG_KEY_', 'GIT_CONFIG_VALUE_'))):
                    del env[name]
            for name in list(env):
                if name.upper() in ('HOMEDRIVE', 'HOMEPATH'):
                    del env[name]
            env['HOMEDRIVE'], env['HOMEPATH'] = ntpath.splitdrive(str(root / 'home'))
    for name, suffix in paths:
        path = root / suffix
        path.mkdir(exist_ok=True)
        if windows:
            # A synthetic inherited mapping can contain alternate-case keys;
            # remove them before publishing the one disposable spelling.
            for inherited_name in list(env):
                if inherited_name.upper() == name:
                    del env[inherited_name]
        env[name] = str(path)
    if windows:
        for name in list(env):
            if name.upper() in ('LOCUST_TEST_ROOT', 'LOCUST_MCP_CONNECTION'):
                del env[name]
    env['LOCUST_TEST_ROOT'] = str(root)
    if windows:
        # Python there reads and writes its pipes in the system's old code page, so a stand-in agent garbled every
        # word outside it (the dash in the reference-folders line) and refused the prompt it was sent.
        env['PYTHONUTF8'] = '1'
    env.pop('LOCUST_MCP_CONNECTION', None)
    return env


def hold(root):
    """Marks a folder as this runner's own, and keeps the mark locked until the runner is gone."""
    mark = open(root / MARK, 'x')
    if fcntl:
        fcntl.flock(mark, fcntl.LOCK_EX)
    return mark


def sweep(base):
    """Removes what stopped runners left: folders with a runner's own mark, hours old, that no runner still holds."""
    if not fcntl:
        return
    for left in pathlib.Path(base).glob('locust-native-*'):
        try:
            if not stat.S_ISDIR(left.lstat().st_mode):
                continue
            seen = (left / MARK).lstat()
            if not stat.S_ISREG(seen.st_mode) or time.time() - seen.st_mtime <= LEFT_BEHIND_AFTER:
                continue
            with open(left / MARK, 'r+') as mark:
                fcntl.flock(mark, fcntl.LOCK_EX | fcntl.LOCK_NB)
                shutil.rmtree(left, ignore_errors=True)
        except OSError:
            continue


def main(command):
    windows = os.name == 'nt'
    base = base_for(windows, command, os.environ, tempfile.gettempdir() if windows else None)
    os.makedirs(base, exist_ok=True)
    # A stopped runner leaves its folder, and thousands of them once filled a drive.
    sweep(base)
    # cargo-nextest removes each folder as soon as a test ends. Its child
    # may still be writing (window_drive_tests::install_runs_the_rows_line_and_says_how_it_ended).
    with tempfile.TemporaryDirectory(prefix='locust-native-', dir=base, ignore_cleanup_errors=True) as directory:
        root = pathlib.Path(directory).resolve()
        with hold(root):
            result = subprocess.run(command, env=child_environment(root, os.environ, windows))
        return result.returncode


if __name__ == '__main__':
    raise SystemExit(main(sys.argv[1:]))

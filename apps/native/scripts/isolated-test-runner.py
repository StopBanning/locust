#!/usr/bin/env python3
"""Run Cargo executables with disposable data paths before any test executes.

Also usable for synthetic CLI checks and headless snapshots. No real turns.
"""
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

# ignore_cleanup_errors: under cargo-nextest each test gets its own folder, removed as soon as it ends, and a test whose
# child process is still writing (window_drive_tests::install_runs_the_rows_line_and_says_how_it_ended, 16 Nov) made the
# removal fail after the test had passed.
# LOCUST_TEST_TMP puts the folders on another drive (30 Nov: a killed or failing run leaves its folder behind, and
# thousands of them filled the Mac's internal SSD from /tmp). Folders this runner left more than six hours ago are
# swept first; a running test's folder is never that old.
BASE = os.environ.get('LOCUST_TEST_TMP') or '/tmp'
# hdiutil refuses to attach a disk image kept on another drive ("attach failed - Permission denied", 1 Dec), and
# locust-core's Mac update and bundle tests build and mount one, the app's own update code under TMPDIR too. So the
# core test binary keeps its folders on the internal /tmp, still swept below.
if sys.argv[1:] and os.path.basename(sys.argv[1]).startswith('locust_core-'):
    BASE = '/tmp'
os.makedirs(BASE, exist_ok=True)
for stale in pathlib.Path(BASE).glob('locust-native-*'):
    try:
        if stale.is_dir() and time.time() - stale.stat().st_mtime > 6 * 3600:
            shutil.rmtree(stale, ignore_errors=True)
    except OSError:
        pass
with tempfile.TemporaryDirectory(prefix='locust-native-', dir=BASE, ignore_cleanup_errors=True) as directory:
    root = pathlib.Path(directory).resolve()
    env = dict(os.environ)
    # A real-agent test (LOCUST_REAL_*, run only when asked with --ignored) needs the agents' own logins, which
    # live under the real HOME / CODEX_HOME: those stay. Locust's own data still goes to the disposable folder,
    # and those tests build their stores under it, so neither the real native nor Electron folder is touched.
    real = any(name.startswith('LOCUST_REAL_') for name in env)
    paths = [('LOCUST_NATIVE_DATA', 'native'), ('APPDATA', 'appdata'), ('TMPDIR', 'tmp')]
    if not real:
        paths += [('HOME', 'home'), ('XDG_CONFIG_HOME', 'config'), ('CODEX_HOME', 'codex')]
    for name, suffix in paths:
        path = root / suffix
        path.mkdir()
        env[name] = str(path)
    env['LOCUST_TEST_ROOT'] = str(root)
    env.pop('LOCUST_MCP_CONNECTION', None)
    command = sys.argv[1:]
    result = subprocess.run(command, env=env)
    raise SystemExit(result.returncode)

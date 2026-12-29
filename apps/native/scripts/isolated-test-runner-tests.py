#!/usr/bin/env python3
"""Portable runner contract tests; Windows path selection without a Windows OS."""
import importlib.util
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

path = pathlib.Path(__file__).with_name('isolated-test-runner.py')
spec = importlib.util.spec_from_file_location('isolated_test_runner', path)
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


class RunnerTests(unittest.TestCase):
    def test_job249_windows_core_uses_windows_temp_and_unix_keeps_core_internal(self):
        self.assertEqual(runner.base_for(True, ['locust_core-example.exe'], {}, 'win-temp'), 'win-temp')
        self.assertEqual(runner.base_for(True, ['locust_core-example.exe'], {'LOCUST_TEST_TMP': 'other'}, 'win-temp'), 'other')
        self.assertEqual(runner.base_for(False, ['locust_core-example'], {'LOCUST_TEST_TMP': 'other'}, None), '/tmp')
        self.assertEqual(runner.base_for(False, ['locust-native'], {'LOCUST_TEST_TMP': 'other'}, None), 'other')
        self.assertEqual(runner.base_for(False, ['locust-native'], {}, None), '/tmp')

    def test_job249_windows_fake_child_never_inherits_user_paths_or_credentials(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            names = ('LOCUST_NATIVE_DATA', 'APPDATA', 'TMPDIR', 'TEMP', 'TMP', 'HOME',
                     'XDG_CONFIG_HOME', 'CODEX_HOME', 'USERPROFILE', 'LOCALAPPDATA',
                     'XDG_CACHE_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME',
                     'CLAUDE_CONFIG_DIR', 'GH_CONFIG_DIR', 'CLOUDSDK_CONFIG', 'AZURE_CONFIG_DIR')
            keys = ('OPENAI_API_KEY', 'ANTHROPIC_AUTH_TOKEN', 'github_token', 'GH_TOKEN',
                    'AWS_SECRET_ACCESS_KEY', 'AWS_SHARED_CREDENTIALS_FILE',
                    'GOOGLE_APPLICATION_CREDENTIALS', 'SSH_AUTH_SOCK', 'GIT_ASKPASS', 'GITHUB_TOKEN_FILE')
            inherited = {name: 'not-the-test-directory' for name in names}
            inherited.update({name: 'made-up' for name in keys})
            inherited.update({'userprofile': 'old-home', 'LOCUST_MCP_CONNECTION': 'old-connection',
                              'locust_mcp_connection': 'other-connection',
                              'PATH': 'fixture-toolchain', 'LOCUST_TEST_CASE': 'keep'})
            env = runner.child_environment(root, inherited, True)
            for name in names:
                self.assertEqual(pathlib.Path(env[name]).parent, root)
                self.assertTrue(pathlib.Path(env[name]).is_dir())
            for name in (*keys, 'userprofile', 'LOCUST_MCP_CONNECTION', 'locust_mcp_connection'):
                self.assertNotIn(name, env)
            self.assertEqual(env['HOME'], env['USERPROFILE'])
            self.assertEqual(env['TEMP'], env['TMP'])
            self.assertEqual(env['LOCUST_TEST_ROOT'], str(root))
            self.assertEqual(env['PATH'], 'fixture-toolchain')
            self.assertEqual(env['LOCUST_TEST_CASE'], 'keep')

    def test_job249_windows_real_flag_preserves_login_but_uses_disposable_data(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            login = {'HOME': 'own-home', 'USERPROFILE': 'own-profile', 'LOCALAPPDATA': 'own-local',
                     'CODEX_HOME': 'own-codex', 'CLAUDE_CONFIG_DIR': 'own-claude',
                     'GH_TOKEN': 'made-up', 'LOCUST_REAL_FIXTURE': '1'}
            env = runner.child_environment(root, login, True)
            for name, value in login.items():
                self.assertEqual(env[name], value)
            for name in ('LOCUST_NATIVE_DATA', 'APPDATA', 'TEMP', 'TMP', 'TMPDIR'):
                self.assertEqual(pathlib.Path(env[name]).parent, root)

    def test_core_runner_is_a_regular_launcher_of_the_same_disposable_child(self):
        native = path.resolve().parents[1]
        core = native / 'core'
        entry = core / 'scripts' / 'isolated-test-runner.py'
        self.assertTrue(entry.is_file())
        self.assertFalse(entry.is_symlink(), 'a Windows checkout need not support symlinks')
        probe = ("import os, pathlib, sys; "
                 "root = pathlib.Path(os.environ['LOCUST_TEST_ROOT']); "
                 "assert pathlib.Path(os.environ['LOCUST_NATIVE_DATA']).parent == root; "
                 "assert pathlib.Path(os.environ['HOME']).parent == root; "
                 "assert sys.argv[1:] == ['two words', '--fixture']; "
                 "sys.exit(7)")
        with tempfile.TemporaryDirectory() as parent:
            env = {k:v for k,v in os.environ.items() if not k.upper().startswith('LOCUST_REAL_')}
            env['LOCUST_TEST_TMP'] = parent
            for folder in (native, core):
                result = subprocess.run([sys.executable, 'scripts/isolated-test-runner.py', sys.executable,
                                         '-c', probe, 'two words', '--fixture'],
                                        cwd=folder, env=env, capture_output=True, text=True)
                self.assertEqual(result.returncode, 7, result.stderr)
                self.assertEqual(list(pathlib.Path(parent).iterdir()), [], 'both entries clean the disposable folder')

    def test_old_unowned_folder_survives_a_runner_and_its_own_root_is_cleaned(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = pathlib.Path(directory)
            other = parent / "locust-native-personal-fixture"
            other.mkdir()
            note = other / "kept.txt"
            note.write_text("another test's work")
            # Modification time is not ownership or liveness.
            os.utime(other, (1, 1))
            env = {k:v for k,v in os.environ.items() if not k.upper().startswith("LOCUST_REAL_")}
            env["LOCUST_TEST_TMP"] = directory
            result = subprocess.run([sys.executable, str(path), sys.executable,
                                     "-c", "import sys; sys.exit(7)"],
                                    env=env, capture_output=True, text=True)
            self.assertEqual(result.returncode, 7, result.stderr)
            self.assertTrue(note.is_file(), "the runner must not delete a directory it never created")
            self.assertEqual(note.read_text(), "another test's work")
            self.assertEqual(list(parent.iterdir()), [other], "its own temporary directory is cleaned")

    @unittest.skipIf(runner.fcntl is None, 'needs file locks')
    def test_only_an_old_folder_its_runner_let_go_of_is_swept(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = pathlib.Path(directory)
            folders = {}
            for name in ('left', 'running', 'young', 'unmarked'):
                folders[name] = parent / f'locust-native-{name}'
                folders[name].mkdir()
                (folders[name] / 'note.txt').write_text(name)
            held = {name: runner.hold(folders[name]) for name in ('left', 'running', 'young')}
            held['left'].close()
            held['young'].close()
            for name in ('left', 'running'):
                os.utime(folders[name] / runner.MARK, (1, 1))
            os.utime(folders['unmarked'], (1, 1))
            env = {k:v for k,v in os.environ.items() if not k.upper().startswith('LOCUST_REAL_')}
            env['LOCUST_TEST_TMP'] = directory
            probe = f"""
import fcntl, os
with open(os.path.join(os.environ['LOCUST_TEST_ROOT'], {runner.MARK!r}), 'r+') as mark:
    try:
        fcntl.flock(mark, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise SystemExit(0)
raise SystemExit('nobody holds this run')
"""
            subprocess.run([sys.executable, str(path), sys.executable, '-c', probe], env=env, check=True)
            self.assertFalse(folders['left'].exists(), 'a stopped runner has nobody else to clean up after it')
            for name in ('running', 'young', 'unmarked'):
                self.assertEqual((folders[name] / 'note.txt').read_text(), name)
            held['running'].close()

    def test_job249_unix_fake_keeps_standing_environment_contract(self):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            env = runner.child_environment(root, {'PATH': 'fixture', 'OPENAI_API_KEY': 'made-up'}, False)
            self.assertEqual(env['OPENAI_API_KEY'], 'made-up')  # unchanged Unix behavior
            self.assertEqual(env['PATH'], 'fixture')
            for name in ('HOME', 'LOCUST_NATIVE_DATA', 'APPDATA', 'TMPDIR', 'XDG_CONFIG_HOME', 'CODEX_HOME'):
                self.assertEqual(pathlib.Path(env[name]).parent, root)


if __name__ == '__main__':
    unittest.main()

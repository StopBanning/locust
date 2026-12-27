#!/usr/bin/env python3
"""Portable runner contract tests; Windows path selection without a Windows OS."""
import importlib.util
import pathlib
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

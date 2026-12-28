#!/usr/bin/env python3
"""Test copy's ownership boundary without running rsync or launching a subject."""
import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("measure-idle.sh").resolve()


class CopyTests(unittest.TestCase):
    def setUp(self):
        self.parent = tempfile.TemporaryDirectory()
        self.addCleanup(self.parent.cleanup)
        self.root = pathlib.Path(self.parent.name).resolve()  # a Mac's temporary folder is reached through a link
        self.home = self.root / "home"
        self.source = self.home / "work/scratch/dogfood/subject-data"
        self.source.mkdir(parents=True)
        self.work = self.root / "work"
        self.work.mkdir()
        self.source_note = self.source / "note.txt"
        self.source_note.write_text("made-up source")
        self.call = self.root / "rsync-called"
        commands = self.root / "commands"
        commands.mkdir()
        # The old copy road must be observable without actually mirroring
        # anything. The stand-in only files a receipt in this temporary root.
        fake = commands / "rsync"
        fake.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$FAKE_COPY_CALL"\n')
        fake.chmod(0o700)
        self.env = dict(os.environ, HOME=str(self.home), SPEED_WORK=str(self.work),
                        SPEED_OUT=str(self.work / "idle.tsv"),
                        PATH=str(commands) + os.pathsep + os.environ["PATH"],
                        FAKE_COPY_CALL=str(self.call))

    def copy(self, data):
        return subprocess.run(["bash", str(SCRIPT), "copy"],
                              env=dict(self.env, LOCUST_NATIVE_DATA=str(data)),
                              capture_output=True, text=True)

    def test_existing_folder_is_not_given_to_the_copy_program(self):
        other = self.root / "other"
        other.mkdir()
        note = other / "note.txt"
        note.write_text("another lane's work")
        result = self.copy(other)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.call.exists())
        self.assertEqual(note.read_text(), "another lane's work")

    def test_source_is_not_given_to_the_copy_program_as_destination(self):
        result = self.copy(self.source)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.call.exists())
        self.assertEqual(self.source_note.read_text(), "made-up source")

    def test_nested_destination_is_refused_without_creating_it(self):
        data = self.source / "another-copy"
        result = self.copy(data)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertFalse(self.call.exists())
        self.assertFalse(data.exists())

    def test_fresh_folder_is_created_and_no_deletion_is_requested(self):
        data = self.work / "subject-data"
        result = self.copy(data)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(data.is_dir())
        args = self.call.read_text().splitlines()
        self.assertNotIn("--delete", args)
        self.assertIn(str(self.source) + "/", args)
        self.assertIn(str(data) + "/", args)


if __name__ == "__main__":
    unittest.main()

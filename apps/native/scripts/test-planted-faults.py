#!/usr/bin/env python3
"""What planted-faults.py may call a catch: python3 scripts/test-planted-faults.py"""
import importlib.util
import pathlib
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("planted_faults", pathlib.Path(__file__).with_name("planted-faults.py"))
faults = importlib.util.module_from_spec(spec)
spec.loader.exec_module(faults)


def fault(path):
    return faults.Fault(f"{path}|||old ==> new")


class PlantedFaults(unittest.TestCase):
    def answers(self, paths, failed):
        return [answer for _, answer, _ in faults.judge_group([fault(p) for p in paths], set(failed))]

    def test_one_fault_a_file_and_the_wide_files_alone(self):
        made = faults.groups_of([fault(p) for p in ("src/a.rs", "src/main.rs", "src/b.rs", "src/a.rs", "core/src/c.rs")])
        self.assertEqual([[f.path for f in g] for g in made], [["src/a.rs", "src/b.rs"], ["src/a.rs"], ["core/src/c.rs"], ["src/main.rs"]])

    def test_nothing_new_failed_is_a_miss_for_all(self):
        self.assertEqual(self.answers(["src/ui/a.rs", "src/ui/b.rs"], []), ["MISSED", "MISSED"])

    def test_a_catch_is_only_shared_out_when_every_failure_is_explained(self):
        self.assertEqual(self.answers(["src/ui/buddy.rs", "src/ui/rooms.rs"], ["buddy::tests::one"]), ["CAUGHT", None])
        self.assertEqual(self.answers(["src/ui/buddy.rs", "src/ui/rooms.rs"], ["buddy::tests::one", "org::tests::two"]), [None, None])
        self.assertEqual(self.answers(["src/ui/buddy.rs", "src/ui/rooms.rs"], ["buddy::rooms::one"]), [None, None])

    def test_a_short_file_name_inside_another_word_is_no_catch(self):
        self.assertEqual(self.answers(["src/ui/org.rs"], ["reorganise::tests::one"]), [None])

    def test_a_failure_is_read_from_its_line_and_from_the_list(self):
        log = "test a::one ... ok\ntest a::two ... FAILED\nprinted\nfailures:\n\n---- a::two stdout ----\n\nfailures:\n    a::three\n    a::two\n\ntest result: FAILED."
        self.assertEqual(faults.failures_in(log), {"a::two", "a::three"})

    def test_a_fault_may_span_lines_and_end_in_nothing(self):
        read = faults.Fault("core/src/x.rs|||one\n    two ==>")
        self.assertEqual((read.old, read.new, read.package), ("one\n    two", "", "locust-core"))

    def test_an_edit_made_while_a_fault_is_in_stays_and_only_the_fault_goes(self):
        with tempfile.TemporaryDirectory() as folder:
            file = pathlib.Path(folder) / "a.rs"
            one = faults.Fault(f"{file}|||old ==> new")
            for meanwhile, after in ((lambda t: t, "one old two"), (lambda t: t + " three", "one old two three")):
                file.write_text("one old two")
                kept = {file: "one old two"}
                file.write_text(meanwhile("one new two"))
                faults.put_back(kept, [one])
                self.assertEqual(file.read_text(), after)
            file.write_text("somebody took both words out")
            with self.assertRaises(SystemExit):
                faults.put_back({file: "one old two"}, [one])
            self.assertEqual(file.read_text(), "somebody took both words out")

    def test_the_windows_own_tests_are_never_built_in_one_piece(self):
        with tempfile.TemporaryDirectory() as folder:
            out = pathlib.Path(folder)
            for n in (1, 2, 3):
                (out / f"part-{n}").touch()
            made, run = faults.builds("locust-native", out), faults.runs("locust-native", out)
        self.assertTrue(any("scripts/window-tests-in-parts.py" in command for command in made))
        for command in made + run:
            if command[0] == "cargo":
                self.assertEqual([command[i + 1] for i, word in enumerate(command) if word == "--bin"], ["locust"], command)
        self.assertEqual([pathlib.Path(command[2]).name for command in run[1:]], ["part-1", "part-2", "part-3"])
        self.assertEqual(faults.builds("locust-core", out), [["cargo", "test", "-p", "locust-core", "--no-run"]])

    def answer_of(self, *programs):
        """run_tests with these shell lines as its test programs."""
        kept = faults.builds, faults.runs
        faults.builds, faults.runs = lambda *_: [["true"]], lambda *_: [["sh", "-c", line] for line in programs]
        try:
            with tempfile.TemporaryDirectory() as folder:
                return faults.run_tests("locust-native", pathlib.Path(folder, "log"))
        finally:
            faults.builds, faults.runs = kept

    def test_every_part_answers_for_itself(self):
        red = "echo 'test a::one ... FAILED'; exit 101"
        self.assertEqual(self.answer_of("true", "true"), ("ran", set()))
        self.assertEqual(self.answer_of(red, "echo 'test b::two ... FAILED'; exit 101"), ("ran", {"a::one", "b::two"}))
        self.assertEqual(self.answer_of(red, "exit 1"), ("DIED", {"a::one"}))


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""What planted-faults.py may call a catch: python3 scripts/test-planted-faults.py"""
import importlib.util
import pathlib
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


if __name__ == "__main__":
    unittest.main()

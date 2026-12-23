#!/usr/bin/env python3
"""Run the release bundle path with local tools standing in for build and pack."""
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parent
VERSION = "1.2.3"
BUNDLE_ID = "com.automatedworkflow.locust"
FILES = (
    "icon.icns",
    "CHANGELOG.md",
    "THIRD_PARTY_NOTICES.md",
    "THIRD_PARTY_NOTICES_RUST.md",
    "COPYRIGHT-library.html",
    "recall/model.onnx",
    "recall/vocab.txt",
)


class MacBundle(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = self.root / "fixture repo"
        self.native = self.repo / "apps/native"
        self.scripts = self.native / "scripts"
        self.scripts.mkdir(parents=True)
        for name in ("bundle-mac.sh", "check-mac-bundle.py"):
            shutil.copyfile(SCRIPTS / name, self.scripts / name)
        self.write(self.native / "Cargo.toml", f'[package]\nversion = "{VERSION}"\n')
        self.write(self.repo / "CHANGELOG.md", "## A release\nSomething changed.\n")
        self.write(self.repo / "THIRD_PARTY_NOTICES.md", "Notices fixture\n")
        self.recall = self.repo / "apps/desktop/resources/recall"
        self.write(self.recall / "model.onnx", "model fixture\n")
        self.write(self.recall / "vocab.txt", "words fixture\n")
        self.write(self.repo / "design/locust-desktop/brand/app-icon/icon-1024.png", "icon fixture\n")
        self.out = self.root / "out"
        self.app = self.out / "Locust.app"
        self.bin = self.root / "tools"
        self.log = self.root / "steps"
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}:{os.environ['PATH']}",
            "CARGO_TARGET_DIR": str(self.root / "target"),
            "TEST_ROOT": str(self.root),
            "TEST_STEPS": str(self.log),
            "TEST_STALE_NOTICES": "0",
        }
        self.write(self.root / "toolchain/share/doc/rust/COPYRIGHT-library.html", "Notices fixture\n")
        self.tool("rustc", '[ "$*" = "--print sysroot" ] && printf "%s\\n" "$TEST_ROOT/toolchain"')
        self.tool("cargo", '''
case "$*" in
  "build --profile product") profile=product ;;
  "build --release") profile=release ;;
  *) echo "unexpected build invocation" >&2; exit 92 ;;
esac
printf 'build\n' >> "$TEST_STEPS"
mkdir -p "$CARGO_TARGET_DIR/$profile"
exe="$CARGO_TARGET_DIR/$profile/locust-native"
printf '#!/bin/sh\nexit 0\n' > "$exe"
chmod 755 "$exe"
''')
        self.write(self.scripts / "rust-notices.py", '''
import os
from pathlib import Path
import sys
with open(os.environ["TEST_STEPS"], "a") as log:
    if sys.argv[1:] == ["--check"]:
        log.write("notices check\\n")
        if os.environ["TEST_STALE_NOTICES"] == "1":
            sys.exit("rust-notices.py: checked-in list is stale")
    elif len(sys.argv) == 3 and sys.argv[1] == "--app":
        log.write("notices app\\n")
        Path(sys.argv[2]).write_text("Rust licences fixture\\n")
    else:
        sys.exit("unexpected notice invocation")
''')
        self.tool("sips", 'for arg do out="$arg"; done; printf "png fixture\\n" > "$out"')
        self.tool("iconutil", 'for arg do out="$arg"; done; printf "icns fixture\\n" > "$out"')
        self.tool("strip", 'exit 0')
        self.tool("codesign", 'printf "sign\\n" >> "$TEST_STEPS"')
        self.tool("uname", '[ "$*" = "-m" ] && printf "x86_64\\n"')
        self.tool("ditto", 'cp -R "$1" "$2"')
        self.tool("hdiutil", '''
[ "$1" = create ] || exit 93
printf "pack\n" >> "$TEST_STEPS"
for arg do out="$arg"; done
printf "disk image fixture\n" > "$out"
''')

    @staticmethod
    def write(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def tool(self, name, script):
        path = self.bin / name
        self.write(path, "#!/bin/sh\nset -e\n" + script + "\n")
        path.chmod(0o755)

    def check(self):
        return subprocess.run(
            [sys.executable, str(self.scripts / "check-mac-bundle.py"), str(self.app)],
            text=True, capture_output=True, check=False,
        )

    def bundle(self, *mode):
        return subprocess.run(
            ["/bin/sh", str(self.scripts / "bundle-mac.sh"), *mode, "--out", str(self.out)],
            env=self.env, text=True, capture_output=True, check=False,
        )

    def fake_finished_app(self, **fields):
        info = dict(
            CFBundleIdentifier=BUNDLE_ID,
            CFBundleExecutable="locust-native",
            CFBundleIconFile="icon",
            CFBundleShortVersionString=VERSION,
            CFBundleVersion=VERSION,
            LocustApp="rust",
        )
        info.update(fields)
        plist = self.app / "Contents/Info.plist"
        plist.parent.mkdir(parents=True)
        plist.write_bytes(plistlib.dumps(info))
        program = self.app / "Contents/MacOS/locust-native"
        self.write(program, "#!/bin/sh\nexit 0\n")
        program.chmod(0o755)
        for resource in FILES:
            self.write(self.app / "Contents/Resources" / resource, "fixture\n")

    def steps(self):
        return self.log.read_text(encoding="utf-8").splitlines()

    def test_finished_bundle_passes_and_each_missing_resource_is_reported(self):
        self.fake_finished_app()
        done = self.check()
        self.assertEqual(done.returncode, 0, done.stderr)
        for resource in FILES:
            (self.app / "Contents/Resources" / resource).unlink()
        done = self.check()
        self.assertEqual(done.returncode, 1, done.stderr)
        self.assertEqual(done.stderr.splitlines(), [
            f"Missing or empty Contents/Resources/{resource}." for resource in FILES
        ])

    def test_checks_plist_identity_and_both_versions_against_package(self):
        self.fake_finished_app(
            CFBundleIdentifier="invalid.bundle",
            CFBundleExecutable="unexpected-program",
            CFBundleShortVersionString="1.2.2",
            CFBundleVersion="1.2.2",
            LocustApp="other",
        )
        done = self.check()
        self.assertEqual(done.returncode, 1, done.stderr)
        self.assertEqual(done.stderr.splitlines(), [
            f"Contents/Info.plist must set CFBundleIdentifier to {BUNDLE_ID}.",
            "Contents/Info.plist must set CFBundleExecutable to locust-native.",
            "Contents/Info.plist must set LocustApp to rust.",
            f"Contents/Info.plist must set CFBundleShortVersionString to {VERSION}.",
            f"Contents/Info.plist must set CFBundleVersion to {VERSION}.",
        ])

    def test_unreadable_plist_is_one_plain_line(self):
        self.fake_finished_app()
        for broken in (
            '<?xml version="1.0"?><plist><dict>',
            "<plist><dict><key>Date</key><date>not a date</date></dict></plist>",
        ):
            with self.subTest(broken=broken):
                self.write(self.app / "Contents/Info.plist", broken)
                done = self.check()
                self.assertEqual(done.returncode, 1)
                self.assertEqual(done.stderr, "Cannot read Contents/Info.plist.\n")

    def test_main_and_extra_programs_must_be_executable(self):
        self.fake_finished_app()
        main = self.app / "Contents/MacOS/locust-native"
        main.chmod(0o644)
        self.write(self.app / "Contents/MacOS/extra-program", "#!/bin/sh\nexit 0\n")
        done = self.check()
        self.assertEqual(done.returncode, 1, done.stderr)
        self.assertEqual(done.stderr.splitlines(), [
            "Contents/MacOS/extra-program is not executable.",
            "Contents/MacOS/locust-native is not executable.",
        ])
        main.unlink()
        done = self.check()
        self.assertIn("Missing or empty Contents/MacOS/locust-native.", done.stderr)

    def test_release_checks_notices_and_packs_the_changelog(self):
        done = self.bundle("--release")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual(self.steps(), ["build", "notices app", "notices check", "sign", "pack"])
        self.assertEqual(
            (self.app / "Contents/Resources/CHANGELOG.md").read_bytes(),
            (self.repo / "CHANGELOG.md").read_bytes(),
        )
        self.assertTrue((self.out / f"Locust-{VERSION}-mac-x64.dmg").is_file())

    def test_release_with_missing_recall_never_signs_or_packs(self):
        (self.recall / "vocab.txt").unlink()
        done = self.bundle("--release")
        self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
        self.assertIn("Missing or empty Contents/Resources/recall/model.onnx.", done.stderr)
        self.assertIn("Missing or empty Contents/Resources/recall/vocab.txt.", done.stderr)
        self.assertEqual(self.steps(), ["build", "notices app", "notices check"])
        self.assertFalse(list(self.out.glob("*.dmg")))

    def test_release_refuses_stale_notices_before_building_the_app(self):
        self.env["TEST_STALE_NOTICES"] = "1"
        done = self.bundle("--release")
        self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
        self.assertIn("checked-in list is stale", done.stderr)
        self.assertEqual(self.steps(), ["build", "notices app", "notices check"])
        self.assertFalse(self.app.exists())

    def test_preview_can_still_lack_recall_and_does_not_check_release_notices(self):
        shutil.rmtree(self.recall)
        self.env["TEST_STALE_NOTICES"] = "1"
        done = self.bundle()
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn("has no memory-recall model", done.stderr)
        self.assertEqual(self.steps(), ["build", "notices app", "sign"])
        self.assertTrue((self.out / "Locust Native.app/Contents/Resources/CHANGELOG.md").is_file())


if __name__ == "__main__":
    unittest.main()

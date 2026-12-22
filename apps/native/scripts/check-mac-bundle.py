#!/usr/bin/env python3
"""Preflight a finished release Locust.app before signing and packing it."""
import os
from pathlib import Path
import plistlib
import re
import sys
from xml.parsers.expat import ExpatError

RESOURCES = (
    "icon.icns",
    "CHANGELOG.md",
    "THIRD_PARTY_NOTICES.md",
    "THIRD_PARTY_NOTICES_RUST.md",
    "COPYRIGHT-library.html",
    "recall/model.onnx",
    "recall/vocab.txt",
)


def package_version(manifest):
    in_package = False
    for line in manifest.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if line.startswith("["):
            in_package = line == "[package]"
        if in_package:
            version = re.fullmatch(r'version\s*=\s*"([^"]+)"\s*(?:#.*)?', line)
            if version:
                return version[1]
    raise ValueError("no package version")


def nonempty(path):
    try:
        return not path.is_symlink() and path.is_file() and path.stat().st_size > 0
    except OSError:
        return False


def problems(app, manifest):
    contents = app / "Contents"
    plist = contents / "Info.plist"
    try:
        version = package_version(manifest)
    except (OSError, ValueError):
        version = None
        yield "Cannot read the [package] version in Cargo.toml."

    if not nonempty(plist):
        yield "Missing or empty Contents/Info.plist."
    else:
        try:
            with plist.open("rb") as handle:
                info = plistlib.load(handle)
            if not isinstance(info, dict):
                raise ValueError("not a dictionary")
        except (OSError, ValueError, TypeError, AttributeError, plistlib.InvalidFileException, ExpatError):
            yield "Cannot read Contents/Info.plist."
        else:
            expected = {
                "CFBundleIdentifier": "com.automatedworkflow.locust",
                "CFBundleExecutable": "locust-native",
                "CFBundleIconFile": "icon",
                "LocustApp": "rust",
            }
            if version:
                expected.update(CFBundleShortVersionString=version, CFBundleVersion=version)
            for key, value in expected.items():
                if info.get(key) != value:
                    yield f"Contents/Info.plist must set {key} to {value}."

    for name in RESOURCES:
        if not nonempty(contents / "Resources" / name):
            yield f"Missing or empty Contents/Resources/{name}."

    # MacOS contains the shipped executables, not the helper embedded in
    # locust-native and extracted to temporary storage at run time.
    macos = contents / "MacOS"
    programs = {macos / "locust-native"}
    if macos.is_dir():
        programs.update(path for path in macos.rglob("*") if not path.is_dir() or path.is_symlink())
    for path in sorted(programs):
        name = path.relative_to(app).as_posix()
        if not nonempty(path):
            yield f"Missing or empty {name}."
        elif not os.access(path, os.X_OK):
            yield f"{name} is not executable."


def main():
    if len(sys.argv) != 2:
        print("Usage: check-mac-bundle.py Locust.app", file=sys.stderr)
        return 2
    app = Path(sys.argv[1])
    if not app.is_dir():
        print("No Locust.app folder to check.", file=sys.stderr)
        return 1
    manifest = Path(__file__).resolve().parent.parent / "Cargo.toml"
    issues = list(problems(app, manifest))
    for issue in issues:
        print(issue, file=sys.stderr)
    return int(bool(issues))


if __name__ == "__main__":
    sys.exit(main())

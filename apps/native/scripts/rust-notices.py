#!/usr/bin/env python3
"""The Rust libraries compiled into the Mac/Windows apps and their licences: THIRD_PARTY_NOTICES_RUST.md
and THIRD_PARTY_NOTICES_RUST_WINDOWS.md, which
THIRD_PARTY_NOTICES.md points at.

  scripts/rust-notices.py               write the list at the repository root
  scripts/rust-notices.py --check       write nothing; exit 1 when Cargo.lock has moved on since the list was written, or
                                        when writing it again would change it
  scripts/rust-notices.py --app <file>  write the Mac app's copy: the list, then every licence text (scripts/bundle-mac.sh)
  scripts/rust-notices.py --windows     write the Windows x64 list at the repository root
  scripts/rust-notices.py --windows-check  check the Windows x64 list
  scripts/rust-notices.py --windows-app <file>  write the Windows x64 list and full licence texts

The repository's copy names each text by its content and does not hold it: some copyright lines carry their author's
email address, which this public repository takes in nowhere (_tools/public-guard.mjs). The app's copy holds every text
as its author wrote it.

Which libraries: `cargo tree` for locust-native with the shipped features, normal dependencies only, on both Mac
targets (the app's copy: the one it was built for), or the Windows x64 MSVC target. Not `cargo metadata`'s own graph: that joins the features of build-time and test dependencies to the app's, and
so names libraries the app does not link. What each one is (licence, version, source folder) is from `cargo metadata`.
Procedural macros run in the compiler and are left out, with everything only they use.

Every text is copied from the library's own source folder on this machine; none is written here. A library with no text,
or with a licence that is not on the permissive list below, is listed first, for a person to look at. Nothing is fetched:
the libraries must already be on this machine, as they are after a build.
"""
import hashlib
import json
import os
import platform
import re
import subprocess
import sys

NATIVE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPO = os.path.dirname(os.path.dirname(NATIVE))
NAME = "THIRD_PARTY_NOTICES_RUST.md"
WINDOWS_NAME = "THIRD_PARTY_NOTICES_RUST_WINDOWS.md"
TARGETS = {"aarch64-apple-darwin": "Apple silicon", "x86_64-apple-darwin": "Intel"}
WINDOWS_TARGETS = {"x86_64-pc-windows-msvc": "Windows x64"}
OURS = {"locust-native", "locust-core"}
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"
# Where crates.io serves a library's published source from: `dl` in its index's config.json, then cargo's own path.
CRATES_IO_SOURCE = "https://static.crates.io/crates/{name}/{version}/download"

PERMISSIVE = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "BlueOak-1.0.0", "CC0-1.0", "CDLA-Permissive-2.0",
    "ISC", "MIT", "MIT-0", "Unicode-3.0", "Unicode-DFS-2016", "Unlicense", "Zlib",
}
LICENCE_FILE = re.compile(r"licen[sc]e|copying|copyright|notice|(^|[-_.])ofl([-_.]|$)", re.I)
# Words a licence's own text has. A file with none of them only names a licence ("MIT OR Apache-2.0", an address).
TERMS = re.compile(
    r"permission is (hereby )?granted|permission to use, copy|redistribution and use|terms and conditions for use"
    r"|freely, subject to the following|this is free and unencumbered|statement of purpose|1\. definitions"
    r"|community data license|sil open font license version", re.I)
TEXT_ENDINGS = {"", ".txt", ".md", ".markdown", ".rst", ".apache", ".mit", ".bsd"}
NOT_SHIPPED = {".git", "target", "tests", "test", "benches", "examples", "fuzz"}


def cargo(*args):
    done = subprocess.run(["cargo", *args, "--offline", "--locked"], cwd=NATIVE, capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"rust-notices.py: cargo {args[0]} failed:\n{done.stderr}")
    return done.stdout


def linked(targets):
    """{(name, version): the targets it is linked on}"""
    found = {}
    for target in targets:
        tree = cargo("tree", "-p", "locust-native", "-e", "normal,no-proc-macro", "--target", target, "--prefix", "none", "-f", "{p}")
        for line in tree.splitlines():
            if line.strip():
                name, version = line.split()[:2]
                found.setdefault((name, version.removeprefix("v")), set()).add(target)
    return found


def packages(targets):
    found = {}
    for target in targets:
        for p in json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))["packages"]:
            found[(p["name"], p["version"])] = p
    return found


def lock_mark():
    """Cargo.lock without Locust's own two entries, so a release's version bump alone does not make the file stale."""
    with open(os.path.join(NATIVE, "Cargo.lock"), encoding="utf-8") as f:
        entries = f.read().split("[[package]]")[1:]
    kept = [e.strip() for e in entries if re.search(r'^name = "([^"]+)"', e, re.M).group(1) not in OURS]
    return hashlib.sha256("\n\n".join(kept).encode()).hexdigest()


def is_permissive(expression):
    """Whether an SPDX expression can be met with permissive licences alone: one side of an OR, every side of an AND."""
    words = re.findall(r"\(|\)|[^\s()]+", (expression or "").replace("/", " OR "))

    def either():
        ok = both()
        while words and words[0] == "OR":
            words.pop(0)
            ok = both() or ok
        return ok

    def both():
        ok = one()
        while words and words[0] == "AND":
            words.pop(0)
            ok = one() and ok
        return ok

    def one():
        if not words:
            return False
        word = words.pop(0)
        if word == "(":
            ok = either()
            if words:
                words.pop(0)
            return ok
        if words and words[0] == "WITH":
            word = f"{word} WITH {words[1]}"
            del words[:2]
            return word == "Apache-2.0 WITH LLVM-exception"
        return word in PERMISSIVE

    ok = either()
    return ok and not words


def licence_files(folder, deep):
    found = []
    for at, folders, files in os.walk(folder):
        folders[:] = sorted(d for d in folders if deep and d not in NOT_SHIPPED)
        found += [os.path.join(at, f) for f in files if LICENCE_FILE.search(f) and os.path.splitext(f)[1].lower() in TEXT_ENDINGS]
    return sorted(os.path.relpath(f, folder).replace(os.sep, "/") for f in found)


def workspace_root(folder):
    """The top of the repository a vendored or git library is one folder of; None for a library that stands alone."""
    while True:
        parent = os.path.dirname(folder)
        # On Windows dirname("C:\\") is itself, not "/".
        if parent == folder or parent == REPO:
            return None
        folder = parent
        manifest = os.path.join(folder, "Cargo.toml")
        if os.path.isfile(manifest) and "[workspace" in open(manifest, encoding="utf-8").read():
            return folder


def read(path):
    with open(path, "rb") as f:
        raw = f.read()
    try:
        return raw.decode("utf-8-sig")
    except UnicodeDecodeError:
        return raw.decode("latin-1")


def holds_terms(path):
    return TERMS.search(" ".join(read(path).split())) is not None


def source_of(package):
    """One sentence on where the source of a library under a licence that asks for it (the MPL, 3.2) is to be had."""
    if package["source"] == CRATES_IO:
        address = CRATES_IO_SOURCE.format(name=package["name"], version=package["version"])
        return f"Locust uses it as published, unchanged, and its source is at {address}"
    return (f"LOOK AT THIS: it is not crates.io's published copy (it is from {package['source'] or 'a folder of this repository'}), "
            "so any file changed in it has to be offered too")


class Texts:
    """Each different text once, named by its content, so one more library does not renumber the rest."""

    def __init__(self):
        self.kept = {}

    def add(self, path, user):
        return self.add_text(read(path), user)

    def add_text(self, text, user):
        text = "\n".join(line.rstrip() for line in text.replace("\r\n", "\n").replace("\f", "\n").split("\n")).strip("\n")
        if not text.strip():
            return None
        mark = "text-" + hashlib.sha256(" ".join(text.split()).encode()).hexdigest()[:10]
        users = self.kept.setdefault(mark, (text, []))[1]
        if user not in users:
            users.append(user)
        return mark


def fenced(text):
    longest = max((len(run) for run in re.findall(r"`+", text)), default=0)
    fence = "`" * max(3, longest + 1)
    return f"{fence}text\n{text}\n{fence}"


def build(with_texts, windows=False):
    # Mac bundle keeps exactly its existing target choice. The Windows
    # list is separate so a Mac does not need Windows-only crate sources.
    here = "aarch64-apple-darwin" if platform.machine() == "arm64" else "x86_64-apple-darwin"
    target_names = WINDOWS_TARGETS if windows else TARGETS
    targets = list(WINDOWS_TARGETS) if windows else ([here] if with_texts else list(TARGETS))
    platform_name = "Windows x64" if windows else "Mac"
    on, known, texts = linked(targets), packages(targets), Texts()
    rows, no_text, not_permissive, from_root = [], [], [], []
    libraries = sorted((key for key in on if key[0] not in OURS), key=lambda k: (k[0].lower(), k[1]))
    for key in libraries:
        p, who = known[key], f"{key[0]} {key[1]}"
        folder, licence = os.path.dirname(p["manifest_path"]), p["license"] or "not stated"
        if not os.path.isdir(folder):
            sys.exit(f"rust-notices.py: the source of {who} is not on this machine; build once, then run this again")
        found = [(f, os.path.join(folder, f)) for f in licence_files(folder, deep=True)]
        if p["license_file"] and p["license_file"] not in [f for f, _ in found]:
            found.append((os.path.basename(p["license_file"]), os.path.join(folder, p["license_file"])))
        own = any("/" not in f and holds_terms(path) for f, path in found)
        inside = [f for f, _ in found]
        # A library that is one folder of a larger repository (Rune's) has its licence at that repository's top.
        root = None if own or (p["source"] or "").startswith("registry+") else workspace_root(folder)
        if root and (top := licence_files(root, deep=False)):
            found = [(f"{f} of its repository", os.path.join(root, f)) for f in top] + found
            from_root.append(who)
            own = True
        held = [f"{label} ({mark})" for label, path in found if (mark := texts.add(path, who))]
        # libsqlite3-sys's MIT licence is for the Rust wrapper. SQLite's
        # bundled amalgamation carries its own public-domain notice in
        # sqlite3.h, not a file named LICENSE. Include that exact portion
        # of its published header as well, never the entire C API.
        if windows and key[0] == "libsqlite3-sys":
            header = read(os.path.join(folder, "sqlite3", "sqlite3.h"))
            version = re.search(r'^#define SQLITE_VERSION\s+"([^"]+)"', header, re.M)
            blessing = re.search(r"^/\*\n(.*?The author disclaims copyright.*?)(?=^\*{10,})", header, re.M | re.S)
            if not version or not blessing:
                sys.exit("rust-notices.py: SQLite's bundled version or public-domain notice could not be found")
            sqlite_name = f"SQLite {version.group(1)} (bundled, public domain)"
            mark = texts.add_text(blessing.group(1), sqlite_name)
            held.append(f"sqlite3/sqlite3.h: {sqlite_name} ({mark})")
        only = "" if len(on[key]) == len(targets) else f" ({', '.join(target_names[t] for t in sorted(on[key]))} only)"
        name = f"[{key[0]}]({p['repository']})" if p["repository"] else key[0]
        rows.append(f"| {name}{only} | {key[1]} | {licence} | {', '.join(held) or 'none'} |")
        if not own:
            named = [f for f in inside if "/" not in f]
            note = f"; its {', '.join(named)} only names the licence" if named else ""
            note += f"; its folder holds only {', '.join(inside)}, for a part of it" if inside and not named else ""
            no_text.append(f"- {who}, {licence}{note}")
        if not is_permissive(p["license"]):
            not_permissive.append(f"- {who}, {licence}. {source_of(p)}")

    fonts, folder = [], os.path.join(NATIVE, "assets/fonts")
    for f in licence_files(folder, deep=False):
        fonts.append(f"- {f} ({texts.add(os.path.join(folder, f), 'the fonts in apps/native/assets/fonts')})")
    faces = ", ".join(f"`{f}`" for f in sorted(os.listdir(folder)) if f.lower().endswith((".ttf", ".otf")))

    out = [
        f"# Third-party notices: the Rust libraries in the {platform_name} app",
        "Written by `apps/native/scripts/rust-notices.py`; do not edit it by hand. Run the script again when\n"
        "`apps/native/Cargo.lock` changes. The copy inside the app holds every licence text in full, after this list,\n"
        "under the name in brackets here (`text-...`).",
        f"Cargo.lock, without Locust's own entries: `{lock_mark()}`",
        f"The {len(libraries)} libraries below are compiled into Locust for {'Windows x64' if windows else 'the Mac'}. Each licence is the one the library's\n"
        "own manifest names, and each text is the one in its own source folder. Rust's standard library is compiled in\n"
        "too. It is not one of cargo's packages, so it is not listed here: the notices it comes with are beside this list in\n"
        "the app, in `COPYRIGHT-library.html`.",
        f"## No licence text in the library's folder ({len(no_text)})",
        "These name their licence and carry no text of it.",
        "\n".join(no_text) or "None.",
        f"## Not a permissive licence, or not known ({len(not_permissive)})",
        "The Mozilla Public License 2.0 (MPL-2.0) asks that whoever gets the app is told how to get the source of the files\n"
        "under it. Each address is of the exact version compiled in, as an archive (.tar.gz).",
        "\n".join(not_permissive) or "None.",
        "## Libraries",
        "| Library | Version | Licence | Texts |\n|---|---|---|---|\n" + "\n".join(rows),
        "## Text from the top of the library's repository",
        "These are folders of a larger repository. Their own folder holds no licence of its own; the text is the\nrepository's.",
        "\n".join(f"- {who}" for who in from_root) or "None.",
        "## Fonts",
        f"Compiled in from `apps/native/assets/fonts`: {faces}. Their licences:",
        "\n".join(fonts),
        "Fonts a library brings (Rune's, KaTeX's) are under that library above.",
    ]
    if with_texts:
        out.append("## Licence texts")
        for mark, (text, users) in sorted(texts.kept.items()):
            out += [f"### {mark}", f"For {', '.join(users)}.", fenced(text)]
    written = "\n\n".join(out) + "\n"
    for private in {os.path.expanduser("~"), REPO}:
        if private in written:
            sys.exit(f"rust-notices.py: a path on this machine ({private}) got into the notices; nothing was written")
    return written, len(libraries), len(no_text), len(not_permissive)


def main(args):
    windows = bool(args and args[0] in {"--windows", "--windows-check", "--windows-app"})
    app = args[1] if len(args) == 2 and args[0] in {"--app", "--windows-app"} else None
    check = args in (["--check"], ["--windows-check"])
    name = WINDOWS_NAME if windows else NAME
    out = os.path.join(REPO, name)
    if args and args != ["--windows"] and not check and not app:
        sys.exit("rust-notices.py: use --check, --app <file>, --windows, --windows-check, --windows-app <file>, or nothing")
    if check:
        again = "run apps/native/scripts/rust-notices.py and commit what it writes"
        if windows:
            again = "run apps/native/scripts/rust-notices.py --windows and commit what it writes"
        if not os.path.isfile(out):
            sys.exit(f"rust-notices.py: there is no {name}; {again}")
        with open(out, encoding="utf-8", newline="") as f:
            have = f.read()
        if f"`{lock_mark()}`" not in have:
            sys.exit(f"rust-notices.py: Cargo.lock has moved on since {name} was written; {again}")
    written, libraries, no_text, not_permissive = build(with_texts=app is not None, windows=windows)
    if check and written != have:
        sys.exit(f"rust-notices.py: {name} is not what these libraries' own files say now; {again}")
    if not check:
        with open(app or out, "w", encoding="utf-8", newline="") as f:
            f.write(written)
    print(f"{name}: {libraries} libraries, {no_text} with no licence text, {not_permissive} not permissive or not known")


if __name__ == "__main__":
    main(sys.argv[1:])

# Break checks for a cloud machine. Usage, from apps/native:
#   python3 -u ../../.breaks/breaks.py . ../../.breaks/<file>.entries locust-core|locust-native
# Entry format: path|||old ==> new (old may span lines; an entry starts on a line beginning core/, src/, tests/ or ../).
# A clean whole-package run comes first; tests failing there never count as a catch. Each break runs the broken file's
# own tests first (name filter = the file's stem), and the whole package only when those miss it.
# Statuses: KILLED (near tests caught it) | WHOLE (only the whole package caught it: read the names by hand) |
# SURVIVED | BASEFAIL (only already-failing tests failed = not caught) | BUILD (build error) | TIMEOUT | NOTRUN | MISSING.
import os, re, signal, subprocess, pathlib, sys

def stem(path):
    s = pathlib.Path(path).stem
    return s[:-6] if s.endswith("_tests") else s

def cargo(root, pkg, limit, filters):
    cmd = ["cargo", "test", "-p", pkg, "--no-fail-fast"]
    if pkg == "locust-native":
        cmd += ["--features", "locust-native/tooling"]
    if filters:
        cmd += ["--"] + filters
    child = subprocess.Popen(cmd, cwd=root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, start_new_session=True)
    try:
        out, _ = child.communicate(timeout=limit)
        return child.returncode, out
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL); child.wait()
        return None, ""

def failed(out):
    return re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M) or re.findall(r"^\s*(\S+) --- FAILED", out, re.M)

def run(root, entries_file, pkg, limit=5400):
    root = pathlib.Path(root)
    here = pathlib.Path(__file__).parent
    flaky = [l.strip() for l in open(here / "flaky-tests.txt") if l.strip()]
    entries = re.split(r"\n(?=core/|src/|tests/|\.\./)", open(entries_file).read().strip())
    code, out = cargo(root, pkg, limit, None)
    if code is None: print("BASELINE TIMEOUT", flush=True); sys.exit(3)
    base = set(failed(out))
    if code and not base: print("BASELINE DID NOT BUILD OR RUN: " + out.strip()[-600:].replace("\n", " "), flush=True); sys.exit(3)
    print("BASELINE", "clean" if not base else "%d already failing (never a catch): %s" % (len(base), ", ".join(sorted(base))), flush=True)
    bad = lambda t: t in base or any(t.endswith(f) for f in flaky)
    for e in entries:
        path, rest = e.split("|||", 1)
        old, new = rest.split(" ==> ", 1) if " ==> " in rest else rest.split(" ==>", 1)
        f = root / path; orig = f.read_text(); label = old.strip()[:60].replace("\n", " ")
        if orig.count(old) != 1:
            print("MISSING ", path, label, "(old text appears %d times)" % orig.count(old), flush=True); continue
        try:
            f.write_text(orig.replace(old, new, 1))
            code, out = cargo(root, pkg, limit, [stem(path)]); whole = False
            if code == 0:
                code, out = cargo(root, pkg, limit, None); whole = True
            if code is None: print("TIMEOUT ", path, label, flush=True); continue
            fails = failed(out); where = " (whole package)" if whole else ""
            if code and fails and all(bad(t) for t in fails):
                print("BASEFAIL", path, label, "-> NOT CAUGHT: " + ", ".join(fails) + where, flush=True); continue
            fails = [t for t in fails if not bad(t)]
            if code and fails and whole:
                print("WHOLE   ", path, label, "-> " + ", ".join(fails) + where, flush=True); continue
            status = "SURVIVED" if not code else "KILLED  " if fails else "BUILD   " if "error[" in out else "NOTRUN  "
            tail = ("-> " + ", ".join(fails) + where) if fails else ("(build error) " + out[out.find("error["):][:300].replace("\n", " ") if "error[" in out else where or out.strip()[-200:].replace("\n", " "))
            print(status, path, label, tail, flush=True)
        finally:
            f.write_text(orig)

if __name__ == "__main__":
    run(sys.argv[1], sys.argv[2], sys.argv[3] if len(sys.argv) > 3 else "locust-core")

"""Restore only the exact pinned referee dependencies; no installs/scripts.

Requires Python 3, PyYAML, curl, and the original Electron git object.
No registry metadata, floating versions or app manifests are used.
"""
import base64
import concurrent.futures
import hashlib
import io
from pathlib import Path
import subprocess
import sys
import tarfile

import yaml

PIN = "3f8b2e0b2f3c9a0a2500d15667b7afe7d0c53d9f"
SOURCE = "apps/desktop/src/renderer/src/codeColors.ts"

def git_file(path):
    return subprocess.check_output(["git", "show", f"{PIN}:{path}"])

def restore(destination):
    destination = Path(destination).resolve()
    destination.mkdir(parents=True, exist_ok=True)
    lock = yaml.safe_load(git_file("pnpm-lock.yaml"))
    packages, snapshots = lock["packages"], lock["snapshots"]
    resolved = {}
    def visit(name, version):
        if name in resolved:
            if resolved[name] != version:
                raise RuntimeError(f"Multiple versions of {name}; need nested modules")
            return
        resolved[name] = version
        for dep, ver in snapshots[f"{name}@{version}"].get("dependencies", {}).items():
            visit(dep, ver)
    visit("shiki", "4.4.3")
    def get(entry):
        name, version = entry
        integrity = packages[f"{name}@{version}"]["resolution"]["integrity"]
        algo, expected = integrity.split("-", 1)
        archive = subprocess.check_output([
            "curl", "--silent", "--show-error", "--fail", "--max-time", "60",
            f"https://registry.npmjs.org/{name}/-/{name.split('/')[-1]}-{version}.tgz"
        ])
        if hashlib.new(algo, archive).digest() != base64.b64decode(expected):
            raise RuntimeError(f"Integrity mismatch for {name}@{version}")
        target = destination / "node_modules" / name
        target.mkdir(parents=True, exist_ok=True)
        with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
            # All npm files must be ordinary package files; never extract links.
            for member in tar:
                if member.name in {"package", name.split("/")[-1]}:
                    continue
                path = Path(member.name)
                if path.parts[0] not in {"package", name.split("/")[-1]} or path.is_absolute() or ".." in path.parts:
                    raise RuntimeError(f"Unsafe package path for {name}")
                target_path = target.joinpath(*path.parts[1:])
                if member.isdir():
                    target_path.mkdir(parents=True, exist_ok=True)
                elif member.isfile():
                    target_path.parent.mkdir(parents=True, exist_ok=True)
                    target_path.write_bytes(tar.extractfile(member).read())
                else:
                    raise RuntimeError(f"Unexpected archive entry for {name}")
        print(f"Verified {name}@{version}", flush=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(get, sorted(resolved.items())))
    (destination / "codeColors.ts").write_bytes(git_file(SOURCE))

if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: python3 restore_referee.py SCRATCH_DIRECTORY")
    restore(sys.argv[1])

"""Identify the files owned by an extracted desktop release."""

import hashlib
import json
from pathlib import Path
import sys


def inventory(root, version, suffix):
    files = {
        file.relative_to(root).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
        for file in sorted(root.rglob("*"))
        if file.is_file() and file != root / "install-manifest.json"
    }
    return {"version": version, "platform": suffix, "files": files}


if __name__ == "__main__":
    action, path, version, suffix = sys.argv[1:]
    root = Path(path)
    manifest = root / "install-manifest.json"
    data = inventory(root, version, suffix)
    if action == "write":
        manifest.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    elif action != "check" or json.loads(manifest.read_bytes()) != data:
        raise SystemExit(f"Invalid portable package in {root}")

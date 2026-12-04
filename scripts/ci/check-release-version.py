import os
import subprocess
import tomllib
from pathlib import Path


def read_toml(path):
    source_sha = os.environ.get("SOURCE_SHA")
    if source_sha:
        contents = subprocess.check_output(
            ["git", "show", f"{source_sha}:{path.as_posix()}"], text=True
        )
        return tomllib.loads(contents)
    return tomllib.loads(path.read_text())


version = os.environ["RELEASE_VERSION"]
workspace = read_toml(Path("Cargo.toml"))["workspace"]
members = [
    read_toml(Path(path) / "Cargo.toml")["package"]["name"]
    for path in workspace["members"]
]
locked = {
    package["name"]: package["version"]
    for package in read_toml(Path("Cargo.lock"))["package"]
    if "source" not in package
}
if workspace["package"]["version"] != version or any(
    locked.get(name) != version for name in members
):
    raise SystemExit(
        f"Set workspace.package.version to {version}, update Cargo.lock "
        "and merge both into master before releasing."
    )

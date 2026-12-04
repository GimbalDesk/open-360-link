"""Publish verified release downloads or finish an existing GitHub Release."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

MANIFEST = "SHA256SUMS.txt"


def release_info(repo, tag):
    result = subprocess.run(
        [
            "gh",
            "release",
            "view",
            tag,
            "--repo",
            repo,
            "--json",
            "tagName,isDraft,isPrerelease,isImmutable,assets",
        ],
        capture_output=True,
        text=True,
    )
    if result.returncode:
        if result.stderr.strip() == "release not found":
            return None
        raise SystemExit(result.stderr.strip() or "GitHub release lookup failed")
    return json.loads(result.stdout)


def missing_assets(release, tag, checksums):
    if release["tagName"] != tag or release["isPrerelease"]:
        raise SystemExit(f"Expected a stable release for {tag}")
    expected_names = [*checksums, MANIFEST]
    remote = {}
    for asset in release["assets"]:
        name = asset["name"]
        if name in expected_names:
            digest = asset.get("digest") or ""
            if asset["state"] != "uploaded" or not re.fullmatch(
                "sha256:[0-9a-f]{64}", digest
            ):
                raise SystemExit(f"Cannot verify existing release asset: {name}")
            remote[name] = digest.removeprefix("sha256:")

    if MANIFEST in remote:
        # A duplicate build can produce different DMG bytes. Validate the existing
        # published set against its own manifest, including local bytes for any gaps.
        manifest = "".join(
            f"{remote.get(name, digest)}  {name}\n"
            for name, digest in checksums.items()
        )
        if hashlib.sha256(manifest.encode()).hexdigest() != remote[MANIFEST]:
            raise SystemExit(
                f"{tag} has a checksum manifest inconsistent with the release assets"
            )
    else:
        for name, digest in remote.items():
            if digest != checksums[name]:
                raise SystemExit(
                    f"{name} already exists with different bytes. Retry the original upload job."
                )
    missing = [name for name in expected_names if name not in remote]
    if missing and release["isImmutable"]:
        raise SystemExit(
            f"Published release {tag} is immutable and is missing {', '.join(missing)}"
        )
    return missing


def already_complete(repo, tag):
    release = release_info(repo, tag)
    if release is None or release["isDraft"]:
        return False
    names = subprocess.check_output(
        [
            "bash",
            "scripts/ci/generate-release-checksums.sh",
            tag.removeprefix("v"),
            "--list",
        ],
        text=True,
    ).splitlines()
    existing = {asset["name"] for asset in release["assets"]}
    if not existing.issuperset([*names, MANIFEST]):
        if release["isImmutable"]:
            raise SystemExit(
                f"{tag} was published as immutable before all downloads were attached"
            )
        return False
    # All digests come from the release itself. missing_assets verifies the
    # published manifest commits to these exact bytes, in the canonical order.
    return not missing_assets(release, tag, dict.fromkeys(names, ""))


def publish(repo, tag, directory):
    # The preceding verification job establishes file names, order and digests.
    checksums = {}
    for line in (directory / MANIFEST).read_text().splitlines():
        digest, name = line.split("  ", 1)
        checksums[name] = digest
    release = release_info(repo, tag)
    if release is None:
        subprocess.run(
            [
                "gh",
                "release",
                "create",
                tag,
                "--repo",
                repo,
                "--verify-tag",
                "--draft",
                "--title",
                tag,
                "--generate-notes",
            ],
            check=True,
        )
        release = release_info(repo, tag)
    if release is None:
        raise SystemExit(f"Cannot find the new draft for {tag}")

    missing = missing_assets(release, tag, checksums)
    packages = [directory / name for name in missing if name != MANIFEST]
    upload = ["gh", "release", "upload", tag, "--repo", repo]
    if packages:
        subprocess.run([*upload, *packages], check=True)
    if MANIFEST in missing:
        subprocess.run([*upload, directory / MANIFEST], check=True)
    if missing:
        release = release_info(repo, tag)
        if release is None or missing_assets(release, tag, checksums):
            raise SystemExit(f"The upload for {tag} is incomplete")
    if release["isDraft"]:
        subprocess.run(
            ["gh", "release", "edit", tag, "--repo", repo, "--draft=false"], check=True
        )
    print(f"Verified published downloads for {tag}")


if __name__ == "__main__":
    repo, tag = os.environ["GITHUB_REPOSITORY"], os.environ["TAG"]
    if sys.argv[1:] == ["--check-complete"]:
        complete = already_complete(repo, tag)
        with open(os.environ["GITHUB_OUTPUT"], "a") as out:
            print(f"complete={'true' if complete else 'false'}", file=out)
    elif len(sys.argv) == 1:
        publish(repo, tag, Path("release-assets"))
    else:
        raise SystemExit("Usage: publish-release.py [--check-complete]")

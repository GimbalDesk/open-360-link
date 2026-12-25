"""Verify the latest public release, sign both appcasts and advance the feed branch."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from sparkle_update import (
    FEED_BRANCH,
    FEEDS,
    NS,
    PUBLIC_KEY,
    RELEASES,
    REPO,
    ROOT,
    download,
    sign_feed,
    unpack,
)

VERSION = r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}"


def run(*cmd, **kwargs):
    subprocess.run(cmd, check=True, **kwargs)


def output(*cmd, **kwargs):
    return subprocess.check_output(cmd, text=True, **kwargs).strip()


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def latest(tag):
    release = json.loads(output("gh", "api", f"repos/{REPO}/releases/latest"))
    require(
        release["tag_name"] == tag
        and not release["prerelease"]
        and not release["draft"],
        "Only the latest published stable release can advance the feeds.",
    )
    return {asset["name"]: asset for asset in release["assets"]}


def image_name(tag, arch):
    return f"open-360-link-{tag}-macos-{arch}.dmg"


def verify_image(image, arch, version):
    with tempfile.TemporaryDirectory() as mount:
        run(
            "hdiutil",
            "attach",
            "-readonly",
            "-verify",
            "-nobrowse",
            "-mountpoint",
            mount,
            image,
        )
        try:
            app = Path(mount) / "Open 360 Link.app"
            require(
                app.is_dir() and not app.is_symlink(), "Missing application bundle."
            )
            run("codesign", "--verify", "--deep", "--strict", app)
            contents = app / "Contents"
            metadata = plistlib.loads((contents / "Info.plist").read_bytes())
            expected = {
                "CFBundleIdentifier": "org.gimbaldesk.open-360-link",
                "CFBundleVersion": version,
                "CFBundleShortVersionString": version,
                "CFBundleExecutable": "open-360-link-gui",
                "Open360UpdateArch": arch,
                "SUPublicEDKey": PUBLIC_KEY,
                "SUFeedURL": FEEDS[arch],
                "SURequireSignedFeed": True,
                "SUVerifyUpdateBeforeExtraction": True,
            }
            for field, value in expected.items():
                require(
                    metadata.get(field) == value, f"Unexpected {field} in {image.name}"
                )
            for binary in [
                "MacOS/open-360-link-gui",
                "Helpers/Open360Update",
                "Frameworks/Sparkle.framework/Sparkle",
            ]:
                run("lipo", contents / binary, "-verify_arch", arch)
        finally:
            run("hdiutil", "detach", mount)


def prepare(directory, tag):
    run("git", "merge-base", "--is-ancestor", f"refs/tags/{tag}^{{commit}}", "HEAD")
    assets = latest(tag)
    directory.mkdir()
    manifest = "SHA256SUMS.txt"
    names = output(
        "bash", ROOT / "scripts/ci/generate-release-checksums.sh", tag[1:], "--list"
    ).splitlines()
    for name in [*names, manifest]:
        asset = assets.get(name, {})
        require(
            asset.get("state") == "uploaded"
            and re.fullmatch(r"sha256:[0-9a-f]{64}", asset.get("digest") or ""),
            f"Missing or unverified asset {name}",
        )
    expected = "".join(
        f"{assets[name]['digest'][7:]}  {name}\n" for name in names
    ).encode()
    require(
        "sha256:" + hashlib.sha256(expected).hexdigest() == assets[manifest]["digest"],
        "The release checksum manifest is inconsistent.",
    )
    for arch in FEEDS:
        name = image_name(tag, arch)
        image = directory / name
        run(
            "gh",
            "release",
            "download",
            tag,
            "--repo",
            REPO,
            "--pattern",
            name,
            "--dir",
            directory,
        )
        require(
            "sha256:" + hashlib.sha256(image.read_bytes()).hexdigest()
            == assets[name]["digest"],
            f"Checksum mismatch for {name}",
        )
        verify_image(image, arch, tag[1:])
    download(directory / "sparkle.tar.xz")


def verified_key():
    # The release key never goes into argv, git, or an artifact.
    secret = os.environ.pop("OPEN360_SPARKLE_PRIVATE_KEY", "").strip()
    require(secret, "Missing signing key in the sparkle-signing environment.")
    try:
        seed = base64.b64decode(secret, validate=True)
    except ValueError:
        raise SystemExit(
            "Invalid signing key. Copy the full Keychain password including padding."
        ) from None
    require(len(seed) == 32, "Invalid signing key. Expected a Sparkle Ed25519 seed.")
    # PKCS#8 Ed25519 input. Compare the public key before signing either file.
    der = bytes.fromhex("302e020100300506032b657004220420") + seed
    openssl = "openssl"
    if sys.platform == "darwin":
        openssl = Path(output("brew", "--prefix", "openssl@3")) / "bin/openssl"
    public = subprocess.check_output(
        [openssl, "pkey", "-inform", "DER", "-pubout", "-outform", "DER"], input=der
    )
    require(
        public
        == bytes.fromhex("302a300506032b6570032100")
        + base64.b64decode(PUBLIC_KEY, validate=True),
        "The signing key does not match the application public key.",
    )
    return secret


def sign(directory, tag):
    secret = verified_key()
    with tempfile.TemporaryDirectory() as scratch:
        tools = Path(scratch)
        unpack(directory / "sparkle.tar.xz", tools)
        key = tools / "key"
        with key.open("x") as handle:
            key.chmod(0o600)
            handle.write(secret)
        for arch in FEEDS:
            sign_feed(
                tools, key, directory / image_name(tag, arch), directory / f"{arch}.xml"
            )


def publish(directory, tag):
    # Never check out remote files or force-push. A concurrent update must win.
    remote = f"https://github.com/{REPO}.git"
    ref = f"refs/heads/{FEED_BRANCH}"
    with tempfile.TemporaryDirectory() as work:
        git = [
            "git",
            "-C",
            work,
            "-c",
            "credential.helper=",
            "-c",
            "credential.helper=!gh auth git-credential",
        ]
        run(*git, "init", "-q")
        exists = output(*git, "ls-remote", "--heads", remote, ref)
        names = [f"{arch}.xml" for arch in FEEDS]
        if exists:
            run(*git, "fetch", "-q", "--depth=1", remote, ref)
            require(
                set(output(*git, "ls-tree", "--name-only", "FETCH_HEAD").splitlines())
                == set(names),
                "Unexpected files on the feed branch.",
            )
            run(*git, "reset", "--soft", "FETCH_HEAD")
        for arch in FEEDS:
            name = f"{arch}.xml"
            data = (directory / name).read_bytes()
            items = ET.fromstring(data).findall("channel/item")
            image = directory / image_name(tag, arch)
            enclosures = items[0].findall("enclosure") if len(items) == 1 else []
            require(
                len(enclosures) == 1
                and items[0].findtext(f"{{{NS}}}version") == tag[1:]
                and enclosures[0].get("url") == f"{RELEASES}/{tag}/{image.name}"
                and enclosures[0].get("length") == str(image.stat().st_size)
                and enclosures[0].get(f"{{{NS}}}edSignature"),
                f"Unexpected feed for {arch} {tag}.",
            )
            if exists:
                old = subprocess.check_output([*git, "show", f"HEAD:{name}"])
                previous = (
                    ET.fromstring(old).findtext(f"channel/item/{{{NS}}}version") or ""
                )
                require(re.fullmatch(VERSION, previous), "Invalid published version.")
                require(
                    old == data
                    or tuple(map(int, previous.split(".")))
                    < tuple(map(int, tag[1:].split("."))),
                    "Refusing to overwrite an existing version or downgrade.",
                )
            (Path(work) / name).write_bytes(data)
        run(*git, "add", "--", *names)
        if exists and not output(*git, "diff", "--cached", "--name-only"):
            print(f"Feeds for {tag} already match.")
            return
        assets = latest(tag)
        for arch in FEEDS:
            name = image_name(tag, arch)
            require(
                assets[name]["digest"]
                == "sha256:"
                + hashlib.sha256((directory / name).read_bytes()).hexdigest(),
                "Release changed during signing.",
            )
        run(
            *git,
            "-c",
            "user.name=github-actions[bot]",
            "-c",
            "user.email=41898282+github-actions[bot]@users.noreply.github.com",
            "commit",
            "-qm",
            f"Publish signed appcasts for {tag}",
        )
        run(*git, "push", remote, f"HEAD:{ref}")


if __name__ == "__main__":
    commands = {"prepare": prepare, "sign": sign, "publish": publish}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=["check-setup", *commands])
    args = parser.parse_args()
    if args.step == "check-setup":
        require(
            os.environ.get("OPEN360_SPARKLE_ENABLED") == "true",
            "Set the repository Actions variable OPEN360_SPARKLE_ENABLED to true.",
        )
        verified_key()
        print(
            "Signing key matches the application public key. Automatic signing is enabled."
        )
        raise SystemExit(0)
    tag = os.environ["RELEASE_TAG"]
    require(re.fullmatch("v" + VERSION, tag), "Expected a stable vX.Y.Z tag.")
    commands[args.step](Path(os.environ["RUNNER_TEMP"]) / "open360-feeds", tag)

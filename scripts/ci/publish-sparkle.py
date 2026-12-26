"""Verify the latest public release, sign desktop updates and advance the feed branch."""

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


def check_image_feed(data, arch, tag, size):
    items = ET.fromstring(data).findall("channel/item")
    enclosures = items[0].findall("enclosure") if len(items) == 1 else []
    require(
        len(enclosures) == 1
        and items[0].findtext(f"{{{NS}}}version") == tag[1:]
        and enclosures[0].get("url") == f"{RELEASES}/{tag}/{image_name(tag, arch)}"
        and enclosures[0].get("length") == str(size)
        and enclosures[0].get(f"{{{NS}}}edSignature"),
        f"Unexpected feed for {arch} {tag}.",
    )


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


PORTABLE = "portable.json"
SUFFIXES = ("linux-arm64.tar.gz", "linux-x86_64.tar.gz", "windows-x86_64.zip")


def portable_message(tag, assets):
    # Domain separate from Sparkle images and XML. Never sign arbitrary API text.
    lines = ["Open 360 Link portable update v1", tag]
    for suffix in SUFFIXES:
        name = f"open-360-link-{tag}-{suffix}"
        digest = assets.get(name, {}).get("digest") or ""
        require(
            re.fullmatch(r"sha256:[0-9a-f]{64}", digest), f"Invalid digest for {name}"
        )
        lines.append(f"{digest[7:]}  {name}")
    return "\n".join(lines) + "\n"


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
    (directory / "portable.txt").write_bytes(portable_message(tag, assets).encode())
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


def openssl_path():
    if sys.platform == "darwin":
        return Path(output("brew", "--prefix", "openssl@3")) / "bin/openssl"
    return "openssl"


def private_der(secret):
    return bytes.fromhex("302e020100300506032b657004220420") + base64.b64decode(
        secret, validate=True
    )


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
    der = private_der(secret)
    openssl = openssl_path()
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


def portable_signature(message, secret=None, signature=None):
    with tempfile.TemporaryDirectory() as work:
        payload = Path(work) / "message"
        payload.write_bytes(message.encode())
        cmd = [
            openssl_path(),
            "pkeyutl",
            "-rawin",
            "-in",
            payload,
            "-inkey",
            "/dev/stdin",
            "-keyform",
            "DER",
        ]
        if secret is not None:
            signed = subprocess.check_output([*cmd, "-sign"], input=private_der(secret))
            return base64.b64encode(signed).decode()
        sigfile = Path(work) / "signature"
        sigfile.write_bytes(base64.b64decode(signature, validate=True))
        public = bytes.fromhex("302a300506032b6570032100") + base64.b64decode(
            PUBLIC_KEY, validate=True
        )
        verified = subprocess.run(
            [*cmd, "-verify", "-pubin", "-sigfile", sigfile],
            input=public,
            stdout=subprocess.DEVNULL,
        )
        require(verified.returncode == 0, "Invalid portable update signature.")


def sign_portable(directory, tag):
    secret = verified_key()
    message = (directory / "portable.txt").read_bytes().decode()
    pattern = "Open 360 Link portable update v1\n" + re.escape(tag) + "\n"
    for suffix in SUFFIXES:
        pattern += "[0-9a-f]{64}  " + re.escape(f"open-360-link-{tag}-{suffix}") + "\n"
    require(re.fullmatch(pattern, message), "Unexpected portable signing input.")
    signature = portable_signature(message, secret=secret)
    portable_signature(message, signature=signature)
    (directory / PORTABLE).write_text(
        json.dumps(dict(message=message, signature=signature)) + "\n"
    )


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
        legacy = False
        if exists:
            run(*git, "fetch", "-q", "--depth=1", remote, ref)
            tree = set(
                output(*git, "ls-tree", "--name-only", "FETCH_HEAD").splitlines()
            )
            legacy = tree == set(names)
            require(
                legacy or tree == set(names + [PORTABLE]),
                "Unexpected files on the feed branch.",
            )
            run(*git, "reset", "--soft", "FETCH_HEAD")
        for arch in FEEDS:
            name = f"{arch}.xml"
            data = (directory / name).read_bytes()
            image = directory / image_name(tag, arch)
            check_image_feed(data, arch, tag, image.stat().st_size)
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
        data = (directory / PORTABLE).read_bytes()
        feed = json.loads(data)
        assets = latest(tag)
        require(
            feed["message"] == portable_message(tag, assets),
            "Release changed during signing.",
        )
        portable_signature(feed["message"], signature=feed["signature"])
        if exists and not legacy:
            old = subprocess.check_output([*git, "show", f"HEAD:{PORTABLE}"])
            previous = json.loads(old)["message"].splitlines()[1]
            require(
                re.fullmatch("v" + VERSION, previous),
                "Invalid published portable version.",
            )
            require(
                old == data
                or tuple(map(int, previous[1:].split(".")))
                < tuple(map(int, tag[1:].split("."))),
                "Refusing to overwrite an existing version or downgrade.",
            )
        (Path(work) / PORTABLE).write_bytes(data)
        run(*git, "add", "--", *names, PORTABLE)
        if exists and not output(*git, "diff", "--cached", "--name-only"):
            print(f"Feeds for {tag} already match.")
            return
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
            f"Publish signed desktop updates for {tag}",
        )
        run(*git, "push", remote, f"HEAD:{ref}")


def stage_pages():
    # Keep application requests off the GitHub API. Never copy a checkout or
    # serve arbitrary release metadata (notes, URLs, etc.) as website content.
    source = Path("dist/signed-updates")
    files = {}
    for name in [PORTABLE, *(f"{arch}.xml" for arch in FEEDS)]:
        path = source / name
        require(
            path.is_file() and not path.is_symlink() and path.stat().st_size <= 16384,
            f"Invalid update file: {name}",
        )
        files[name] = path.read_bytes()
    feed = json.loads(files[PORTABLE])
    portable_signature(feed["message"], signature=feed["signature"])
    tag = feed["message"].splitlines()[1]
    require(re.fullmatch("v" + VERSION, tag), "Invalid signed tag.")
    # A new release may already be visible while signing is still running.
    # Only advertise the version for which we have a complete set of feeds.
    release = json.loads(output("gh", "api", f"repos/{REPO}/releases/tags/{tag}"))
    require(
        release["tag_name"] == tag
        and not release["draft"]
        and not release["prerelease"],
        "Expected a published stable release.",
    )
    assets = {asset["name"]: asset for asset in release["assets"]}
    require(feed["message"] == portable_message(tag, assets), "Release changed.")
    names = [f"open-360-link-{tag}-{suffix}" for suffix in SUFFIXES]
    for arch in FEEDS:
        name = image_name(tag, arch)
        names.append(name)
        check_image_feed(files[f"{arch}.xml"], arch, tag, assets[name]["size"])
    entries = []
    for name in names:
        asset = assets[name]
        require(asset["state"] == "uploaded" and asset["size"] > 0, f"Missing {name}")
        entries.append(dict(name=name, state="uploaded", size=asset["size"]))
    index = dict(tag_name=tag, prerelease=False, draft=False, assets=entries)
    site = Path("dist/pages/updates")
    (site / tag).mkdir(parents=True)
    for name, data in files.items():
        # Copy signed bytes verbatim. Versioned paths avoid a cached older feed.
        (site / tag / name).write_bytes(data)
    (site / "latest.json").write_text(json.dumps(index) + "\n")


if __name__ == "__main__":
    commands = {
        "prepare": prepare,
        "sign": sign,
        "sign-portable": sign_portable,
        "publish": publish,
    }
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=["check-setup", "stage-pages", *commands])
    args = parser.parse_args()
    if args.step == "stage-pages":
        stage_pages()
        raise SystemExit(0)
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

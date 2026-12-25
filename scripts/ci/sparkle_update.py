"""Package an opt-in Sparkle installation or sign an architecture-specific feed."""

import argparse
import base64
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.parse import urlparse
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]
TOOLS_URL = "https://github.com/sparkle-project/Sparkle/releases/download/2.11.1/Sparkle-2.11.1.tar.xz"
SHA = "d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98"
NS = "http://www.andymatuschak.org/xml-namespaces/sparkle"
REPO = "GimbalDesk/open-360-link"
RELEASES = f"https://github.com/{REPO}/releases/download"
FEED_BRANCH = "update-feeds"
FEEDS = {
    arch: f"https://raw.githubusercontent.com/{REPO}/{FEED_BRANCH}/{arch}.xml"
    for arch in ("arm64", "x86_64")
}
PUBLIC_KEY = Path(__file__).with_name("sparkle-public-key.txt").read_text().strip()


def download(archive):
    subprocess.run(
        [
            "curl",
            "-q",
            "--proto",
            "=https",
            "--location",
            "--fail",
            "--retry",
            "2",
            "--max-time",
            "120",
            "-o",
            archive,
            TOOLS_URL,
        ],
        check=True,
    )


def unpack(archive, directory):
    if hashlib.sha256(Path(archive).read_bytes()).hexdigest() != SHA:
        raise ValueError("Expected the official Sparkle 2.11.1 release archive")
    subprocess.run(["tar", "-xf", archive, "-C", directory], check=True)
    subprocess.run(
        [
            "codesign",
            "--verify",
            "--deep",
            "--strict",
            Path(directory) / "Sparkle.framework",
        ],
        check=True,
    )


def embed(contents, metadata, arch, archive, key, feed):
    url = urlparse(feed)
    if url.scheme != "https" or not url.hostname or url.username or url.password:
        raise ValueError("Expected an HTTPS appcast URL without credentials")
    if len(base64.b64decode(key, validate=True)) != 32:
        raise ValueError("Expected a base64-encoded Sparkle public key")
    with tempfile.TemporaryDirectory() as work:
        unpack(archive, work)
        frameworks = contents / "Frameworks"
        helpers = contents / "Helpers"
        helpers.mkdir()
        framework = frameworks / "Sparkle.framework"
        subprocess.run(
            ["ditto", "--arch", arch, Path(work) / "Sparkle.framework", framework],
            check=True,
        )
        shutil.copy2(
            Path(work) / "LICENSE", contents / "Resources" / "Sparkle-LICENSE.txt"
        )
        binary = helpers / "Open360Update"
        subprocess.run(
            [
                "xcrun",
                "clang",
                "-arch",
                arch,
                "-mmacosx-version-min=12.0",
                "-Os",
                "-fobjc-arc",
                "-fblocks",
                "-F",
                work,
                "-framework",
                "AppKit",
                "-framework",
                "Sparkle",
                "-Wl,-rpath,@executable_path/../Frameworks",
                ROOT / "crates/open-360-link-gui/src/updates/sparkle.m",
                ROOT / "crates/open-360-link-gui/src/updates/progress.m",
                "-o",
                binary,
            ],
            check=True,
        )
        subprocess.run(["codesign", "--force", "--sign", "-", binary], check=True)
        subprocess.run(
            ["codesign", "--verify", "--deep", "--strict", framework], check=True
        )
    metadata.update(
        SUPublicEDKey=key,
        SUFeedURL=feed,
        SURequireSignedFeed=True,
        SUVerifyUpdateBeforeExtraction=True,
        SUEnableAutomaticChecks=False,
        SUAutomaticallyUpdate=False,
        SUSendProfileInfo=False,
        Open360UpdateArch=arch,
    )


def sign_feed(tools, key, image, output):
    match = re.fullmatch(
        r"open-360-link-v((?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2})-macos-(arm64|x86_64)\.dmg",
        image.name,
    )
    if not match or not image.stat().st_size or output.suffix != ".xml":
        raise ValueError("Expected a release DMG and XML output")
    version = match[1]
    signer = [tools / "bin/sign_update", "--ed-key-file", key]
    signature = subprocess.check_output([*signer, "-p", image], text=True).strip()
    if len(base64.b64decode(signature, validate=True)) != 64:
        raise ValueError("Invalid archive signature")
    ET.register_namespace("sparkle", NS)
    root = ET.Element("rss", version="2.0")
    channel = ET.SubElement(root, "channel")
    ET.SubElement(channel, "title").text = "Open 360 Link"
    item = ET.SubElement(channel, "item")
    ET.SubElement(item, "title").text = f"Open 360 Link {version}"
    ET.SubElement(item, f"{{{NS}}}version").text = version
    enclosure = ET.SubElement(
        item,
        "enclosure",
        url=f"{RELEASES}/v{version}/{image.name}",
        length=str(image.stat().st_size),
        type="application/octet-stream",
    )
    enclosure.set(f"{{{NS}}}edSignature", signature)
    ET.indent(root)
    with tempfile.TemporaryDirectory(dir=output.parent) as stage:
        xml = Path(stage) / "feed.xml"
        ET.ElementTree(root).write(xml, encoding="utf-8", xml_declaration=True)
        subprocess.run([*signer, xml], check=True)
        subprocess.run([*signer, "--verify", xml], check=True)
        subprocess.run([*signer, "--verify", image, signature], check=True)
        xml.replace(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--key-file", required=True, type=Path)
    parser.add_argument("image", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        unpack(args.archive, work)
        sign_feed(Path(work), args.key_file, args.image, args.output)

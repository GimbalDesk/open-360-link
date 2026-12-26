"""Install a signed local DMG into a disposable Mac bundle. No real camera or keychain."""

import argparse
import base64
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import xml.etree.ElementTree as ET

from sparkle_update import ROOT, RELEASES, unpack, sign_feed


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def test(root, archive):
    arch = platform.machine()
    tools = root / "tools"
    tools.mkdir()
    unpack(archive, tools)
    key = root / "seed"
    seed = subprocess.check_output(
        ["openssl", "genpkey", "-algorithm", "ED25519", "-outform", "DER"]
    )
    key.write_bytes(base64.b64encode(seed[-32:]))
    pub = base64.b64encode(
        subprocess.check_output(
            ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
            input=seed,
        )[-32:]
    ).decode()
    stub = root / "fixture"
    source = root / "fixture.c"
    source.write_text(
        '#include <stdio.h>\nint main(void){fclose(fopen("'
        + str(root / "opened")
        + '","w"));}\n'
    )
    run("clang", source, "-o", stub)
    app = root / "current" / "Open 360 Link.app"
    run(
        sys.executable,
        "-B",
        ROOT / "scripts/ci/build-macos-app.py",
        "--prebuilt",
        stub,
        "1.3.0",
        "--output",
        app,
        "--sparkle-archive",
        archive,
        "--sparkle-public-key",
        pub,
        "--sparkle-feed",
        "https://example.invalid/feed.xml",
    )
    web = root / "web"
    web.mkdir()
    requests = []
    limited = set()
    stalled = set()

    class FeedHandler(SimpleHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path in stalled:
                time.sleep(20)
                return
            if self.path in limited:
                self.send_error(429)
                return
            if self.path.startswith("/updates/"):
                self.path = "/feed.xml"
            super().do_GET()

    service = ThreadingHTTPServer(
        ("127.0.0.1", 0), partial(FeedHandler, directory=str(web))
    )
    threading.Thread(target=service.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{service.server_port}"
    info = app / "Contents/Info.plist"
    metadata = plistlib.loads(info.read_bytes())
    metadata.update(
        CFBundleIdentifier="org.gimbaldesk.open-360-link.test-" + uuid.uuid4().hex,
        SUFeedURL=f"{url}/feed.xml",
    )
    info.write_bytes(plistlib.dumps(metadata))
    helper = app / "Contents/Helpers/Open360Update"
    run(
        "clang",
        "-mmacosx-version-min=12.0",
        "-Os",
        "-fobjc-arc",
        "-fblocks",
        "-DOPEN360_LOCAL_TEST",
        "-F",
        tools,
        "-framework",
        "AppKit",
        "-framework",
        "Sparkle",
        "-Wl,-rpath,@executable_path/../Frameworks",
        ROOT / "crates/open-360-link-gui/src/updates/sparkle.m",
        ROOT / "crates/open-360-link-gui/src/updates/progress.m",
        "-o",
        helper,
    )
    run("codesign", "-f", "-s", "-", helper)
    run("codesign", "-f", "-s", "-", app)
    payload = root / "payload"
    new = payload / app.name
    shutil.copytree(app, new, symlinks=True)
    metadata.update(CFBundleShortVersionString="1.4.0", CFBundleVersion="1.4.0")
    (new / "Contents/Info.plist").write_bytes(plistlib.dumps(metadata))
    run("codesign", "-f", "-s", "-", new)
    dmg = web / f"open-360-link-v1.4.0-macos-{arch}.dmg"
    run(
        "hdiutil",
        "create",
        "-quiet",
        "-fs",
        "HFS+",
        "-format",
        "ULMO" if arch == "arm64" else "ULFO",
        "-srcfolder",
        payload,
        dmg,
    )
    feed = web / "feed.xml"
    sign_feed(tools, key, dmg, feed)
    # Regenerate the signature after changing only the download origin for loopback.
    tree = ET.parse(feed)
    enclosure = tree.find("channel/item/enclosure")
    assert enclosure.get("url") == f"{RELEASES}/v1.4.0/{dmg.name}"
    enclosure.set("url", f"{url}/{dmg.name}")
    tree.write(feed, encoding="utf-8", xml_declaration=True)
    run(tools / "bin/sign_update", "--ed-key-file", key, feed)

    def install(expected, outcome, mode="quit"):
        requests.clear()
        success = outcome == "installed"
        with (root / "guard").open("w+") as lock:
            result = subprocess.run(
                [helper, "0", expected, mode], stdin=lock, timeout=60
            )
        version = plistlib.loads(info.read_bytes())["CFBundleVersion"]
        print(
            "Requested",
            expected,
            mode,
            "exit",
            result.returncode,
            "installed",
            version,
            flush=True,
        )
        assert version == ("1.4.0" if success else "1.3.0")
        assert (result.returncode == 0) == success
        assert (root / "guard").read_text() == outcome, (root / "guard").read_text()
        marker = root / "opened"
        if mode == "restart":
            for _ in range(100):
                if marker.exists():
                    break
                time.sleep(0.1)
            assert marker.exists(), "Application did not reopen"
            marker.unlink()
        else:
            time.sleep(0.4)
            assert not marker.exists()
        run("codesign", "--verify", "--strict", "--deep", app)

    primary = f"/updates/v1.4.0/{arch}.xml"
    limited.update([primary, "/feed.xml"])
    install("1.4.0", "limited", mode="restart")
    assert requests == [primary, "/feed.xml"], requests
    limited.remove(primary)
    stalled.add(primary)
    install("1.4.0", "limited")
    assert requests == [primary, "/feed.xml"], requests
    limited.clear()
    stalled.clear()
    install("1.5.0", "release", mode="restart")
    good_feed = feed.read_bytes()
    feed.write_bytes(good_feed.replace(b"Link 1.4.0", b"Link 1.4.1"))
    install("1.4.0", "signature")
    assert requests == [primary], requests
    feed.write_bytes(good_feed)
    with dmg.open("r+b") as f:
        first = f.read(1)
        f.seek(0)
        f.write(bytes([first[0] ^ 1]))
    install("1.4.0", "signature")
    with dmg.open("r+b") as f:
        f.write(first)
    # The prior failed installer exits independently of the driver.
    time.sleep(2)
    original = root / "original"
    shutil.copytree(app, original, symlinks=True)
    install("1.4.0", "installed")
    assert requests == [primary, f"/{dmg.name}"], requests
    app.rename(root / "updated")
    original.rename(app)
    time.sleep(2)
    limited.add(primary)
    install("1.4.0", "installed", mode="restart")
    assert requests == [primary, "/feed.xml", f"/{dmg.name}"], requests
    service.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        test(Path(work).resolve(), args.archive.resolve())

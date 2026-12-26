"""Exercise the publication CLI with local release metadata and file-only Git."""

import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "publish-sparkle.py"
REPO = "https://github.com/GimbalDesk/open-360-link"
BRANCH = "refs/heads/update-feeds"


class SparkleSetup(unittest.TestCase):
    def test_check_setup_confirms_the_secret_without_a_release_or_key_output(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            for name in (SCRIPT.name, "sparkle_update.py"):
                shutil.copy(SCRIPT.with_name(name), root)
            # Use a disposable identity. Never access the developer's Keychain.
            der = subprocess.check_output(
                ["openssl", "genpkey", "-algorithm", "ED25519", "-outform", "DER"]
            )
            public = subprocess.check_output(
                ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
                input=der,
            )
            (root / "sparkle-public-key.txt").write_bytes(
                base64.b64encode(public[-32:])
            )
            secret = base64.b64encode(der[-32:]).decode()
            before = set(root.iterdir())
            for enabled, value, message in [
                ("", secret, "OPEN360_SPARKLE_ENABLED"),
                ("true", "", "Missing signing key"),
                ("true", secret.rstrip("="), "Invalid signing key"),
                ("true", base64.b64encode(public[-32:]).decode(), "does not match"),
                ("true", secret, None),
            ]:
                with self.subTest(expected=message):
                    result = subprocess.run(
                        [sys.executable, "-B", root / SCRIPT.name, "check-setup"],
                        cwd=root,
                        env=dict(
                            PATH=os.environ["PATH"],
                            HOME=work,
                            OPEN360_SPARKLE_ENABLED=enabled,
                            OPEN360_SPARKLE_PRIVATE_KEY=value,
                        ),
                        text=True,
                        capture_output=True,
                    )
                    self.assertNotIn(secret.rstrip("="), result.stdout + result.stderr)
                    if message:
                        self.assertNotEqual(result.returncode, 0)
                        self.assertIn(message, result.stderr)
                    else:
                        self.assertEqual(result.returncode, 0, result.stderr)
                        self.assertIn("Signing key matches", result.stdout)
                    self.assertEqual(set(root.iterdir()), before)


class SparklePublication(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.directory = self.root / "open360-feeds"
        self.directory.mkdir()
        self.script = self.root / SCRIPT.name
        for name in (SCRIPT.name, "sparkle_update.py"):
            shutil.copy(SCRIPT.with_name(name), self.root)
        der = subprocess.check_output(
            ["openssl", "genpkey", "-algorithm", "ED25519", "-outform", "DER"]
        )
        self.seed = base64.b64encode(der[-32:]).decode()
        public = subprocess.check_output(
            ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"],
            input=der,
        )
        (self.root / "sparkle-public-key.txt").write_bytes(
            base64.b64encode(public[-32:])
        )
        self.origin = self.root / "origin.git"
        self.env = dict(
            PATH=os.pathsep.join([str(self.root), os.environ["PATH"]]),
            HOME=str(self.root),
            RUNNER_TEMP=str(self.root),
            GIT_CONFIG_NOSYSTEM="1",
            GIT_ALLOW_PROTOCOL="file",
            GIT_TERMINAL_PROMPT="0",
        )
        self.git("init", "--bare", "-q", self.origin)
        self.git(
            "config", "--global", f"url.{self.origin.as_uri()}.insteadOf", REPO + ".git"
        )
        gh = self.root / "gh"
        gh.write_text(
            "#!/bin/sh\nset -eu\n"
            'case "$*" in "api repos/GimbalDesk/open-360-link/releases/latest"|"api repos/GimbalDesk/open-360-link/releases/tags/$RELEASE_TAG") ;; *) exit 1 ;; esac\n'
            'cat "$RUNNER_TEMP/release.json"\n'
        )
        gh.chmod(0o700)

    def git(self, *args):
        return subprocess.check_output(
            ["git", *args], env=self.env, cwd=self.root, text=True
        ).strip()

    def stage(self, version):
        tag = f"v{version}"
        self.env["RELEASE_TAG"] = tag
        assets = []
        for arch in ("arm64", "x86_64"):
            name = f"open-360-link-{tag}-macos-{arch}.dmg"
            content = name.encode()
            (self.directory / name).write_bytes(content)
            assets.append(
                {
                    "name": name,
                    "state": "uploaded",
                    "size": len(content),
                    "digest": "sha256:" + hashlib.sha256(content).hexdigest(),
                }
            )
            (self.directory / f"{arch}.xml").write_text(
                '<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle"><channel><item>'
                f"<sparkle:version>{version}</sparkle:version>"
                f'<enclosure url="{REPO}/releases/download/{tag}/{name}" '
                f'length="{len(content)}" sparkle:edSignature="fixture"/>'
                "</item></channel></rss>"
            )
        lines = ["Open 360 Link portable update v1", tag]
        for suffix in (
            "linux-arm64.tar.gz",
            "linux-x86_64.tar.gz",
            "windows-x86_64.zip",
        ):
            name = f"open-360-link-{tag}-{suffix}"
            digest = hashlib.sha256(name.encode()).hexdigest()
            assets.append(
                {
                    "name": name,
                    "digest": "sha256:" + digest,
                    "size": len(name),
                    "state": "uploaded",
                }
            )
            lines.append(f"{digest}  {name}")
        (self.directory / "portable.txt").write_bytes(
            ("\n".join(lines) + "\n").encode()
        )
        subprocess.run(
            [sys.executable, "-B", self.script, "sign-portable"],
            cwd=self.root,
            env=dict(self.env, OPEN360_SPARKLE_PRIVATE_KEY=self.seed),
            check=True,
        )
        (self.root / "release.json").write_text(
            json.dumps(dict(tag_name=tag, prerelease=False, draft=False, assets=assets))
        )

    def publish(self, error=None):
        result = subprocess.run(
            [sys.executable, "-B", self.script, "publish"],
            env=self.env,
            cwd=self.root,
            capture_output=True,
            text=True,
        )
        if error:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(error, result.stderr)
        else:
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_add_portable_manifest_to_an_existing_mac_feed_branch(self):
        self.stage("1.4.1")
        work = self.root / "legacy"
        self.git("init", "-q", work)
        for arch in ("arm64", "x86_64"):
            shutil.copy(self.directory / f"{arch}.xml", work)
        self.git("-C", work, "add", ".")
        self.git(
            "-C",
            work,
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.org",
            "commit",
            "-qm",
            "Existing Mac feeds",
        )
        self.git("-C", work, "push", self.origin, f"HEAD:{BRANCH}")
        self.stage("1.4.2")
        self.publish()
        self.assertEqual(
            self.git("-C", self.origin, "show", f"{BRANCH}:portable.json"),
            (self.directory / "portable.json").read_text().strip(),
        )

    def test_pages_serves_only_matching_signed_packages_and_a_small_index(self):
        self.stage("1.5.0")
        self.publish()
        source = self.root / "dist/signed-updates"
        self.git("clone", "-q", "--branch", "update-feeds", self.origin, source)
        site = self.root / "dist/pages/updates"
        command = [sys.executable, "-B", self.script, "stage-pages"]
        signed = (source / "portable.json").read_bytes()
        (source / "portable.json").write_bytes(signed.replace(b"1.5.0", b"1.5.1"))
        result = subprocess.run(
            command, cwd=self.root, env=self.env, capture_output=True
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(site.exists())
        (source / "portable.json").write_bytes(signed)
        (source / "unexpected.html").write_text("do not publish")
        subprocess.run(command, cwd=self.root, env=self.env, check=True)
        index = json.loads((site / "latest.json").read_bytes())
        self.assertEqual(index["tag_name"], "v1.5.0")
        self.assertEqual(len(index["assets"]), 5)
        self.assertEqual(set(index["assets"][0]), {"name", "state", "size"})
        target = site / "v1.5.0"
        self.assertEqual(
            {p.name for p in target.iterdir()},
            {"arm64.xml", "x86_64.xml", "portable.json"},
        )
        for file in target.iterdir():
            self.assertEqual(file.read_bytes(), (source / file.name).read_bytes())

    def test_feeds_advance_together_and_retries_cannot_change_a_version(self):
        self.stage("1.9.0")
        self.publish()
        self.publish()
        portable = self.directory / "portable.json"
        original = portable.read_bytes()
        feed = json.loads(original)
        feed["signature"] = base64.b64encode(bytes(64)).decode()
        portable.write_text(json.dumps(feed))
        self.publish("Invalid portable update signature")
        portable.write_bytes(original)
        self.stage("1.8.0")
        self.publish("downgrade")
        self.stage("1.9.0")
        image_feed = self.directory / "arm64.xml"
        image_feed.write_text(image_feed.read_text() + "\n")
        self.publish("overwrite")
        self.stage("1.10.0")
        release = self.root / "release.json"
        assets = json.loads(release.read_bytes())
        assets["assets"][-1]["digest"] = "sha256:" + "0" * 64
        release.write_text(json.dumps(assets))
        self.publish("Release changed")
        self.stage("1.10.0")
        (self.directory / "open-360-link-v1.10.0-macos-x86_64.dmg").write_bytes(
            b"X" * len("open-360-link-v1.10.0-macos-x86_64.dmg")
        )
        self.publish("Release changed")
        self.stage("1.10.0")
        image_feed.write_bytes((self.directory / "x86_64.xml").read_bytes())
        self.publish("Unexpected feed")
        self.stage("1.10.0")
        self.env["RELEASE_TAG"] = "v1.10.0-rc.1"
        self.publish("stable vX.Y.Z")
        self.assertEqual(
            self.git("-C", self.origin, "rev-list", "--count", BRANCH), "1"
        )
        self.stage("1.10.0")
        self.publish()
        self.assertEqual(
            self.git("-C", self.origin, "rev-list", "--count", BRANCH), "2"
        )
        self.assertEqual(
            self.git("-C", self.origin, "show", f"{BRANCH}:portable.json"),
            (self.directory / "portable.json").read_text().strip(),
        )
        for arch in ("arm64", "x86_64"):
            self.assertEqual(
                self.git("-C", self.origin, "show", f"{BRANCH}:{arch}.xml"),
                (self.directory / f"{arch}.xml").read_text(),
            )

from contextlib import chdir
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "scripts/ci/publish-release.py"
REPO = "GimbalDesk/open-360-link"
TAG = "v2.10.3"
NOTES = (
    "## What's Changed\n\n* A new feature\n\n**Full Changelog**: https://example.com"
)


class DraftTests(unittest.TestCase):
    def setUp(self):
        self.release = None
        self.edits = 0
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.output = self.directory / "outputs"
        self.enterContext(
            patch.dict(
                os.environ,
                GITHUB_REPOSITORY=REPO,
                TAG=TAG,
                GITHUB_OUTPUT=str(self.output),
            )
        )
        self.names = subprocess.check_output(
            [
                "bash",
                ROOT / "scripts/ci/generate-release-checksums.sh",
                TAG[1:],
                "--list",
            ],
            text=True,
        ).splitlines()
        assets = self.directory / "release-assets"
        assets.mkdir()
        for name in self.names:
            (assets / name).write_text(name)
        (assets / "SHA256SUMS.txt").write_text(
            "".join(
                f"{hashlib.sha256(n.encode()).hexdigest()}  {n}\n" for n in self.names
            )
        )

    def gh(self, args, **kwargs):
        if args[1:3] == ["release", "view"]:
            if self.release is None:
                return subprocess.CompletedProcess(args, 1, stderr="release not found")
            return subprocess.CompletedProcess(args, 0, stdout=json.dumps(self.release))
        if args[1:3] == ["release", "create"]:
            self.assertIn("--draft", args)
            self.assertIn("--generate-notes", args)
            body = NOTES
            if "--notes" in args:
                body = args[args.index("--notes") + 1] + "\n\n" + body
            self.release = dict(
                databaseId=42,
                tagName=TAG,
                isDraft=True,
                isPrerelease=False,
                body=body,
                assets=[],
            )
        elif args[1:3] == ["release", "upload"]:
            for path in args[args.index("--repo") + 2 :]:
                digest = hashlib.sha256(path.read_bytes()).hexdigest()
                self.release["assets"].append(
                    dict(name=path.name, digest="sha256:" + digest, state="uploaded")
                )
        elif args[1] == "api":
            self.assertIn(f"repos/{REPO}/releases/42", args)
            self.assertIn("PATCH", args)
            self.edits += 1
            self.release.update(json.loads(kwargs["input"]))
        else:
            self.fail(args)
        return subprocess.CompletedProcess(args, 0)

    def stage(self, *args):
        run = subprocess.run

        def command(cmd, **kwargs):
            if cmd[0] == "gh":
                return self.gh(cmd, **kwargs)
            return run(cmd, cwd=ROOT, **kwargs)

        with (
            patch.object(sys, "argv", [str(SCRIPT), *args]),
            patch("subprocess.run", side_effect=command),
            chdir(self.directory),
        ):
            runpy.run_path(str(SCRIPT), run_name="__main__")

    def test_draft_retries_preserve_notes_and_link_each_download_once(self):
        self.stage()
        body = self.release["body"]
        self.assertIn(NOTES, body)
        self.assertTrue(self.release["isDraft"])
        self.assertIn("| Platform | File |", body)
        self.assertEqual(len(self.names), 7)
        for name in [*self.names, "SHA256SUMS.txt"]:
            self.assertEqual(
                body.count(
                    f"](https://github.com/{REPO}/releases/download/{TAG}/{name})"
                ),
                1,
            )
        self.assertIn("Apple Silicon", body)
        self.assertIn("Intel", body)
        self.assertIn(
            f"https://github.com/{REPO}/blob/master/docs/macos-first-launch.md", body
        )
        self.assertIn("CLI and server", body)

        self.release["body"] = "My edits\n\n" + NOTES
        self.stage("--check-complete")
        self.assertEqual(self.output.read_text(), "complete=true\n")
        self.assertIn("My edits", self.release["body"])
        self.assertIn("## Downloads", self.release["body"])
        self.release["body"] += "\nReviewed"
        reviewed = self.release["body"]
        self.stage()
        self.assertEqual(self.release["body"], reviewed)
        self.assertEqual(self.edits, 1)

        self.release.update(isDraft=False, body="Published notes")
        self.stage("--check-complete")
        self.stage()
        self.assertEqual(self.release["body"], "Published notes")
        self.assertEqual(self.edits, 1)

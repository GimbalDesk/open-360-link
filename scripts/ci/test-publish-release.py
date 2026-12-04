import hashlib
import importlib.util
import json
from pathlib import Path
from subprocess import CompletedProcess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "publish_release", Path(__file__).with_name("publish-release.py")
)
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)
TAG = "v1.0.0"
REPO = "example/app"
CHECKSUMS = {"arm.dmg": "1" * 64, "intel.dmg": "2" * 64}


def manifest(checksums):
    return "".join(f"{digest}  {name}\n" for name, digest in checksums.items())


def release(digests, *, draft=False, immutable=False, prerelease=False):
    return {
        "tagName": TAG,
        "isDraft": draft,
        "isImmutable": immutable,
        "isPrerelease": prerelease,
        "assets": [
            {"name": name, "state": "uploaded", "digest": f"sha256:{digest}"}
            for name, digest in digests.items()
        ],
    }


def complete(checksums):
    return {
        **checksums,
        publisher.MANIFEST: hashlib.sha256(manifest(checksums).encode()).hexdigest(),
    }


class PublishTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.assets = Path(directory.name)
        (self.assets / publisher.MANIFEST).write_text(manifest(CHECKSUMS))

    def run_publish(self, release_states):
        views = iter(release_states)

        def gh(command, **_):
            if command[2] == "view":
                state = next(views)
                if state is None:
                    return CompletedProcess(command, 1, stderr="release not found")
                return CompletedProcess(command, 0, stdout=json.dumps(state))
            return CompletedProcess(command, 0)

        with patch.object(publisher.subprocess, "run", side_effect=gh) as cli:
            publisher.publish(REPO, TAG, self.assets)
            return [
                [
                    Path(arg).name if isinstance(arg, Path) else arg
                    for arg in call.args[0]
                ]
                for call in cli.call_args_list
                if call.args[0][2] != "view"
            ]

    def test_create_in_draft_upload_manifest_last_then_publish(self):
        commands = self.run_publish(
            [None, release({}, draft=True), release(complete(CHECKSUMS), draft=True)]
        )
        self.assertEqual(
            [cmd[2] for cmd in commands], ["create", "upload", "upload", "edit"]
        )
        self.assertIn("--draft", commands[0])
        self.assertIn("--verify-tag", commands[0])
        self.assertEqual(commands[1][-2:], list(CHECKSUMS))
        self.assertEqual(commands[2][-1], publisher.MANIFEST)
        self.assertIn("--draft=false", commands[3])

    def test_existing_user_release_keeps_its_notes_and_already_uploaded_bytes(self):
        partial = {"arm.dmg": CHECKSUMS["arm.dmg"], "release-notes.pdf": "8" * 64}
        commands = self.run_publish([release(partial), release(complete(CHECKSUMS))])
        self.assertEqual([cmd[2] for cmd in commands], ["upload", "upload"])
        self.assertEqual(commands[0][-1], "intel.dmg")
        self.assertEqual(commands[1][-1], publisher.MANIFEST)

    def test_repeat_build_accepts_a_verified_complete_immutable_release(self):
        previous = {**CHECKSUMS, "arm.dmg": "a" * 64}
        self.assertEqual(
            self.run_publish([release(complete(previous), immutable=True)]), []
        )

    def test_preflight_skips_only_a_complete_and_verified_published_release(self):
        names = publisher.subprocess.check_output(
            ["bash", "scripts/ci/generate-release-checksums.sh", "1.0.0", "--list"],
            text=True,
        ).splitlines()
        self.assertEqual(len(names), 7)
        all_files = complete(dict.fromkeys(names, "a" * 64))
        for state, expected in (
            (None, False),
            (release(all_files, draft=True), False),
            (release({publisher.MANIFEST: "a" * 64}), False),
            (release(all_files, immutable=True), True),
        ):
            with (
                self.subTest(state=state),
                patch.object(publisher, "release_info", return_value=state),
            ):
                self.assertEqual(publisher.already_complete(REPO, TAG), expected)
        with patch.object(
            publisher, "release_info", return_value=release({}, immutable=True)
        ):
            with self.assertRaisesRegex(SystemExit, "immutable"):
                publisher.already_complete(REPO, TAG)

    def test_reject_incomplete_immutable_release_or_conflicting_uploads(self):
        for state in (
            release({}, immutable=True),
            release({}, prerelease=True),
            release({"arm.dmg": "a" * 64}),
            release({publisher.MANIFEST: "b" * 64}),
        ):
            with (
                self.subTest(state=state),
                patch.object(publisher, "release_info", return_value=state),
                patch.object(publisher.subprocess, "run") as gh,
            ):
                with self.assertRaises(SystemExit):
                    publisher.publish(REPO, TAG, self.assets)
                gh.assert_not_called()

    def test_lookup_failure_cannot_create_a_new_release(self):
        with patch.object(publisher.subprocess, "run") as gh:
            gh.return_value.returncode = 1
            gh.return_value.stderr = "HTTP 403: Resource not accessible by integration"
            with self.assertRaisesRegex(SystemExit, "403"):
                publisher.publish(REPO, TAG, self.assets)
            gh.assert_called_once()
            self.assertEqual(gh.call_args.args[0][:3], ["gh", "release", "view"])


if __name__ == "__main__":
    unittest.main()

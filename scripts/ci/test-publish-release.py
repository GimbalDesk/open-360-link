import hashlib
import importlib.util
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location("publish_release", Path(__file__).with_name("publish-release.py"))
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)
TAG = "v1.0.0"
REPO = "example/app"
CHECKSUMS = {"arm.dmg": "1" * 64, "intel.dmg": "2" * 64}


def manifest(checksums):
    return "".join(f"{digest}  {name}\n" for name, digest in checksums.items())


def release(digests, *, draft=False, immutable=False, prerelease=False, release_id=42):
    return {"databaseId": release_id, "tagName": TAG, "isDraft": draft, "isImmutable": immutable, "isPrerelease": prerelease,
            "assets": [{"name": name, "state": "uploaded", "digest": f"sha256:{digest}"}
                       for name, digest in digests.items()]}


def complete(checksums):
    return {**checksums, publisher.MANIFEST: hashlib.sha256(manifest(checksums).encode()).hexdigest()}


class StageDraftTests(unittest.TestCase):
    def run_stage(self, release_states, error=None):
        with TemporaryDirectory() as tmp, patch.object(publisher, "release_info", side_effect=release_states), \
                patch.object(publisher.subprocess, "run") as gh:
            path = Path(tmp)
            (path / publisher.MANIFEST).write_text(manifest(CHECKSUMS))
            if error is None:
                publisher.stage_draft(REPO, TAG, path)
            else:
                with self.assertRaisesRegex(SystemExit, error):
                    publisher.stage_draft(REPO, TAG, path)
            return [[Path(arg).name if isinstance(arg, Path) else arg for arg in call.args[0]]
                    for call in gh.call_args_list]

    def test_create_draft_upload_manifest_last_leave_for_review(self):
        commands = self.run_stage([None, release({}, draft=True), release(CHECKSUMS, draft=True),
                                   release(complete(CHECKSUMS), draft=True)])
        self.assertEqual([cmd[2] for cmd in commands], ["create", "upload", "upload"])
        self.assertIn("--draft", commands[0])
        self.assertIn("--verify-tag", commands[0])
        self.assertEqual(commands[1][-2:], list(CHECKSUMS))
        self.assertEqual(commands[2][-1], publisher.MANIFEST)

    def test_existing_draft_keeps_its_notes_and_already_uploaded_bytes(self):
        partial = {"arm.dmg": CHECKSUMS["arm.dmg"], "release-notes.pdf": "8" * 64}
        commands = self.run_stage([release(partial, draft=True), release(CHECKSUMS, draft=True),
                                   release(complete(CHECKSUMS), draft=True)])
        self.assertEqual([cmd[2] for cmd in commands], ["upload", "upload"])
        self.assertEqual(commands[0][-1], "intel.dmg")
        self.assertEqual(commands[1][-1], publisher.MANIFEST)

    def test_repeat_build_keeps_complete_draft_or_published_release(self):
        previous = {**CHECKSUMS, "arm.dmg": "a" * 64}
        for state in (release(complete(previous), draft=True), release(complete(previous)),
                      release(complete(previous), immutable=True)):
            with self.subTest(state=state):
                self.assertEqual(self.run_stage([state]), [])

    def test_preflight_checks_drafts_and_published_releases(self):
        names = publisher.subprocess.check_output(
            ["bash", "scripts/ci/generate-release-checksums.sh", "1.0.0", "--list"], text=True
        ).splitlines()
        self.assertEqual(len(names), 7)
        all_files = complete(dict.fromkeys(names, "a" * 64))
        for state, expected in ((None, False), (release(all_files, draft=True), True),
                                (release({}, draft=True), False),
                                (release(all_files, immutable=True), True)):
            with self.subTest(state=state), patch.object(publisher, "release_info", return_value=state):
                self.assertEqual(publisher.already_complete(REPO, TAG), expected)
        for immutable in (False, True):
            with self.subTest(immutable=immutable), patch.object(
                publisher, "release_info", return_value=release({}, immutable=immutable)
            ), self.assertRaisesRegex(SystemExit, "Published release .* missing"):
                publisher.already_complete(REPO, TAG)

    def test_refuse_to_modify_incomplete_public_release_or_conflicting_draft(self):
        for state, error in (
            (release({}), "Published release .* missing"),
            (release({}, immutable=True), "Published release .* missing"),
            (release({}, prerelease=True, draft=True), "Expected a stable release"),
            (release({"arm.dmg": "a" * 64}, draft=True), "already exists with different bytes"),
            (release({publisher.MANIFEST: "b" * 64}, draft=True), "checksum manifest inconsistent"),
        ):
            with self.subTest(error=error, state=state):
                self.assertEqual(self.run_stage([state], error), [])

    def test_do_not_attach_manifest_if_draft_was_published_or_replaced_during_upload(self):
        for state, error in ((release(CHECKSUMS), "Published release .* missing SHA256SUMS.txt"),
                             (release(CHECKSUMS, draft=True, release_id=43), "replaced"),
                             (release({}, draft=True), "package upload .* incomplete")):
            with self.subTest(error=error):
                commands = self.run_stage([release({}, draft=True), state], error)
                self.assertEqual(commands, [["gh", "release", "upload", TAG, "--repo", REPO, *CHECKSUMS]])

    def test_lookup_failure_cannot_create_a_new_release(self):
        with patch.object(publisher.subprocess, "run") as gh:
            gh.return_value.returncode = 1
            gh.return_value.stderr = "HTTP 403: Resource not accessible by integration"
            with self.assertRaisesRegex(SystemExit, "403"):
                publisher.release_info(REPO, TAG)
            gh.return_value.stderr = "release not found"
            self.assertIsNone(publisher.release_info(REPO, TAG))


if __name__ == "__main__":
    unittest.main()

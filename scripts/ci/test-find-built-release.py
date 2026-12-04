import importlib.util
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location("find_built_release", Path(__file__).with_name("find-built-release.py"))
finder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(finder)
SHA = "a" * 40
RUN = {
    "id": 17,
    "path": ".github/workflows/test.yaml",
    "repository": {"full_name": finder.REPO},
    "head_repository": {"full_name": finder.REPO},
    "event": "push",
    "status": "completed",
    "conclusion": "success",
    "head_branch": "master",
    "head_sha": SHA,
}
ARTIFACT = {"id": 203, "name": f"verified-release-v1-{SHA}", "expired": False}


class FindBuildTests(unittest.TestCase):
    def test_return_exact_artifact_from_eligible_run(self):
        with patch.object(finder, "api", side_effect=[{"workflow_runs": [RUN]}, {"artifacts": [ARTIFACT]}]) as api:
            self.assertEqual(finder.find(finder.REPO, SHA), (17, 203))
        runs, artifacts = [call.args[0] for call in api.call_args_list]
        self.assertIn(f"actions/workflows/test.yaml/runs?head_sha={SHA}", runs)
        self.assertEqual(artifacts, f"actions/runs/17/artifacts?name={ARTIFACT['name']}")

    def test_reject_ineligible_run_even_if_api_filters_admit_it(self):
        for field, value in (
            ("id", "17"), ("repository", {"full_name": "someone/fork"}), ("head_repository", None),
            ("head_repository", {"full_name": "someone/fork"}), ("event", "pull_request"),
            ("path", ".github/workflows/demo.yaml"), ("head_branch", "feature"), ("head_sha", "b" * 40),
            ("status", "in_progress"), ("conclusion", "failure"),
        ):
            with self.subTest(field=field, value=value), patch.object(
                finder, "api", return_value={"workflow_runs": [{**RUN, field: value}]}
            ) as api:
                self.assertIsNone(finder.find(finder.REPO, SHA))
                self.assertEqual(api.call_count, 1)

    def test_ignore_expired_or_unrelated_artifacts(self):
        assets = [{**ARTIFACT, "expired": True}, {**ARTIFACT, "expired": None},
                  {**ARTIFACT, "name": "verified-release-v1-similar"}, {**ARTIFACT, "id": "bad-id"}]
        with patch.object(finder, "api", side_effect=[{"workflow_runs": [RUN]}, {"artifacts": assets}]):
            self.assertIsNone(finder.find(finder.REPO, SHA))

    def test_unavailable_api_emits_empty_outputs_for_rebuild(self):
        with TemporaryDirectory() as tmp:
            output = Path(tmp) / "output"
            env = {"GITHUB_REPOSITORY": finder.REPO, "SOURCE_SHA": SHA, "GITHUB_OUTPUT": str(output)}
            with patch.dict(finder.os.environ, env), patch.object(
                finder, "api", side_effect=subprocess.CalledProcessError(1, ["gh", "api"])
            ):
                finder.main()
            self.assertEqual(output.read_text(), "run_id=\nartifact_id=\n")

    def test_skip_external_repo_and_invalid_sha_without_making_an_api_call(self):
        with patch.object(finder, "api") as api:
            self.assertIsNone(finder.find("someone/fork", SHA))
            self.assertIsNone(finder.find(finder.REPO, "bad SHA"))
            api.assert_not_called()


if __name__ == "__main__":
    unittest.main()

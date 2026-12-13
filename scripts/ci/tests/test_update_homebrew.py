import json
import os
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "update-homebrew.py"
TAP = "repos/GimbalDesk/homebrew-tap/actions"
NO_RUNNER = dict(
    name="Install and test on arm64",
    conclusion="cancelled",
    labels=["macos-26"],
    runner_id=0,
    steps=[],
)


class HomebrewTests(unittest.TestCase):
    def setUp(self):
        self.dispatches = []
        self.enterContext(patch.dict(os.environ, RELEASE_TAG="v1.2.0"))
        self.enterContext(patch("time.sleep"))
        self.enterContext(patch("subprocess.check_output", side_effect=self.gh))

    def gh(self, args, input):
        self.assertEqual(args[:2], ["gh", "api"])
        if input:
            self.assertEqual(
                args[2:],
                [
                    f"{TAP}/workflows/macos.yaml/dispatches",
                    "--method",
                    "POST",
                    "--input",
                    "-",
                ],
            )
            payload = json.loads(input)
            self.assertEqual(payload["ref"], "master")
            self.assertTrue(payload["return_run_details"])
            self.dispatches.append(payload["inputs"])
            self.assertLessEqual(len(self.dispatches), len(self.results))
            self.run_id = 100 + len(self.dispatches)
            self.queued = True
            return json.dumps(
                dict(
                    workflow_run_id=self.run_id,
                    html_url=f"https://example.org/{self.run_id}",
                )
            )

        path = f"{TAP}/runs/{self.run_id}"
        result, arm, publish = self.results[len(self.dispatches) - 1]
        if args[2] == path:
            if self.queued:
                self.queued = False
                return '{"status":"queued"}'
            return json.dumps(dict(status="completed", conclusion=result))
        self.assertEqual(args[2], f"{path}/jobs")
        return json.dumps(
            {
                "jobs": [
                    dict(name="prepare", conclusion="success"),
                    {"name": "Install and test on arm64", **arm},
                    dict(name="Install and test on x86_64", conclusion="success"),
                    dict(name="publish", conclusion=publish),
                ]
            }
        )

    def test_successful_publication_needs_only_one_dispatch(self):
        self.results = [("success", dict(conclusion="success"), "success")]
        runpy.run_path(str(SCRIPT), run_name="__main__")
        self.assertEqual(self.dispatches, [{"version": "1.2.0", "use_macos_15": False}])

    def test_retries_an_unassigned_arm_runner_and_waits_for_the_second_publish(self):
        self.results = [
            ("failure", NO_RUNNER, "skipped"),
            ("success", dict(conclusion="success"), "success"),
        ]
        runpy.run_path(str(SCRIPT), run_name="__main__")
        self.assertEqual(
            self.dispatches,
            [
                {"version": "1.2.0", "use_macos_15": False},
                {"version": "1.2.0", "use_macos_15": True},
            ],
        )

    def test_failure_after_retry_reports_the_second_run(self):
        self.results = [
            ("failure", NO_RUNNER, "skipped"),
            ("failure", dict(NO_RUNNER, labels=["macos-15"]), "skipped"),
        ]
        with self.assertRaisesRegex(SystemExit, "example.org/102"):
            runpy.run_path(str(SCRIPT), run_name="__main__")

    def test_other_failures_and_cancellation_do_not_retry(self):
        for result in [
            ("failure", dict(NO_RUNNER, conclusion="failure", runner_id=12), "skipped"),
            ("success", dict(conclusion="success"), "skipped"),
            ("cancelled", NO_RUNNER, "skipped"),
            ("failure", dict(conclusion="success"), "failure"),
        ]:
            with self.subTest(result=result):
                self.dispatches.clear()
                self.results = [result]
                with self.assertRaisesRegex(SystemExit, "example.org/101"):
                    runpy.run_path(str(SCRIPT), run_name="__main__")
                self.assertEqual(len(self.dispatches), 1)

    def test_rejects_nonstable_tag_before_dispatch(self):
        with (
            patch.dict(os.environ, RELEASE_TAG="v1.2.0-beta.1"),
            self.assertRaises(SystemExit),
        ):
            runpy.run_path(str(SCRIPT), run_name="__main__")
        self.assertEqual(self.dispatches, [])

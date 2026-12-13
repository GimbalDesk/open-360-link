"""Follow the exact tap run started by a stable release, including a native ARM retry."""

import json
import os
import re
import subprocess
import time

TAP = "repos/GimbalDesk/homebrew-tap/actions"


def api(path, payload=None):
    command = ["gh", "api", f"{TAP}/{path}"]
    body = None
    if payload is not None:
        command.extend(["--method", "POST", "--input", "-"])
        body = json.dumps(payload).encode()
    return json.loads(subprocess.check_output(command, input=body))


def arm_unavailable(jobs):
    # A hosted runner allocation failure cancels the job before its first step.
    failed = [job for job in jobs if job["conclusion"] not in ("success", "skipped")]
    if len(failed) != 1:
        return False
    job = failed[0]
    return (
        job["conclusion"] == "cancelled"
        and "macos-26" in job["labels"]
        and not job.get("runner_id")
        and not job.get("steps")
    )


def publish(tag):
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", tag):
        raise SystemExit(f"Expected a stable version tag, got {tag!r}")

    for fallback in (False, True):
        dispatch = api(
            "workflows/macos.yaml/dispatches",
            {
                "ref": "master",
                "inputs": {"version": tag[1:], "use_macos_15": fallback},
                "return_run_details": True,
            },
        )
        url = dispatch["html_url"]
        print(f"Following Homebrew update for {tag}: {url}", flush=True)
        path = f"runs/{dispatch['workflow_run_id']}"
        # gh run watch needs Checks access, which the tap's fine-grained token lacks.
        while (run := api(path))["status"] != "completed":
            time.sleep(20)
        jobs = api(f"{path}/jobs")["jobs"]
        if run["conclusion"] == "success" and any(
            job["name"] == "publish" and job["conclusion"] == "success" for job in jobs
        ):
            print(f"Homebrew formulas for {tag} verified and published.")
            return
        if fallback or run["conclusion"] != "failure" or not arm_unavailable(jobs):
            raise SystemExit(f"Homebrew publication for {tag} did not succeed: {url}")
        print("No macOS 26 ARM runner was assigned. Retrying once on macOS 15.")


if __name__ == "__main__":
    publish(os.environ["RELEASE_TAG"])

"""Find a verified release bundle from the same commit's master CI run."""

import json
import os
import re
import subprocess


REPO = "GimbalDesk/open-360-link"
WORKFLOW = ".github/workflows/test.yaml"


def api(endpoint):
    result = subprocess.run(
        ["gh", "api", "--hostname", "github.com", "--method", "GET", f"repos/{REPO}/{endpoint}"],
        capture_output=True, text=True, timeout=30, check=True,
    )
    return json.loads(result.stdout)


def valid_id(value):
    return type(value) is int and value > 0


def find(repo, sha):
    if repo != REPO or not re.fullmatch(r"[a-f0-9]{40}", sha):
        return None
    expected_name = f"verified-release-v1-{sha}"
    runs = api(f"actions/workflows/test.yaml/runs?head_sha={sha}&event=push&branch=master&status=success")
    for run in runs["workflow_runs"]:
        run_id = run.get("id")
        if not (
            valid_id(run_id) and run.get("path") == WORKFLOW
            and (run.get("repository") or {}).get("full_name") == REPO
            and (run.get("head_repository") or {}).get("full_name") == REPO
            and run.get("event") == "push" and run.get("head_branch") == "master"
            and run.get("head_sha") == sha and run.get("status") == "completed"
            and run.get("conclusion") == "success"
        ):
            continue
        # A run-scoped endpoint binds the immutable artifact ID to this run.
        assets = api(f"actions/runs/{run_id}/artifacts?name={expected_name}")
        for asset in assets["artifacts"]:
            artifact_id = asset.get("id")
            if valid_id(artifact_id) and asset.get("name") == expected_name and asset.get("expired") is False:
                return run_id, artifact_id
    return None


def main():
    try:
        match = find(os.environ["GITHUB_REPOSITORY"], os.environ["SOURCE_SHA"])
    except (OSError, subprocess.SubprocessError, ValueError, KeyError):
        print("Could not verify an existing build through the GitHub Actions API.")
        match = None
    run_id, artifact_id = match or ("", "")
    print(f"Reusing verified artifact {artifact_id} from run {run_id}." if match else
          "No reusable release bundle found. Building the packages.")
    with open(os.environ["GITHUB_OUTPUT"], "a") as out:
        print(f"run_id={run_id}", file=out)
        print(f"artifact_id={artifact_id}", file=out)


if __name__ == "__main__":
    main()

#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git init -q -b master "$tmp/repo"
cd "$tmp/repo"
git config user.name "Workspace test"
git config user.email "ci@example.invalid"
echo 'workspace.package.version = "1.2.0"' > Cargo.toml
git add Cargo.toml
git commit -qm app
PREVIOUS_SHA=$(git rev-parse HEAD)
export PREVIOUS_SHA GITHUB_OUTPUT="$tmp/output" GITHUB_REPOSITORY=example/app
export GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/master GITHUB_RUN_ATTEMPT=1

# Substitute the two public GitHub API responses, keeping the real checkout and planner.
cat > "$tmp/gh" <<'MOCK'
#!/usr/bin/env bash
case "$2" in
  repos/example/app/actions/jobs/42)
    printf '{"workflow_name":"Camera-free workspace tests","head_sha":"%s","head_branch":"master","labels":["macos-26"],"conclusion":"%s","runner_id":%s,"steps":[]}' \
      "$PREVIOUS_SHA" "${RESULT:-cancelled}" "${RUNNER:-0}" ;;
  repos/example/app/check-runs/42/annotations)
    printf '[{"annotation_level":"failure","message":"%s"}]' "${REASON:-The job was not acquired by Runner of type hosted even after multiple attempts}" ;;
  *) exit 1 ;;
esac
MOCK
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"

check_plan() {
  : > "$GITHUB_OUTPUT"
  bash "$scripts/plan-workspace-ci.sh" > "$tmp/log"
  diff -u <(printf 'version=1.2.0\nfull=%s\nintel_fallback=%s\n' "${2:-true}" "$1") "$GITHUB_OUTPUT"
}

check_plan false
mkdir -p .github/workflows
touch .github/workflows/test.yaml
git add .github/workflows/test.yaml
git commit -qm retry -m 'Intel-Fallback-For: 42'
check_plan true
RESULT=failure check_plan false
RUNNER=15 check_plan false
REASON='Cancelled by the user' check_plan false
GITHUB_RUN_ATTEMPT=2 check_plan false
GITHUB_EVENT_NAME=pull_request check_plan false
PREVIOUS_SHA=unrelated check_plan false
PREVIOUS_SHA=$(git rev-parse HEAD)
touch main.rs
git add main.rs
git commit -qm changed -m 'Intel-Fallback-For: 42'
check_plan false
GITHUB_EVENT_NAME=pull_request check_plan false false

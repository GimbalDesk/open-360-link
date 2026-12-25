# Controller development

- Implement features across macOS, Windows, and Linux whenever feasible. Keep controls and user-visible behavior consistent. Run the available checks on each platform and document any limitations or verification gaps.
- Name YAML files with the `.yaml` extension. Write each item in a nonempty YAML sequence on its own `- item` line, including single-item sequences. Use `[]` for empty sequences.
- Pin GitHub Actions to major-version tags such as `actions/checkout@v7`.
- Keep multiline shell and Python scripts in standalone files under `scripts/ci/`. Invoke them from single-line workflow steps and task definitions.
- Format Python files with `mise run format-python` from the repository root. The task uses `uv` and the Python version in `.python-version`, which GitHub Actions also reads. Update Black's target when changing that version.
- Keep the README focused on installation and camera controls. Put test results and outstanding hardware checks in the review handoff.

## Choosing tests

- Write integration and API tests only. Exercise a real entry point such as an egui interaction, CLI command, HTTP route, preset save and reload, or camera controller command. Keep headless GUI scenarios beside the binary modules when they need private app setup.
- Assert observable results such as a response, a visible result, persisted data, or known camera command bytes. Use independent wire fixtures for commands and replies where a mock round trip could hide a codec error.
- Start with a concrete user-visible failure. Reuse or extend the closest scenario, and group inputs that share a workflow. Add a case only for a distinct failure. Keep coverage at one entry point unless a second entry point has its own wiring risk.
- Keep internal refactors test-neutral. During cleanup, delete helper-level or duplicate checks once their meaningful behavior is covered through a scenario.

## Running tests

Run the focused case first with `cargo test --locked -p <crate> <test_name>` and check that it actually ran. For a bug fix, confirm it catches the original failure when practical. Use `cargo test --locked --workspace` for camera-free verification.

Run the real application code in automated tests. Substitute external dependencies with fixtures such as synthetic frames, temporary files, and `MockCameraTransport`. Run the relevant ignored FFmpeg scenario by name with `-- --ignored` when changing capture or recording. Keep physical checks within the hardware access the user authorized.

## Staging and publishing a stable version

1. Merge the workspace and lockfile version into `master`. A successful master CI run keeps the seven verified downloads and their checksum manifest together.
2. Push the matching tag, for example `v1.0.1`, or run **Stage draft release** on `master` with the numeric version. For an existing tag, the manual run selects its original commit. For a new tag, the workflow tags the exact commit it tested. [Release workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/release.yaml)
3. The workflow reuses a successful `master` build for that exact commit when its verified artifact is available. Otherwise it builds the five targets. It checks all seven downloads against the manifest and attaches them to a draft. The draft includes a Downloads table, checksums link, and generated release notes. A retry preserves existing notes and adds the table to older drafts that lack it.
4. Wait for the workflow to succeed. Open the draft, review its notes and downloads, then click **Publish release** when ready. [Releases](https://github.com/GimbalDesk/open-360-link/releases)
5. Publishing a stable release starts the [tap workflow](https://github.com/GimbalDesk/homebrew-tap/actions/workflows/macos.yaml). The [controller workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/homebrew.yaml) follows that run through publication of the Mac cask, tools formula, default formula and versioned formula. Routine releases verify the archives and disk images on Ubuntu. For an additional native installation check, dispatch the tap workflow with `use_macos_15` enabled. This requires both Apple Silicon and Intel tests to pass before publication. If publication still fails, inspect the linked run and retry on tap `master` with the same numeric version.

Apple Silicon builds and runs its tests on a native ARM64 Mac. If GitHub cannot allocate one, **Re-run failed jobs** retries on ARM64. For a sustained capacity outage, run **Stage draft release** on `master` for the same version and enable the Intel fallback. This rebuilds the packages and cross-compiles the Apple Silicon app and tests on Intel.

For a CI-only retry during the same outage, a maintainer can push an empty commit to `master` with the Git trailer `Intel-Fallback-For: <cancelled ARM job ID>`. The planner checks that GitHub could not allocate a runner for the previous commit and that application sources are unchanged. Run the tests on an ARM Mac separately. The cross-built downloads are excluded from automatic release reuse. Subsequent commits default to native ARM again.

### Set up the Homebrew release secret

1. Open the [fine-grained token form](https://github.com/settings/personal-access-tokens/new?name=GimbalDesk%20Homebrew%20releases&target_name=GimbalDesk&actions=write). Check that the **Resource owner** is **GimbalDesk** and choose an expiration.
2. Under **Repository access**, choose **Only select repositories** and select **homebrew-tap**. Under **Repository permissions**, check **Actions → Read and write**. Leave the other permissions at their defaults.
3. Click **Generate token** and copy the value. If the token shows **Pending approval**, a GimbalDesk organization owner must approve it.
4. Open [Actions secrets for open-360-link](https://github.com/GimbalDesk/open-360-link/settings/secrets/actions), click **New repository secret**, name it `HOMEBREW_TAP_TOKEN`, paste the value into **Secret**, and click **Add secret**. Replace the value here before the token expires.

The controller uses this token to start the tap workflow and read its run and job results. The tap uses its own workflow token to commit the tested formulas.

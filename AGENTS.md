# Controller development

- Name YAML files with the `.yaml` extension. Write each item in a nonempty YAML sequence on its own `- item` line, including single-item sequences. Use `[]` for empty sequences.
- Pin GitHub Actions to major-version tags such as `actions/checkout@v4`.
- Keep multiline shell and Python scripts in standalone files under `scripts/ci/`. Invoke them from single-line workflow steps and task definitions.
- Format Python files with Black. Install the pinned formatter in a virtual environment with `python3 -m pip install -r scripts/ci/requirements-black.txt`, then run `mise run format-python` or `python3 -m black .` from the repository root.
- Keep the README focused on installation and camera controls. Put test results and outstanding hardware checks in the review handoff.

## Choosing tests

- Write integration and API tests only. Exercise a real entry point such as an egui interaction, CLI command, HTTP route, preset save and reload, or camera controller command. Keep headless GUI scenarios beside the binary modules when they need private app setup.
- Assert observable results such as a response, a visible result, persisted data, or known camera command bytes. Use independent wire fixtures for commands and replies where a mock round trip could hide a codec error.
- Start with a concrete user-visible failure. Reuse or extend the closest scenario, and group inputs that share a workflow. Add a case only for a distinct failure. Keep coverage at one entry point unless a second entry point has its own wiring risk.
- Keep internal refactors test-neutral. During cleanup, delete helper-level or duplicate checks once their meaningful behavior is covered through a scenario.

## Running tests

Run the focused case first with `cargo test --locked -p <crate> <test_name>` and check that it actually ran. For a bug fix, confirm it catches the original failure when practical. Use `cargo test --locked --workspace` for camera-free verification.

Run the real application code in automated tests. Substitute external dependencies with fixtures such as synthetic frames, temporary files, and `MockCameraTransport`. Run the relevant ignored FFmpeg scenario by name with `-- --ignored` when changing capture or recording. Keep physical checks within the hardware access the user authorized.

## Publishing a stable version

Merge the workspace and lockfile version into `master`. Push a tag such as `v1.0.0` on that commit to start the [release workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/release.yaml). The workflow publishes the release with its verified downloads.

In the [GitHub Releases form](https://github.com/GimbalDesk/open-360-link/releases/new), choose the tag `v1.0.0`, target `master`, and enter `1.0.0` as the title. Publishing a stable release there starts the upload to that release and preserves its notes. The page is public while the packages build. If immutable releases are enabled, push the tag and let the workflow attach the assets before it publishes.

Once `SHA256SUMS.txt` and all seven downloads are public, run the [tap bottle workflow](https://github.com/GimbalDesk/homebrew-tap/actions/workflows/macos.yaml) on tap `master` with the numeric version (`1.0.0`).

Apple Silicon releases build and run their tests on a standard ARM64 Mac. If GitHub cannot allocate one, **Re-run failed jobs** retries on ARM64. For a sustained capacity outage, start a new run for the same tag with the Intel fallback selected. For example, `gh workflow run release.yaml --ref v1.0.0 -f version=1.0.0 -f intel_fallback=true` rebuilds all targets from that tag and cross-compiles the Apple Silicon package on Intel.

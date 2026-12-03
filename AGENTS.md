# Controller development

- Name YAML files with the `.yaml` extension. Write each item in a nonempty YAML sequence on its own `- item` line, including single-item sequences. Use `[]` for empty sequences.
- Keep multiline shell and Python scripts in standalone files under `scripts/ci/`. Invoke them from single-line workflow steps and task definitions.
- Keep the README focused on installation and camera controls. Put test results and outstanding hardware checks in the review handoff.

## Choosing tests

Before adding a test, name the user-visible failure or camera protocol error it would catch. Read the nearest existing tests. If one already fails for that mistake, reuse it. Extend it when a new input exercises a different failure. A behavior-preserving refactor can keep the existing suite.

Choose the smallest layer that can observe the failure.

| What could break | Where to prove it |
| --- | --- |
| Dragging an off-center point loses the cursor anchor | Exercise the framing math with a known camera pose and pointer position. Use a headless egui interaction when the risk is event handling, such as dropping the final move on release. |
| A camera command encodes the wrong value | Check the UVC payload against known bytes, or decode a known device reply. A mock setter and getter can agree on the same encoding mistake. |
| A saved position disappears after restart or appears on another camera | Save through the preset store in a temporary directory, reopen it, and check recall or isolation by camera serial. |
| A CLI option, HTTP request, or GUI action invokes the wrong operation | Exercise that entry point with the existing mock transport and assert the resulting command, state, or response. Add coverage at another entry point only for a distinct wiring risk. |

Group inputs that share setup and assertions in a table-driven test. Put each case name beside its inputs. Add a camera model, OS, theme, or window size only when it changes the behavior under test. For a clipped control, assert that it fits and can be activated at the failing size. Use a rendered image when the defect concerns actual pixels.

## Running tests

Run the focused case first with `cargo test --locked -p <crate> <test_name>` and check that it actually ran. For a bug fix, confirm it catches the original failure when practical. Use `cargo test --locked --workspace` for camera-free verification.

Use synthetic frames, temporary files, and `MockCameraTransport` for automated tests. Run an optional FFmpeg test by its exact name when the change affects encoding or recording. Keep physical checks within the hardware access the user authorized.

## Publishing a stable version

Merge the workspace and lockfile version into `master`. Push a tag such as `v1.0.0` on that commit to start the [release workflow](https://github.com/GimbalDesk/open-360-link/actions/workflows/release.yaml). The workflow publishes the release with its verified downloads.

In the [GitHub Releases form](https://github.com/GimbalDesk/open-360-link/releases/new), choose the tag `v1.0.0`, target `master`, and enter `1.0.0` as the title. Publishing a stable release there starts the upload to that release and preserves its notes. The page is public while the packages build. If immutable releases are enabled, push the tag and let the workflow attach the assets before it publishes.

Once `SHA256SUMS.txt` and all seven downloads are public, run the [tap bottle workflow](https://github.com/GimbalDesk/homebrew-tap/actions/workflows/macos.yaml) on tap `master` with the numeric version (`1.0.0`).

Apple Silicon releases build and run their tests on a standard ARM64 Mac. If GitHub cannot allocate one, **Re-run failed jobs** retries on ARM64. For a sustained capacity outage, start a new run for the same tag with the Intel fallback selected. For example, `gh workflow run release.yaml --ref v1.0.0 -f version=1.0.0 -f intel_fallback=true` rebuilds all targets from that tag and cross-compiles the Apple Silicon package on Intel.

# Controller development

- Name YAML files with the `.yaml` extension. Write each item in a nonempty YAML sequence on its own `- item` line, including single-item sequences. Use `[]` for empty sequences.
- Keep multiline shell and Python scripts in standalone files under `scripts/ci/`. Invoke them from single-line workflow steps and task definitions.
- Keep the README focused on installation and camera controls. Put test results and outstanding hardware checks in the review handoff.
- Use `cargo test --locked --workspace` for camera-free verification. The live `mise run self-test` moves the gimbal and changes camera settings.

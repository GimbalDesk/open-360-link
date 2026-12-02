# Controller development

- Keep the README focused on installation and camera controls. Put test results and outstanding hardware checks in the review handoff.
- Use `cargo test --locked --workspace` for camera-free verification. The live `mise run self-test` moves the gimbal and changes camera settings.

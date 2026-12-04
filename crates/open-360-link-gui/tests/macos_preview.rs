#![cfg(target_os = "macos")]

use std::process::Command;

#[test]
fn preview_starts_in_the_selected_format_and_filters_transitional_frames() {
    // Compile the Objective-C doubles only for this test, outside the app bundle.
    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("capture-startup");
    let build = Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "clang",
            "-Werror=unused-parameter",
            "-Werror=sign-compare",
            "-fobjc-arc",
            "-fblocks",
            "tests/macos/capture_startup.m",
            "-framework",
            "AVFoundation",
            "-framework",
            "Foundation",
            "-framework",
            "IOKit",
            "-framework",
            "CoreMedia",
            "-framework",
            "CoreVideo",
            "-o",
        ])
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&executable).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}
